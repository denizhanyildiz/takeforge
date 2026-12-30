"""Bridge to the Shorts media pipeline (M1, ADR-0006; the code lives in ``takeforge_worker.shorts``
since TF-00096).

Exposes the pipeline, with its data in the engine folder the user chose (``~/Documents/Takeforge``
or a legacy ``shorts`` folder), as JSON-RPC methods so every step becomes a
screen in the app — the user never runs the ``shorts`` CLI. The legacy functions print their
findings; here we call the underlying pure functions instead and return structured data the UI
can render.

Memory: the legacy package is imported lazily, per method. Light methods (health, topics,
duplicates, check, cast) never import the TTS stack; only ``prepare`` does.

Method names are ``shorts.<verb>``; all params/results are JSON objects. Long steps send
``progress`` notifications: ``{"job": str, "stage": str, "state": "started" | "finished"}``.
Cancelling a long step = the host terminates the worker; every legacy step is restartable.
"""

from __future__ import annotations

import contextlib
import importlib
import itertools
import json
import math
import os
import re
import shutil
import subprocess
import sys
import time
import wave
from collections.abc import Iterator
from pathlib import Path
from typing import Any

from . import carousel
from .rpc import Server

#: Sidecar written by ``prepare``: the lines that were read aloud, so ``narration`` can tell
#: whether the words changed since (a re-saved cast changes the file, not the words).
NARRATION_LINES = "narration_lines.json"
#: When each word is spoken, written with the recording (shorts/tts.py).
WORDS_FILE = "words.json"
#: A new recording is made in the first folder, so one that is stopped changes nothing. Renamed to
#: the second it counts, and its files are moved into the job (by the next call, if need be).
NEW_VOICE_DIR = ".new-voice"
VOICE_READY_DIR = ".new-voice-ready"
#: Captions to upload next to the video, written by the build (shorts/subtitles.py).
SRT_FILE = "captions.srt"
#: The subtitle look and the music the video was built with, to tell when they changed since.
BUILT_STYLE_FILE = "built_style.json"

#: Preview frames of a dropped clip's shots live here until the clip is imported.
IMPORT_DIR = ".import"
# Scenes drawn from Claude's animation recipes, before the user keeps one (TF-00094).
CLAUDE_DIR = "claude_scenes"
CAROUSEL_DIR = "carousel"
# A shot shorter than this is a detection sliver (a single frame after a false cut): FFmpeg
# cannot cut it, and it is not a scene.
MIN_SHOT_SECONDS = 0.25

#: Written when the user marks the video published on YouTube (date, optional link).
PUBLISHED_FILE = "published.json"
#: Links accepted as "the published video": YouTube only, https.
YOUTUBE_URL = re.compile(
    r"https://(?:www\.|m\.)?(?:youtube\.com/(?:shorts/|watch\?v=)|youtu\.be/)[A-Za-z0-9_-]{6,20}"
    r"(?:[?&][A-Za-z0-9_=&%.-]*)?"
)

#: Written while a video is being built; a killed build is undone by the next call.
ASSEMBLY_MARKER = ".assembling.json"
#: The video built before, kept until the new one is complete.
PREVIOUS_VIDEO = ".video-previous.mp4"
#: Settings → Look & sound: the name the app uses, where it is in ``settings.json``, the value when
#: it is not there (the same as in ``shorts/``), and the range or pattern a new value must fit.
STYLE: dict[str, tuple[tuple[str, ...], Any, Any]] = {
    "speed": (("speech_speed",), 1.0, (0.7, 1.3)),
    "words": (("subtitle_words",), 3, (1, 5)),
    "size": (("subtitles", "size"), 84, (40, 110)),
    "height": (("subtitles", "margin_v"), 650, (300, 1400)),
    "highlight": (("subtitles", "highlight_on"), True, None),
    "fill": (("subtitles", "fill_color"), "#FFF8F0", r"#[0-9a-fA-F]{6}"),
    "outline": (("subtitles", "outline_color"), "#3E2723", r"#[0-9a-fA-F]{6}"),
    "accent": (("subtitles", "highlight_color"), "#E85D04", r"#[0-9a-fA-F]{6}"),
    "musicLevel": (("music_level",), 0.16, (0, 0.5)),
}
#: Where the recorded voice samples are kept, under ``output/``, and what they say.
SAMPLES_DIR = ".voice-samples"
SAMPLE_LINE = "Warm the mug first, because a cold one steals the heat. Then pour slowly."
MUSIC_TYPES = {".mp3", ".m4a", ".aac", ".wav", ".ogg", ".flac"}


def _is_kind(value: Any, default: Any) -> bool:
    """Whether a value has its default's type: a whole number stays whole, True is no number."""
    if type(default) is float:
        return type(value) in (int, float) and math.isfinite(value)
    return type(value) is type(default)


#: What each build step is called in messages.
ASSEMBLY_STEPS = {
    "fit": "fitting the clips",
    "join": "joining the clips",
    "subtitles": "making the subtitles",
    "mix": "mixing the sound",
    "thumbnails": "making the thumbnails",
    "upload_text": "writing the upload text",
}

#: Written while a clip import runs; found by the next call when that import was killed
#: (Cancel stops the worker and its FFmpeg), so the scene can be put back as it was.
IMPORT_JOURNAL = ".importing.json"

#: Loudness samples returned for the narration waveform (the UI resamples them to its width).
PEAK_COUNT = 600


_EXACT_LENGTH = re.compile(r"exactly (\d+) seconds long")


def _action_first(prompt: str) -> str:
    """The Gemini app ignores "exactly N seconds" and returns its own length; assembly keeps the
    start, so ask for the action first (TF-00086; same text as the pack's ``length_exact``)."""
    return _EXACT_LENGTH.sub(
        r"with the key action at the very start and finished within the first \1 seconds, "
        "then the same shot held calmly",
        prompt,
    )


class BridgeError(RuntimeError):
    """A user-facing error with a plain-language remedy (never a stack trace in the UI)."""

    #: Tells the RPC server to send the message as-is (code -32000) for the UI to show.
    public = True


def scene_prompts(data: dict[str, Any]) -> list[tuple[str, str]]:
    """``(label, veo_prompt)`` for every scene and the outro, labelled like the legacy reports."""
    items = [
        (f"scene {i}", s.get("veo_prompt") or "") for i, s in enumerate(data.get("scenes") or [], 1)
    ]
    if data.get("outro"):
        items.append(("outro", data["outro"].get("veo_prompt") or ""))
    return items


def scene_durations(timing: Any) -> list[float]:
    """The ``scene_durations`` of a ``timing.json`` object: a list of finite positive seconds.

    Raises ``ValueError`` for anything else (NaN would even break the JSON reply to the app).
    """
    raw = timing.get("scene_durations") if isinstance(timing, dict) else None
    if not isinstance(raw, list) or not raw:
        raise ValueError("scene_durations must be a non-empty list")
    values = [float(v) for v in raw if not isinstance(v, (bool, str))]
    if len(values) != len(raw) or not all(math.isfinite(v) and v > 0 for v in values):
        raise ValueError("scene_durations must hold positive numbers of seconds")
    return values


def _as_dict(value: Any) -> dict[str, Any]:
    """``value`` if it is a JSON object, else an empty one (a hand-edited file may be malformed)."""
    return value if isinstance(value, dict) else {}


def whole_number(value: Any, what: str, example: str) -> int:
    """``value`` as a whole number of 1 or more, else a plain ``BridgeError``.

    JSON gives ints, floats or strings; ``True``, ``2.7``, ``1e999`` and ``0`` are refused
    rather than read as 1, 2, an overflow or "the default"."""
    number: int | None = None
    if isinstance(value, int) and not isinstance(value, bool):
        number = value
    elif isinstance(value, float) and math.isfinite(value) and value.is_integer():
        number = int(value)
    elif isinstance(value, str) and value.strip().isascii() and value.strip().isdigit():
        text = value.strip().lstrip("0") or "0"
        number = int(text) if len(text) <= 9 else None  # no scene or shot is that large
    if number is None or number < 1:
        raise BridgeError(f"{what} must be a whole number of 1 or more, e.g. {example}.")
    return number


def _keep_copy(clip: Path, keep: Path) -> Path | None:
    """Keep ``clip`` at ``keep`` (hard link, or a copy where links are not possible); None when
    the scene has no clip yet."""
    keep.unlink(missing_ok=True)
    if not clip.is_file():
        return None
    try:
        os.link(clip, keep)
    except OSError:
        shutil.copy2(clip, keep)
    return keep


def _restore(clip: Path, keep: Path | None, old_clips: Path, kept_before: set[Path]) -> None:
    """Undo a failed import: put back exactly the clip the scene had (or no clip), and drop
    the copy the legacy step moved to ``old_clips/`` meanwhile. Other files are never touched."""
    if keep is None:
        clip.unlink(missing_ok=True)  # it did not exist before: anything here is half-written
        return
    if clip.is_file() and os.path.samefile(keep, clip):
        keep.unlink()  # untouched; renaming one link onto the other would do nothing (POSIX)
    else:
        os.replace(keep, clip)
    if old_clips.is_dir():
        same = clip.stat()
        for path in old_clips.iterdir():
            if path in kept_before or not path.is_file():
                continue
            info = path.stat()
            if (info.st_ino, info.st_dev) == (same.st_ino, same.st_dev) or (
                path.stem.startswith(f"{clip.stem}_") and _same_bytes(path, clip)
            ):
                path.unlink()


#: Files that belong to the built video (its upload text and cover pictures): set aside with it
#: while a new one is built, so a stopped build cannot leave them from the wrong video.
EXTRAS_DIR = ".video-previous-extras"


def _extras(job: Path) -> list[Path]:
    return [
        p
        for p in [
            job / "youtube.txt",
            job / SRT_FILE,
            job / BUILT_STYLE_FILE,
            *job.glob("thumbnail*"),
        ]
        if p.is_file()
    ]


@contextlib.contextmanager
def _plain_disk_error(what: str = "recording") -> Iterator[None]:
    """A recording (or text) that cannot be kept, in plain words."""
    try:
        yield
    except OSError as exc:
        raise BridgeError(
            f"The {what} could not be saved in the video's folder. Check that the disk is not "
            "full, that you may write to the folder and that no other program is using the "
            "video's files, then try again."
        ) from exc


def _set_aside_extras(job: Path) -> None:
    keep = job / EXTRAS_DIR
    keep.mkdir(exist_ok=True)
    for path in _extras(job):
        os.replace(path, keep / path.name)


def _restore_extras(job: Path) -> None:
    keep = job / EXTRAS_DIR
    if not keep.is_dir():
        return
    for path in keep.iterdir():
        if path.is_file():
            os.replace(path, job / path.name)
    shutil.rmtree(keep, ignore_errors=True)


def _drop_extras(job: Path) -> None:
    shutil.rmtree(job / EXTRAS_DIR, ignore_errors=True)


def _stamp(path: Path) -> list[int]:
    """Size and modified time of ``path``, to tell a file from a later one of the same name."""
    try:
        info = path.stat()
    except OSError:
        return [0, 0]
    return [info.st_size, info.st_mtime_ns]


def _same_bytes(a: Path, b: Path) -> bool:
    """Whether two files hold the same bytes (compared in blocks; clips are a few MB)."""
    if a.stat().st_size != b.stat().st_size:
        return False
    with a.open("rb") as fa, b.open("rb") as fb:
        while True:
            block = fa.read(1 << 20)
            if block != fb.read(1 << 20):
                return False
            if not block:
                return True


def parse_upload_text(text: str) -> dict[str, str]:
    """Split the legacy ``youtube.txt`` (``TITLE:`` / ``DESCRIPTION:`` blocks, the last line of
    the description being its hashtags) into the three fields YouTube asks for."""
    title, description = "", ""
    lines = text.replace("\r\n", "\n").split("\n")
    section = None
    body: dict[str, list[str]] = {"TITLE:": [], "DESCRIPTION:": []}
    for line in lines:
        if line.strip() in body:
            section = line.strip()
        elif section:
            body[section].append(line)
    title = "\n".join(body["TITLE:"]).strip()
    rest = [line for line in "\n".join(body["DESCRIPTION:"]).strip().split("\n")]
    hashtags = ""
    if rest and rest[-1].strip().startswith("#"):
        hashtags = rest.pop().strip()
    description = "\n".join(rest).strip()
    return {"title": title, "description": description, "hashtags": hashtags}


#: The user's own upload text; it wins over the build's ``youtube.txt`` and survives a rebuild.
UPLOAD_EDIT_FILE = "upload_edit.json"
UPLOAD_FIELDS = ("title", "description", "hashtags")
#: What YouTube accepts: characters in a title, bytes in a description, and no angle brackets.
YOUTUBE_TITLE_LIMIT = 100
YOUTUBE_DESCRIPTION_LIMIT = 5000


def _upload_edit(job: Path) -> dict[str, str] | None:
    try:
        edit = json.loads((job / UPLOAD_EDIT_FILE).read_text(encoding="utf-8"))
        text = {name: edit[name] for name in UPLOAD_FIELDS}
    except (OSError, ValueError, KeyError, TypeError, RecursionError):
        return None
    usable = all(isinstance(value, str) for value in text.values()) and text["title"].strip()
    return text if usable else None


# Caption limits (TF-00112): both apps cap a caption at 2,200 characters; Instagram allows at
# most 5 hashtags since its December 2025 change, TikTok counts them in the caption only.
CAPTION_LIMIT = 2200
INSTAGRAM_HASHTAGS = 5


def captions(title: str, description: str, hashtags: str) -> dict[str, str]:
    """TikTok and Instagram Reels captions from the YouTube text: the title without its hashtags,
    the description, then the hashtags (each once, without YouTube's #shorts). The description is
    cut, never the title or the hashtags, to fit the limit."""
    words = title.split()
    tags = [w for w in words if w.startswith("#")] + hashtags.split()
    head = " ".join(w for w in words if not w.startswith("#"))
    seen: list[str] = []
    for tag in tags:
        # #shorts only means something on YouTube.
        if tag.lower() == "#shorts":
            continue
        if tag.startswith("#") and len(tag) > 1 and tag.lower() not in (t.lower() for t in seen):
            seen.append(tag)

    def build(limit_tags: int | None) -> str:
        tail = " ".join(seen[:limit_tags])
        room = CAPTION_LIMIT - len(head) - len(tail) - 4
        body = (
            description
            if len(description) <= room
            else description[: max(0, room - 1)].rstrip() + "…"
        )
        return "\n\n".join(part for part in (head, body, tail) if part)[:CAPTION_LIMIT]

    return {"tiktok": build(None), "instagram": build(INSTAGRAM_HASHTAGS)}


def _last_line(exc: BaseException) -> str:
    """The useful end of an error: FFmpeg errors end with the line that says what failed."""
    lines = [line.strip() for line in str(exc).splitlines() if line.strip()]
    text = lines[-1] if lines else exc.__class__.__name__
    if isinstance(exc, ImportError):
        text = f"a part of the video engine is missing ({exc.name or text})"
    return text[:300]


def _seconds(value: Any) -> float | None:
    """A length in seconds from ``veo_brief.json``, or None when it is not a usable number."""
    if isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value):
        return value
    return None


def _language_mark(lang: dict[str, str]) -> list[str]:
    """What the sidecar adds to the lines of a recording that is not English."""
    return [f"language: {lang['id']}"] if lang else []


def narration_lines(data: dict[str, Any]) -> list[str]:
    """The words the narration reads, scene by scene, then the outro."""
    scenes = data.get("scenes")
    lines = [
        str(_as_dict(s).get("narration") or "")
        for s in (scenes if isinstance(scenes, list) else [])
    ]
    return [*lines, str(_as_dict(data.get("outro")).get("narration") or "")]


def wav_peaks(path: Path, count: int) -> tuple[list[float], float]:
    """``count`` loudness peaks (0..1, loudest = 1) and the length in seconds of a PCM WAV file.

    Reads the file in blocks so a long recording never sits in memory as Python integers.
    """
    with wave.open(str(path), "rb") as wav:
        frames, rate = wav.getnframes(), wav.getframerate()
        width = wav.getsampwidth()  # interleaved channels are measured together
        if width not in (1, 2, 4) or not frames or not rate:
            raise ValueError("unsupported WAV format")
        per_peak = max(1, frames // count)
        peaks: list[float] = []
        read = 0
        while len(peaks) < count:
            block = wav.readframes(per_peak)
            if not block:
                break
            read += len(block) // (width * wav.getnchannels())
            samples = memoryview(block).cast({1: "B", 2: "h", 4: "i"}[width])
            if width == 1:  # 8-bit WAV is unsigned around 128
                peaks.append(float(max(abs(v - 128) for v in samples)))
            else:
                peaks.append(float(max(abs(v) for v in samples)))
    # The header promises `frames`; a file cut off after it must not pass for the full length.
    if read < min(frames, per_peak * count) * 0.98:
        raise ValueError("WAV data is shorter than its header says")
    loudest = max(peaks, default=0.0) or 1.0
    return [round(p / loudest, 3) for p in peaks], frames / rate


def plain_path(path: str) -> str:
    r"""``path`` without the Windows extended-length prefix. Rust's ``canonicalize`` gives
    ``\\?\C:\...`` (or ``\\?\UNC\host\share\...``), which ``Path.resolve`` keeps, so such a
    path would never equal the plain folder it names."""
    if path.startswith("\\\\?\\UNC\\"):
        return "\\\\" + path[len("\\\\?\\UNC\\") :]
    return path.removeprefix("\\\\?\\")


def _channel(job: Path) -> str | None:
    """The id of the channel the video was made for (``channel.json``, written by the app)."""
    try:
        value = json.loads((job / "channel.json").read_text(encoding="utf-8")).get("id")
    except (OSError, ValueError, AttributeError):
        return None
    return value if isinstance(value, str) and value else None


class ShortsBridge:
    """Registers ``shorts.*`` methods on a :class:`Server` for one legacy checkout."""

    def __init__(self, server: Server, legacy_root: Path) -> None:
        self.server = server
        self.root = legacy_root.expanduser().resolve()
        # Off only in tests, which put a small fake ``shorts`` package in ``root``.
        self.native = True
        for name in (
            "claude_scene",
            "gif_ready",
            "picture_gif",
            "health",
            "topics",
            "check",
            "prepare",
            "narration",
            "brief",
            "clips",
            "clip_segments",
            "add_clip",
            "video",
            "assemble",
            "upload",
            "save_published",
            "save_upload_text",
            "carousel",
            "style",
            "save_style",
            "voice_sample",
        ):
            server.method(f"shorts.{name}")(getattr(self, name))

    # ---- helpers ---------------------------------------------------------
    def _module(self, name: str) -> Any:
        """Import the pipeline module ``name``: Takeforge's own copy (``takeforge_worker.shorts``,
        TF-00096) reading its data from the chosen folder, or with ``native`` off (tests) the
        ``shorts`` package inside that folder."""
        if not (self.root / "settings.json").is_file() and self.native:
            raise BridgeError(
                f"No pipeline settings found in {self.root}. "
                "Choose the folder in Settings → Video engine."
            )
        if self.native:
            os.environ["TAKEFORGE_SHORTS_ROOT"] = str(self.root)
            return importlib.import_module(f"takeforge_worker.shorts.{name}")
        if not (self.root / "shorts" / "__init__.py").exists():
            raise BridgeError(
                f"No shorts pipeline found in {self.root}. "
                "Choose the folder in Settings → Video engine."
            )
        if str(self.root) not in sys.path:
            sys.path.insert(0, str(self.root))
        return importlib.import_module(f"shorts.{name}")

    @staticmethod
    def _require(params: dict[str, Any], key: str) -> Any:
        value = params.get(key)
        if value is None or (isinstance(value, str) and not value.strip()):
            raise BridgeError(f"Missing '{key}'.")
        return value

    def _job(self, params: dict[str, Any]) -> Path:
        job = Path(plain_path(str(self._require(params, "job")))).expanduser()
        # The same rule as the app's `jobs::job_dir`: only a folder directly inside `output/`.
        # A link or a Windows junction is refused (as `jobs::delete_target` does): it could be
        # pointed elsewhere after this check. The path is returned as given, because progress
        # events echo it to the UI.
        linked = job.is_symlink() or job.is_junction()
        if linked or job.resolve().parent != (self.root / "output").resolve():
            raise BridgeError(
                f"Job folder {job} is not in the videos folder {self.root / 'output'}."
            )
        if not (job / "scenario.json").is_file():
            raise BridgeError(f"Job folder {job} has no scenario.json.")
        self._take_new_voice(job)
        return job

    @staticmethod
    def _take_new_voice(job: Path) -> None:
        """Move a finished recording into the job; one that was interrupted here goes on."""
        ready = job / VOICE_READY_DIR
        if ready.is_dir() and not ready.is_symlink():
            with _plain_disk_error():
                for path in ready.iterdir():
                    os.replace(path, job / path.name)
                ready.rmdir()

    @staticmethod
    def _read_scenario_file(job: Path) -> dict[str, Any]:
        """The raw ``scenario.json`` object, or a plain-language BridgeError if it is unreadable."""
        path = job / "scenario.json"
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except OSError as exc:
            raise BridgeError(
                f"Could not read {path}: {exc.strerror or 'permission or disk problem'}."
            ) from exc
        except (json.JSONDecodeError, UnicodeDecodeError) as exc:
            line = getattr(exc, "lineno", None)
            where = f" (near line {line})" if line else ""
            raise BridgeError(
                f"{path} is damaged and cannot be read{where}. "
                "Press Repair on this video in the Library."
            ) from exc
        if not isinstance(data, dict):
            raise BridgeError(f"{path} is damaged: it must hold one JSON object.")
        return data

    def _scenario(self, job: Path) -> dict[str, Any]:
        """Validated, hype-cleaned scenario (raises BridgeError with the schema problem)."""
        self._read_scenario_file(job)  # plain message for a damaged file before validation
        try:
            return self._module("script").load_scenario(job)
        except ValueError as exc:  # pydantic ValidationError subclasses ValueError
            raise BridgeError(f"scenario.json is not valid yet: {exc}") from exc

    def _findings(self, data: dict[str, Any]) -> tuple[list[dict], list[dict]]:
        """AI-slop findings and Veo realism risks for a validated scenario."""
        slop, script = self._module("slop"), self._module("script")
        findings = [
            {"severity": s, "where": w, "message": m} for s, w, m in slop.slop_findings(data)
        ]
        bible = data.get("visual_bible") or {}
        realism = [
            {"where": where, "message": msg}
            for where, prompt in scene_prompts(data)
            for msg in script.lint_veo_prompt(prompt, bible)
        ]
        return findings, realism

    def _run_stage(self, job: Path, stage: str, fn: Any, *args: Any, **kwargs: Any) -> Any:
        self.server.notify("progress", {"job": str(job), "stage": stage, "state": "started"})
        try:
            return fn(*args, **kwargs)
        finally:
            self.server.notify("progress", {"job": str(job), "stage": stage, "state": "finished"})

    def _scene_number(self, params: dict[str, Any]) -> int:
        return whole_number(self._require(params, "scene"), "Scene", "1")

    # ---- light methods ---------------------------------------------------
    def health(self, _params: dict[str, Any]) -> dict[str, Any]:
        """Dependency checklist for Settings → Video engine (each item: ok + remedy)."""
        checks: list[dict[str, Any]] = []

        def add(name: str, ok: bool, remedy: str = "") -> None:
            checks.append({"name": name, "ok": ok, "remedy": "" if ok else remedy})

        add(
            "pipeline folder",
            (self.root / "settings.json").is_file(),
            "Choose the shorts folder in Settings → Video engine.",
        )
        add(
            "python 3.12+",
            sys.version_info >= (3, 12),
            "Select the pipeline's Python 3.12 environment.",
        )
        voices = sorted(p.stem for p in (self.root / "voices").glob("*.pt"))
        # Local voice files are optional (TF-00098): Kokoro fetches a missing voice on first use.
        add(
            "fonts",
            (self.root / "fonts" / "Poppins-Bold.ttf").is_file(),
            "The Poppins font is missing from the fonts folder.",
        )
        ffmpeg = shutil.which("ffmpeg")
        libass = False
        if ffmpeg:
            out = subprocess.run(
                [ffmpeg, "-hide_banner", "-filters"], capture_output=True, text=True, timeout=20
            ).stdout
            libass = " ass " in out or " subtitles " in out
        fix = "Open Settings → Video engine and press Install media tools."
        add("ffmpeg", ffmpeg is not None, f"FFmpeg is missing. {fix}")
        add(
            "ffmpeg subtitles (libass)",
            libass,
            f"This FFmpeg cannot burn subtitles. {fix}",
        )
        return {
            "ok": all(c["ok"] for c in checks),
            "checks": checks,
            "voices": voices,
            "python": sys.executable,
            "root": str(self.root),
        }

    def _settings(self) -> dict[str, Any]:
        try:
            data = json.loads((self.root / "settings.json").read_text(encoding="utf-8"))
        except (OSError, ValueError) as exc:
            raise BridgeError(
                "The settings.json file in the engine folder cannot be read. "
                "Check the folder in Settings → Video engine."
            ) from exc
        if not isinstance(data, dict):
            raise BridgeError("The settings.json file in the engine folder is damaged.")
        return data

    def style(self, _params: dict[str, Any]) -> dict[str, Any]:
        """How every video looks and sounds (Settings → Look & sound, TF-00162)."""
        data = self._settings()
        result: dict[str, Any] = {}
        for name, (path, default, _rule) in STYLE.items():
            value: Any = data
            for key in path:
                value = value.get(key) if isinstance(value, dict) else None
            result[name] = value if _is_kind(value, default) else default
        music = data.get("music_file")
        found = isinstance(music, str) and music and (self.root / music).is_file()
        result["music"] = str(self.root / music) if found else None
        return result

    def _build_style(self) -> dict[str, Any]:
        """The part of the style a build uses (the speaking speed belongs to the narration)."""
        style = self.style({})
        del style["speed"]
        # By name: the engine folder may be moved. Without music its volume means nothing.
        style["music"] = Path(style["music"]).name if style["music"] else None
        if style["music"] is None:
            del style["musicLevel"]
        # A colour picker writes #ffc300 for the #FFC300 of the settings file.
        return {k: v.lower() if k in ("fill", "outline", "accent") else v for k, v in style.items()}

    def _note_style(self, job: Path) -> None:
        """Keep what this build uses. Only a reminder depends on it, so it never stops a build."""
        try:
            text = json.dumps(self._build_style(), ensure_ascii=False)
            (job / BUILT_STYLE_FILE).write_text(text, encoding="utf-8")
        except (OSError, ValueError, BridgeError):
            with contextlib.suppress(OSError):
                (job / BUILT_STYLE_FILE).unlink(missing_ok=True)

    def _restyled(self, job: Path) -> bool:
        """Whether the look or the music changed since the video was built."""
        try:
            built = json.loads((job / BUILT_STYLE_FILE).read_text(encoding="utf-8"))
            return bool(built != self._build_style())
        except (OSError, ValueError, BridgeError):
            return False  # built before TF-00166, or nothing to compare with

    def save_style(self, params: dict[str, Any]) -> dict[str, Any]:
        """Change the given style values in ``settings.json`` and keep everything else in it.
        ``music`` is a file to copy into the engine folder's ``music/``, or null for none."""
        data = self._settings()
        for name, value in params.items():
            if name == "music":
                continue  # last, so nothing is copied when another value is refused
            if name not in STYLE:
                raise BridgeError(f"'{name}' is not a setting of the video's look.")
            path, default, rule = STYLE[name]
            ok = _is_kind(value, default)
            if ok and isinstance(rule, tuple):
                ok = rule[0] <= value <= rule[1]
            elif ok and rule:
                ok = re.fullmatch(rule, value) is not None
            if not ok:
                raise BridgeError(f"That value for '{name}' cannot be used.")
            place = data
            for key in path[:-1]:
                if not isinstance(place.get(key), dict):
                    place[key] = {}
                place = place[key]
            place[path[-1]] = value
        # A linked settings.json stays a link: the file it points at is replaced.
        target = (self.root / "settings.json").resolve()
        tmp = target.with_name(".settings.json.tmp")
        try:
            if "music" in params:
                data["music_file"] = self._add_music(params["music"]) if params["music"] else ""
            tmp.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
            os.replace(tmp, target)
        except OSError as exc:
            raise BridgeError(
                "The change could not be saved in the engine folder. Check that the disk is not "
                f"full and that you may write to {self.root}."
            ) from exc
        # The pipeline modules share this dict and read it when they run.
        cfg = self._module("config").CFG
        cfg.clear()
        cfg.update(data)
        return self.style({})

    def _add_music(self, value: Any) -> str:
        """Copy the file into ``music/`` (unless it is there) and return its settings value."""
        source = Path(plain_path(str(value)))
        if source.suffix.lower() not in MUSIC_TYPES or not source.is_file():
            raise BridgeError("Choose a music file: MP3, M4A, AAC, WAV, OGG or FLAC.")
        if shutil.which("ffmpeg") is None:
            raise BridgeError(
                "FFmpeg is missing. Open Settings → Video engine and press Install media tools."
            )
        if not self._module("ffmpeg_utils").has_sound(source):
            raise BridgeError("That file has no sound that can be played. Choose another one.")
        folder = self.root / "music"
        folder.mkdir(exist_ok=True)
        target = folder / source.name
        for n in itertools.count(2):
            if not target.exists() or target.samefile(source) or _same_bytes(target, source):
                break
            target = folder / f"{source.stem}-{n}{source.suffix}"
        if not target.exists():
            tmp = folder / ".new-music.tmp"
            shutil.copyfile(source, tmp)
            os.replace(tmp, target)
        return f"music/{target.name}"

    def topics(self, _params: dict[str, Any]) -> list[dict[str, Any]]:
        """Every produced video (topic, title, date)."""
        return self._module("topics").load_topics()

    def check(self, params: dict[str, Any]) -> dict[str, Any]:
        """Quality report: cast status, AI-slop findings and Veo realism risks."""
        job = self._job(params)
        data = self._scenario(job)
        config, casting = self._module("config"), self._module("casting")
        cast_ok, cast_problems = casting.casting_status(data, config.VEO_HANDS)
        findings, realism = self._findings(data)
        blocking = any(f["severity"] == "block" for f in findings)
        return {
            "ready": cast_ok and not blocking,
            "cast": {"ok": cast_ok, "problems": cast_problems},
            "slop": findings,
            "realism": realism,
        }

    # ---- heavy methods ---------------------------------------------------
    def prepare(self, params: dict[str, Any]) -> dict[str, Any]:
        """Kokoro narration, scene timing and the clip brief (``BRIEF.md`` / ``veo_brief.json``).

        Replays the legacy ``pipeline.prepare`` step by step instead of calling it, because that
        function prints its gate results and opens a Finder window when it is done. The gates
        are checked first and reported in plain words; nothing is written when one fails.
        Progress: ``narration`` (the slow part), then ``brief``.
        """
        job = self._job(params)
        report = self.check({"job": str(job)})
        if not report["cast"]["ok"]:
            raise BridgeError(
                "Approve the cast first (Review → Cast): " + "; ".join(report["cast"]["problems"])
            )
        blocking = [f for f in report["slop"] if f["severity"] == "block"]
        if blocking:
            raise BridgeError(
                "Fix the lines the review marks as blocking before the narration is made: "
                + "; ".join(f"{f['where']}: {f['message']}" for f in blocking)
            )
        data = self._scenario(job)
        pipeline, brief = (self._module(m) for m in ("pipeline", "brief"))
        topic = data.get("topic") or data.get("title") or job.name
        scenes = pipeline._full_scenes(data, topic)
        voice = self._voice(params)
        new = job / NEW_VOICE_DIR
        shutil.rmtree(new, ignore_errors=True)  # left by a recording that was stopped
        with _plain_disk_error():
            new.mkdir()
        try:
            durations = self._run_stage(
                job, "narration", self._record, voice, scenes, new, data.get("language") or {}
            )
        except BaseException:
            shutil.rmtree(new, ignore_errors=True)
            raise
        with _plain_disk_error():
            (new / "timing.json").write_text(
                json.dumps({"scene_durations": durations}, indent=2, ensure_ascii=False),
                encoding="utf-8",
            )
            # The words as read aloud: after the legacy clean-up (hype words, spacing), like `data`.
            (new / NARRATION_LINES).write_text(
                json.dumps(
                    narration_lines(data) + _language_mark(data.get("language") or {}),
                    indent=2,
                    ensure_ascii=False,
                ),
                encoding="utf-8",
            )
            os.replace(new, job / VOICE_READY_DIR)
        self._take_new_voice(job)
        self._run_stage(job, "brief", brief.write_brief, job, data, scenes, durations)
        (job / self._module("config").VEO_DIR).mkdir(exist_ok=True)
        return self.narration({"job": str(job), "voice": voice})

    def _record(
        self, voice: str, scenes: list[Any], folder: Path, lang: dict[str, str] | None = None
    ) -> list[float]:
        """Read the scenes aloud into ``folder``. ``voice`` (chosen in Settings → Models) wins over
        the legacy settings.json for this call; "" keeps the legacy one."""
        cfg = getattr(self._module("config"), "CFG", None)
        previous = cfg.get("voice") if isinstance(cfg, dict) else None
        if voice and isinstance(cfg, dict):
            cfg["voice"] = voice
        try:
            return self._module("tts").make_voice(scenes, folder, lang)
        except self._module("language").VoiceError as exc:
            raise BridgeError(str(exc)) from exc
        except OSError as exc:  # also what the voice download raises
            raise BridgeError(
                "The voice could not be recorded. A voice is fetched from the internet the first "
                "time: check the connection, and that the disk is not full, then try again."
            ) from exc
        finally:
            if voice and isinstance(cfg, dict):
                cfg["voice"] = previous

    def voice_sample(self, params: dict[str, Any]) -> str:
        """One line in ``voice`` at the chosen speaking speed; returns the sound file. It is kept
        in a hidden folder of ``output/`` (which the app may play from) for the next time."""
        self._require(params, "voice")
        voice = self._voice(params)
        folder = self.root / "output" / SAMPLES_DIR
        target = folder / f"{voice}-{self.style({})['speed']:.2f}.wav"
        if not target.is_file():
            new = folder / "new"
            new.mkdir(parents=True, exist_ok=True)
            self._record(voice, [{"narration": SAMPLE_LINE}], new)
            os.replace(new / "narration.wav", target)
            shutil.rmtree(new, ignore_errors=True)
        return str(target)

    def _voice(self, params: dict[str, Any]) -> str:
        """The chosen voice name, or "" for the legacy default. It names a file under ``voices/``,
        so only a plain Kokoro voice id is accepted."""
        voice = params.get("voice") or ""
        if not isinstance(voice, str) or not voice:
            return ""
        if not re.fullmatch(r"[a-z]{2}_[a-z]+", voice):
            raise BridgeError(f"'{voice}' is not a voice name. Pick a voice in Settings → Models.")
        return voice

    def narration(self, params: dict[str, Any]) -> dict[str, Any]:
        """What the Voice stage shows: scenes with their lines and lengths, and the recording.

        ``ready`` is false until ``prepare`` has run. ``stale`` is true when the scenario was
        saved after the narration was recorded, so the audio may not match the text any more.
        """
        job = self._job(params)
        data = self._read_scenario_file(job)
        lines = narration_lines(data)[:-1]
        cfg = getattr(self._module("config"), "CFG", {}) or {}
        audio, timing = job / "narration.wav", job / "timing.json"
        voice = self._voice(params) or cfg.get("voice") or ""
        language = self._module("language")
        if language.job_language(job):
            voice = language.narrator(voice)
        result: dict[str, Any] = {
            "job": str(job),
            "voice": voice,
            "ready": False,
            "stale": False,
            "audio": None,
            "duration": 0.0,
            "peaks": [],
            "scenes": [
                {"index": i, "label": "Hook" if i == 1 else f"Step {i - 1}", "narration": text}
                for i, text in enumerate(lines, 1)
            ],
        }
        if not (audio.is_file() and timing.is_file()):
            return result
        try:
            durations = scene_durations(json.loads(timing.read_text(encoding="utf-8")))
            peaks, duration = wav_peaks(audio, PEAK_COUNT)
        except (
            OSError,
            ValueError,
            KeyError,
            TypeError,
            OverflowError,
            wave.Error,
            EOFError,
        ) as exc:
            raise BridgeError(
                "The narration files of this video cannot be read. Make the narration again."
            ) from exc
        # The outro is appended by the pipeline, so the recording has one scene more.
        stale = False
        if len(durations) == len(lines) + 1:
            outro = narration_lines(data)[-1]
            result["scenes"].append({"index": len(lines) + 1, "label": "Outro", "narration": outro})
        elif len(durations) != len(lines):
            stale = True
        for scene, length in zip(result["scenes"], durations, strict=False):
            scene["seconds"] = round(length, 3)
        stale = stale or self._words_changed(job, self._spoken(job, data), audio)
        result.update(
            ready=True,
            stale=stale,
            audio=str(audio),
            duration=round(duration, 3),
            peaks=peaks,
        )
        return result

    def _spoken(self, job: Path, data: dict[str, Any]) -> dict[str, Any]:
        """The scenario as the narration reads it: after the legacy clean-up, which ``prepare``
        recorded. A scenario that does not validate (being edited) is compared as written."""
        try:
            return self._scenario(job)
        except BridgeError:
            return data

    def _words_changed(self, job: Path, data: dict[str, Any], audio: Path) -> bool:
        """Whether the lines or their language differ from the recorded ones (by the sidecar;
        recordings made before it existed fall back to "scenario saved after the recording")."""
        mark = _language_mark(self._module("language").job_language(job))
        try:
            recorded = json.loads((job / NARRATION_LINES).read_text(encoding="utf-8"))
        except (OSError, ValueError):
            newer = (job / "scenario.json").stat().st_mtime > audio.stat().st_mtime + 1
            return newer or bool(mark)  # those recordings are English
        return recorded != narration_lines(data) + mark

    def brief(self, params: dict[str, Any]) -> dict[str, Any]:
        """Rebuild BRIEF.md / veo_brief.json and return the per-scene prompt cards."""
        job = self._job(params)
        result = self._run_stage(job, "brief", self._module("pipeline").brief, job)
        cards_file = job / "veo_brief.json"
        cards = []
        if cards_file.is_file():
            import json

            cards = json.loads(cards_file.read_text(encoding="utf-8"))
        return {"ok": bool(result), "cards": cards}

    # ---- clips (TF-00018/19) ---------------------------------------------
    def clips(self, params: dict[str, Any]) -> dict[str, Any]:
        """The Clips stage: one card per scene with the full Veo prompt, the length to ask for,
        the expected file name, and the imported clip if there is one.

        ``ready`` is false until the narration (and with it ``veo_brief.json``) exists. The
        prompt is built by the legacy ``brief.veo_full_prompt``, so it is exactly the text of
        ``BRIEF.md``.
        """
        job = self._job(params)
        self._recover_import(job)
        return self._clips(job)

    def _clips(self, job: Path) -> dict[str, Any]:
        """``clips`` without the recovery step (an import building its own reply must not
        undo itself: its journal is still there until its very last step)."""
        brief_file = job / "veo_brief.json"
        empty = {
            "job": str(job),
            "ready": False,
            "stale": False,
            "done": 0,
            "total": 0,
            "cards": [],
        }
        if not brief_file.is_file():
            return empty
        try:
            info = json.loads(brief_file.read_text(encoding="utf-8"))
            planned = [c for c in info["clips"] if isinstance(c, dict) and c.get("file")]
        except (OSError, ValueError, KeyError, TypeError) as exc:
            raise BridgeError(
                "The clip list of this video cannot be read. Make the narration again."
            ) from exc
        data = self._spoken(job, self._read_scenario_file(job))
        pipeline, brief, config = (self._module(m) for m in ("pipeline", "brief", "config"))
        topic = data.get("topic") or data.get("title") or job.name
        damaged = BridgeError(
            "The script of this video (scenario.json) is damaged, so its clip cards cannot be "
            "built. Fix the script and make the narration again."
        )
        if not isinstance(data.get("scenes"), list):
            raise damaged
        try:
            scenes = pipeline._full_scenes(data, topic)
        except (AttributeError, TypeError, ValueError, KeyError) as exc:
            raise damaged from exc
        bible = _as_dict(data.get("visual_bible"))
        veo_name = Path(str(info.get("veo_dir") or config.VEO_DIR)).name
        veo_dir = job / (veo_name if veo_name not in ("", ".", "..") else config.VEO_DIR)
        # The tests' stand-in for the pipeline knows no looks.
        look = {"look": brief.job_look(job)} if self.native else {}
        cards = []
        for i, (scene, clip) in enumerate(zip(scenes, planned, strict=False), 1):
            scene = _as_dict(scene)
            target = _seconds(clip.get("target_veo_s"))
            path = veo_dir / Path(str(clip["file"])).name
            cards.append(
                {
                    "index": i,
                    "label": "Outro"
                    if scene.get("_outro")
                    else "Hook"
                    if i == 1
                    else f"Step {i - 1}",
                    "file": path.name,
                    "narration": str(scene.get("narration") or ""),
                    "action": str(scene.get("veo_prompt") or scene.get("image_prompt") or ""),
                    "seconds": _seconds(clip.get("narration_s")),
                    "target": target,
                    "prompt": _action_first(
                        brief.veo_full_prompt(
                            scene.get("veo_prompt") or scene.get("image_prompt"),
                            target,
                            i,
                            len(scenes),
                            bible.get("hands"),
                            bible.get("setting"),
                            bible,
                            **look,
                        )
                    ),
                    "clip": str(path) if path.is_file() else None,
                    "modified": round(path.stat().st_mtime, 3) if path.is_file() else None,
                }
            )
        done = sum(1 for c in cards if c["clip"])
        return {
            **empty,
            "ready": True,
            "stale": len(scenes) != len(planned) or self._words_changed(job, data, brief_file),
            "done": done,
            "total": len(cards),
            "cards": cards,
        }

    def _source(self, params: dict[str, Any]) -> tuple[Path, float]:
        """The dropped or chosen file and its length, checked to be a video FFmpeg can read."""
        src = Path(str(self._require(params, "src"))).expanduser()
        if not src.is_file():
            raise BridgeError(f"File not found: {src}")
        length = float(self._module("ffmpeg_utils").dur(src) or 0.0)
        if not (math.isfinite(length) and length > 0):
            raise BridgeError(
                f"{src.name} is not a video Takeforge can read. Choose the .mp4 file Gemini "
                "downloaded."
            )
        return src, length

    def _scene_of(self, job: Path, params: dict[str, Any]) -> int:
        """The 1-based scene number of the request, checked against this video's clip list."""
        scene = self._scene_number(params)
        total = self.clips({"job": str(job)})["total"]
        if not 1 <= scene <= total:
            raise BridgeError(f"This video has scenes 1 to {total}; there is no scene {scene}.")
        return scene

    def clip_segments(self, params: dict[str, Any]) -> dict[str, Any]:
        """Split a downloaded clip at its hard cuts (the same detection ``add_clip`` uses) and
        make one preview frame per shot in ``<job>/.import/``, so the user can pick the shot
        when Gemini joined several scenes into one file."""
        job = self._job(params)
        if not self.clips({"job": str(job)})["ready"]:
            raise BridgeError("Make the narration first: the clip cards come from it.")
        src, total = self._source(params)
        ff = self._module("ffmpeg_utils")
        cuts = [c for c in ff.scene_cuts(src) if 0.5 < c < total - 0.5]
        bounds = [0.0, *cuts, total]
        previews = job / IMPORT_DIR
        if previews.is_dir() and not previews.is_symlink():
            shutil.rmtree(previews, ignore_errors=True)
        else:
            previews.unlink(missing_ok=True)
        previews.mkdir()
        segments = []
        for n, (start, end) in enumerate(itertools.pairwise(bounds), 1):
            frame = previews / f"{src.stem[:40]}-{n}.jpg"
            try:
                ff.ffmpeg(
                    [
                        "-ss",
                        f"{(start + end) / 2:.3f}",
                        "-i",
                        str(src),
                        "-frames:v",
                        "1",
                        "-vf",
                        "scale=240:-2",
                        str(frame),
                    ]
                )
            except RuntimeError:
                frame = None  # a missing preview never blocks the import
            segments.append(
                {
                    "n": n,
                    "start": round(start, 3),
                    "end": round(end, 3),
                    "seconds": round(end - start, 3),
                    "usable": end - start >= MIN_SHOT_SECONDS,
                    "preview": str(frame) if frame and frame.is_file() else None,
                }
            )
        return {"src": str(src), "duration": round(total, 3), "segments": segments}

    def claude_scene(self, params: dict[str, Any]) -> dict[str, Any]:
        """Turn the painted frames of a drawn scene (JPEGs one after another in ``frames``, made by
        the window from the model's drawing, TF-00187) into ``<job>/claude_scenes/scene-NN.mp4``
        for the user to preview; keeping it imports it like any downloaded clip."""
        job = self._job(params)
        scene = params.get("scene")
        if isinstance(scene, bool) or not isinstance(scene, int) or not 1 <= scene <= 99:
            raise BridgeError("Pick the scene to make first.")
        frames, fps = self._frames(params)
        out_dir = job / CLAUDE_DIR
        if out_dir.is_symlink():
            raise BridgeError("The claude_scenes folder of this video is a link; remove it first.")
        out_dir.mkdir(exist_ok=True)
        name = f"scene-{scene:02d}.mp4"
        # Written beside the old preview first, so a failed draw keeps it.
        part = f"new-{name}"
        # Browsers paint JPEGs in BT.601 full range; video players expect BT.709 limited range.
        colour = (
            "scale=1080:1920:in_range=pc:out_range=tv:in_color_matrix=bt601:out_color_matrix=bt709,"
            "format=yuv420p"
        )
        args = ["-f", "mjpeg", "-framerate", str(fps), "-i", str(frames), "-vf", colour]
        args += ["-c:v", "libx264", "-preset", "veryfast", "-crf", "18"]
        args += ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]
        try:
            self._module("ffmpeg_utils").ffmpeg([*args, "-an", part], cwd=str(out_dir))
            (out_dir / part).replace(out_dir / name)
        finally:
            (out_dir / part).unlink(missing_ok=True)
        return {"path": str(out_dir / name)}

    def _frames(self, params: dict[str, Any]) -> tuple[Path, int]:
        """The file with the JPEGs the window painted, whole, and how many a second has."""
        fps = params.get("fps")
        frames = Path(str(self._require(params, "frames")))
        if fps not in range(10, 61) or not frames.is_file() or not frames.stat().st_size:
            raise BridgeError("The painted frames did not arrive. Try again.")
        with frames.open("rb") as f:
            f.seek(-min(2, frames.stat().st_size), 2)
            if f.read() != b"\xff\xd9":  # the end mark of a JPEG: else the last frames were cut off
                raise BridgeError("The painted frames did not arrive. Try again.")
        return frames, fps

    def gif_ready(self, params: dict[str, Any]) -> dict[str, Any]:
        """Say so when a GIF cannot be made here, before a drawing for one is asked for."""
        if shutil.which("ffmpeg") is None:
            raise BridgeError(
                "FFmpeg is missing. Open Settings → Video engine and press Install media tools."
            )
        return {}

    def picture_gif(self, params: dict[str, Any]) -> dict[str, Any]:
        """Turn the painted frames of a GIF (TF-00206) into ``new.gif`` in its folder, which the
        app keeps as the next version. It loops for ever, with colours picked for it."""
        folder = Path(plain_path(str(self._require(params, "picture"))))
        linked = folder.is_symlink() or folder.is_junction()
        if linked or folder.resolve().parent != (self.root / "pictures").resolve():
            raise BridgeError("That picture is not in the pictures folder.")
        frames, fps = self._frames(params)
        part, name = "part.gif", "new.gif"
        colours = "split[a][b];[a]palettegen[p];[b][p]paletteuse=dither=bayer:bayer_scale=4"
        args = ["-f", "mjpeg", "-framerate", str(fps), "-i", str(frames)]
        try:
            self._module("ffmpeg_utils").ffmpeg(
                [*args, "-filter_complex", colours, "-loop", "0", part], cwd=str(folder)
            )
            (folder / part).replace(folder / name)
        finally:
            (folder / part).unlink(missing_ok=True)
        return {"path": str(folder / name)}

    def carousel(self, params: dict[str, Any]) -> dict[str, Any]:
        """Draw the scenario as carousel slides into ``<job>/carousel/slide-NN.png`` (TF-00114),
        replacing slides made before; returns the upload view with the new slides."""
        job = self._job(params)
        language = self._module("language")
        lang = language.job_language(job)
        try:
            pages = carousel.slides(self._read_scenario_file(job), lang)
        except carousel.CarouselError as exc:
            raise BridgeError(str(exc)) from exc
        config = self._module("config")
        usual = Path(getattr(config, "FONTS", self.root / "fonts")) / "Poppins-Bold.ttf"
        font = usual.with_name(f"{language.font_name(lang, 'Poppins')}-Bold.ttf")
        if not font.is_file():
            raise BridgeError("The Poppins font is missing from the engine folder's fonts folder.")
        out_dir = job / CAROUSEL_DIR
        if out_dir.is_symlink():
            raise BridgeError("The carousel folder of this video is a link; remove it first.")
        out_dir.mkdir(exist_ok=True)
        font_s = "slide.font.ttf"
        shutil.copyfile(font, out_dir / font_s)
        # New slides are drawn as new-slide-NN.png; the old ones are replaced only when all drew.
        # Leftovers of a draw that was killed go first, so they are never renamed in.
        for stale in out_dir.glob("new-slide-*"):
            stale.unlink(missing_ok=True)
        try:
            for i, page in enumerate(pages, 1):
                name = f"new-slide-{i:02d}.png"
                args, files = carousel.render_args(page, f"{i}/{len(pages)}", font_s, name)
                for fname, text in files.items():
                    (out_dir / fname).write_text(text, encoding="utf-8")
                self._module("ffmpeg_utils").ffmpeg(args, cwd=str(out_dir))
        except (RuntimeError, OSError) as exc:
            for new in out_dir.glob("new-slide-*.png"):
                new.unlink(missing_ok=True)
            raise BridgeError(
                f"The slides could not be drawn; the earlier ones are kept. ({_last_line(exc)})"
            ) from exc
        finally:
            for tf in [*out_dir.glob("new-slide-*.txt"), out_dir / font_s]:
                tf.unlink(missing_ok=True)
        for old in out_dir.glob("slide-*.png"):
            old.unlink()
        for new in sorted(out_dir.glob("new-slide-*.png")):
            new.rename(out_dir / new.name.removeprefix("new-"))
        return self.upload({"job": str(job)})

    def add_clip(self, params: dict[str, Any]) -> dict[str, Any]:
        """Import a downloaded clip as one scene's video (legacy ``pipeline.add_clip``).

        A file with several shots keeps shot ``segment`` (1-based; default the last one, the
        scene Gemini added). A clip already in place moves to ``old_clips/``. Returns the
        updated Clips stage.
        """
        job = self._job(params)
        src, _ = self._source(params)
        scene = self._scene_of(job, params)
        segment = params.get("segment")
        if segment is not None:
            segment = whole_number(segment, "Shot", "2")
        target = self._clip_path(job, scene)
        old_clips = job / "old_clips"
        had_old_clips = old_clips.exists()
        kept_before = set(old_clips.glob("*")) if old_clips.is_dir() else set()
        # Our own copy of the scene's clip (a hard link: no extra disk space), so a failed
        # import can always restore exactly what was there, whatever the legacy step did.
        if (job / IMPORT_JOURNAL).is_symlink() or (job / IMPORT_JOURNAL).is_dir():
            raise BridgeError(
                f"A folder or link named {IMPORT_JOURNAL} is in this video's folder and in the "
                "way. Move it out of the folder, then try again."
            )
        try:
            keep = _keep_copy(target, job / f".keep-{target.name}")
            (job / IMPORT_JOURNAL).write_text(
                json.dumps(
                    {
                        "clip": target.name,
                        "keep": keep.name if keep else None,
                        "old_clips": had_old_clips,
                        "kept_before": sorted(p.name for p in kept_before),
                        # Name, size and time: legacy names a moved clip by the second, so a
                        # new copy can carry the name of an old one.
                        "kept_stamps": {p.name: _stamp(p) for p in kept_before},
                    }
                ),
                encoding="utf-8",
            )
        except OSError as exc:
            raise BridgeError(
                f"Takeforge cannot write in this video's folder ({exc.strerror or exc}). Check "
                "the folder is not read-only and the disk is not full, then try again."
            ) from exc

        def undo() -> None:
            _restore(target, keep, old_clips, kept_before)
            if not had_old_clips and old_clips.is_dir() and not any(old_clips.iterdir()):
                old_clips.rmdir()  # the legacy step made it for nothing
            (job / IMPORT_JOURNAL).unlink(missing_ok=True)

        failed = BridgeError(
            f"{src.name} could not be used for scene {scene}. Choose the .mp4 Gemini "
            "downloaded and try again."
        )
        too_short = self._short_shot(src, segment)
        try:
            out = self._run_stage(
                job, "add_clip", self._module("pipeline").add_clip, job, src, scene, segment
            )
        # FFmpeg refused the file, or a file operation failed (on Windows a rename onto an
        # existing name raises instead of replacing it).
        except (RuntimeError, OSError) as exc:
            undo()
            raise (too_short or failed) from exc
        except BaseException:
            undo()
            raise
        if out is None:  # e.g. the file has no such shot
            undo()
            raise too_short or failed
        shutil.rmtree(job / IMPORT_DIR, ignore_errors=True)
        # The UI compares this with the narration: a truncated download imports as a short clip.
        length = float(self._module("ffmpeg_utils").dur(Path(out)) or 0.0)
        reply = {
            **self._clips(job),
            "imported": scene,
            "seconds": round(length, 3) if math.isfinite(length) else 0.0,
        }
        # Last, so a Cancel at any earlier point is still undone by the next call (issue #55).
        if keep is not None:
            keep.unlink(missing_ok=True)
        (job / IMPORT_JOURNAL).unlink(missing_ok=True)
        return reply

    def _short_shot(self, src: Path, segment: int | None) -> BridgeError | None:
        """The error to give when the chosen shot is a sliver too short to cut, else ``None``.

        Only asked after an import failed, so a good import never pays for the extra scan; any
        trouble in here just means "no better explanation"."""
        try:
            ff = self._module("ffmpeg_utils")
            total = float(ff.dur(src))
            cuts = [c for c in ff.scene_cuts(src) if 0.5 < c < total - 0.5]
            bounds = [0.0, *cuts, total]
            shots = list(itertools.pairwise(bounds))
            number = segment or len(shots)
            start, end = shots[number - 1]
        except Exception:  # a diagnosis must never hide the real failure
            return None
        if end - start >= MIN_SHOT_SECONDS:
            return None
        return BridgeError(
            f"Shot {number} lasts only {end - start:.2f} s, too short to be a scene (the cut "
            "detection found a single frame). Pick a longer shot."
        )

    def _recover_import(self, job: Path) -> None:
        """Put a scene back as it was when its import was killed (Cancel, or the app quit).

        The worker answers one call at a time, so a journal found here belongs to an import
        that is no longer running. Its clip is restored from the safety copy (or removed if the
        scene had none, since the import never finished), and the copy the legacy step moved to
        ``old_clips/`` is dropped."""
        journal = job / IMPORT_JOURNAL
        if not journal.is_file() or journal.is_symlink():
            # Killed before the journal was written, or something that is no journal (a folder
            # made by hand) is in its place: only the safety copies go; the clip is untouched.
            for stale in job.glob(".keep-*"):
                if stale.is_file() and not stale.is_symlink():
                    stale.unlink(missing_ok=True)
            return
        try:
            info = json.loads(journal.read_text(encoding="utf-8"))
            if not isinstance(info, dict):
                raise ValueError("journal is not an object")
        except (OSError, ValueError):
            journal.unlink(missing_ok=True)
            for stale in job.glob(".keep-*"):
                if stale.is_file() and not stale.is_symlink():
                    stale.unlink(missing_ok=True)
            return
        try:
            veo = job / self._module("config").VEO_DIR
            clip = veo / Path(str(info["clip"])).name
            keep_name = info.get("keep")
            keep = job / Path(str(keep_name)).name if keep_name else None
            old_clips = job / "old_clips"
            stamps = info.get("kept_stamps") if isinstance(info.get("kept_stamps"), dict) else {}
            before = {
                old_clips / Path(str(n)).name
                for n in info.get("kept_before") or []
                # A same-named file that is not the one noted was written since: not "before".
                if not (old_clips / Path(str(n)).name).exists()
                or stamps.get(str(n)) in (None, _stamp(old_clips / Path(str(n)).name))
            }
            if keep is None or keep.is_file():
                _restore(clip, keep, old_clips, before)
            else:
                # The safety copy is gone (removed by hand, or killed while finishing): the
                # clip the legacy step moved away is the scene's clip, if it got that far.
                moved = sorted(
                    (
                        p
                        for p in (old_clips.glob(f"{clip.stem}_*") if old_clips.is_dir() else [])
                        if p not in before and p.is_file()
                    ),
                    key=lambda p: p.stat().st_mtime,
                )
                if moved:
                    os.replace(moved[-1], clip)
            if not info.get("old_clips") and old_clips.is_dir() and not any(old_clips.iterdir()):
                old_clips.rmdir()
        except (OSError, KeyError, TypeError):
            pass  # nothing more can be done safely; the journal must not block the next call
        journal.unlink(missing_ok=True)

    def _clip_path(self, job: Path, scene: int) -> Path:
        """Where the legacy ``add_clip`` writes scene ``scene``'s clip (its own naming rule)."""
        name = getattr(self._module("brief"), "clip_name", None)
        file_name = name(scene) if callable(name) else f"{scene:02d}.mp4"
        return job / self._module("config").VEO_DIR / Path(str(file_name)).name

    # ---- video (TF-00020) -------------------------------------------------
    def video(self, params: dict[str, Any]) -> dict[str, Any]:
        """The Video stage: whether every clip is in, what is missing, and the built video.

        ``stale`` is true when a clip or the narration changed after the video was built.
        """
        job = self._job(params)
        self._recover_import(job)
        self._recover_assembly(job)
        stage = self._clips(job)
        narrated = stage["ready"] and (job / "narration.wav").is_file()
        missing = [
            {"index": c["index"], "label": c["label"]} for c in stage["cards"] if not c["clip"]
        ]
        video = job / "video.mp4"
        built = video.is_file()
        result: dict[str, Any] = {
            "job": str(job),
            "narrated": narrated,
            "ready": narrated and stage["total"] > 0 and not missing,
            "missing": missing,
            "video": str(video) if built else None,
            "modified": round(video.stat().st_mtime, 3) if built else None,
            "duration": 0.0,
            "stale": False,
            "restyled": built and self._restyled(job),
            "thumbnails": sorted(str(p) for p in job.glob("thumbnail_*.png")) if built else [],
            "upload_text": str(job / "youtube.txt") if (job / "youtube.txt").is_file() else None,
        }
        if built:
            length = float(self._module("ffmpeg_utils").dur(video) or 0.0)
            result["duration"] = round(length, 3) if math.isfinite(length) else 0.0
            built_at = video.stat().st_mtime
            inputs = [Path(c["clip"]) for c in stage["cards"] if c["clip"]]
            inputs.append(job / "narration.wav")
            result["stale"] = any(p.is_file() and p.stat().st_mtime > built_at + 1 for p in inputs)
        return result

    # ---- upload (TF-00021) ------------------------------------------------
    def upload(self, params: dict[str, Any]) -> dict[str, Any]:
        """What to paste into YouTube: title, description and hashtags from ``youtube.txt``
        (written by the build), the thumbnails, and whether the video was marked published."""
        job = self._job(params)
        text_file = job / "youtube.txt"
        result: dict[str, Any] = {
            "job": str(job),
            "ready": text_file.is_file(),
            "title": "",
            "description": "",
            "hashtags": "",
            "edited": False,
            "original": None,
            "thumbnails": sorted(str(p) for p in job.glob("thumbnail_*.png")),
            "published": None,
            "srt": (job / SRT_FILE).is_file(),
            "captions": {"tiktok": "", "instagram": ""},
            "carousel": sorted(str(p) for p in (job / CAROUSEL_DIR).glob("slide-*.png")),
        }
        if text_file.is_file():
            try:
                edit = _upload_edit(job)
                result["edited"] = edit is not None
                original = parse_upload_text(text_file.read_text(encoding="utf-8"))
                result["original"] = original
                result.update(edit or original)
                result["captions"] = captions(
                    result["title"], result["description"], result["hashtags"]
                )
            except (OSError, UnicodeDecodeError) as exc:
                raise BridgeError(
                    "The upload text of this video cannot be read. Build the video again."
                ) from exc
        result["published"] = self._published(job)
        return result

    def save_upload_text(self, params: dict[str, Any]) -> dict[str, Any]:
        """Keep the user's own title, description and hashtags. Saving the text the build wrote
        takes the user's version away again."""
        job = self._job(params)
        target = job / UPLOAD_EDIT_FILE
        text = params.get("text")
        if not isinstance(text, dict):
            raise BridgeError("That upload text cannot be used.")
        typed = {name: str(text.get(name) or "").strip() for name in UPLOAD_FIELDS}
        if typed == self.upload({"job": str(job)})["original"]:
            with _plain_disk_error("text"):
                target.unlink(missing_ok=True)
            return self.upload({"job": str(job)})
        title, description, tags = typed.values()
        title = " ".join(title.split())
        description = description.replace("\r\n", "\n").strip()
        words = (w.strip(".:!?()[]{}\"'-") for w in re.split(r"[\s,;،、#]+", tags))
        hashtags = " ".join(f"#{word}" for word in words if word)
        if not title:
            raise BridgeError("The title is empty. YouTube needs one.")
        if len(title) > YOUTUBE_TITLE_LIMIT:
            raise BridgeError(
                f"The title has {len(title)} characters; YouTube allows {YOUTUBE_TITLE_LIMIT}."
            )
        size = len(f"{description}\n\n{hashtags}".encode())
        if size > YOUTUBE_DESCRIPTION_LIMIT:
            raise BridgeError(
                "The description with its hashtags is too long for YouTube. Shorten it by about "
                f"{size - YOUTUBE_DESCRIPTION_LIMIT} characters."
            )
        if re.search("[<>]", title + description + hashtags):
            raise BridgeError("YouTube does not accept the signs < and >. Take them out.")
        edit = dict(zip(UPLOAD_FIELDS, (title, description, hashtags), strict=True))
        tmp = target.with_suffix(".tmp")
        with _plain_disk_error("text"):
            tmp.write_text(json.dumps(edit, indent=2, ensure_ascii=False), encoding="utf-8")
            os.replace(tmp, target)
        return self.upload({"job": str(job)})

    @staticmethod
    def _published(job: Path) -> dict[str, Any] | None:
        try:
            info = json.loads((job / PUBLISHED_FILE).read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return None
        if not isinstance(info, dict) or not isinstance(info.get("at"), str):
            return None
        url = info.get("url")
        return {"at": info["at"], "url": url if isinstance(url, str) and url else None}

    def save_published(self, params: dict[str, Any]) -> dict[str, Any]:
        """Mark the video published (with its YouTube link, optional) or not published."""
        job = self._job(params)
        if not (job / "video.mp4").is_file():
            raise BridgeError("Build the video first; only a built video can be published.")
        target = job / PUBLISHED_FILE
        if not params.get("published"):
            target.unlink(missing_ok=True)
            return self.upload({"job": str(job)})
        url = str(params.get("url") or "").strip()
        if url and not YOUTUBE_URL.fullmatch(url):
            raise BridgeError(
                "That is not a YouTube link. Paste the link YouTube shows for the video, "
                "e.g. https://youtube.com/shorts/…, or leave it empty."
            )
        info = {"at": time.strftime("%Y-%m-%dT%H:%M:%S%z"), "url": url or None}
        tmp = target.with_suffix(".tmp")
        tmp.write_text(json.dumps(info, indent=2), encoding="utf-8")
        os.replace(tmp, target)
        return self.upload({"job": str(job)})

    def _recover_assembly(self, job: Path) -> None:
        """Undo a build that was killed (Cancel, or the app quit): its half-written
        ``video.mp4`` goes, and the video built before it comes back."""
        marker = job / ASSEMBLY_MARKER
        if not marker.exists():
            return
        previous = job / PREVIOUS_VIDEO
        try:
            moved = bool(json.loads(marker.read_text(encoding="utf-8")).get("moved", True))
        except (OSError, ValueError, AttributeError):
            moved = True
        if previous.is_file():
            # The old video was set aside, after its extras: what is in the job now is the
            # stopped build's. The extras go first, while `previous` still says so.
            # (v0.1.3 moved the video first: without the folder, the extras are still the old ones.)
            if (job / EXTRAS_DIR).is_dir():
                for path in _extras(job):
                    path.unlink(missing_ok=True)
            os.replace(previous, job / "video.mp4")
        elif not moved:
            # A first build: nothing was built before, so a video.mp4 here is the stopped one.
            (job / "video.mp4").unlink(missing_ok=True)
        # Otherwise the old video is in place: the build stopped before it was set aside, or
        # an earlier recovery stopped here. Its extras may still be aside.
        _restore_extras(job)
        if marker.is_dir() and not marker.is_symlink():
            shutil.rmtree(marker, ignore_errors=True)
        else:
            marker.unlink(missing_ok=True)

    def _progress(self, job: Path, stage: str, **extra: Any) -> None:
        self.server.notify(
            "progress", {"job": str(job), "stage": stage, "state": "started", **extra}
        )

    def assemble(self, params: dict[str, Any]) -> dict[str, Any]:
        """Build ``video.mp4``: fit every clip to its narration, join them, subtitles,
        mix narration and music, thumbnails and the upload text. Returns the Video stage.

        Replays the legacy ``pipeline.assemble`` step by step (it opens a Finder window and
        prints progress bars). Progress: ``fit`` per scene (``index``/``total``), ``join``,
        ``subtitles``, ``mix``, ``thumbnails``, ``upload_text``. The video built before stays
        until the new one is complete; a killed build is undone by the next call.
        ``record_topic`` (default true) adds the topic to the pipeline's log of made videos.
        """
        job = self._job(params)
        self._recover_import(job)  # never assemble a half-written clip of a killed import
        self._recover_assembly(job)
        stage = self._clips(job)
        if not (stage["ready"] and (job / "narration.wav").is_file()):
            raise BridgeError("Make the narration first (Voice stage); the video is built on it.")
        missing = [f"{c['index']} · {c['label']}" for c in stage["cards"] if not c["clip"]]
        if missing:
            raise BridgeError(
                "Clips are missing for: " + ", ".join(missing) + ". Import them on the Clips stage."
            )
        data = self._scenario(job)
        topic = data.get("topic") or data.get("title") or job.name
        try:
            durations = scene_durations(
                json.loads((job / "timing.json").read_text(encoding="utf-8"))
            )
        except (OSError, ValueError, TypeError, OverflowError) as exc:
            raise BridgeError(
                "The narration files of this video cannot be read. Make the narration again."
            ) from exc
        pipeline, render, brief, ff = (
            self._module(m) for m in ("pipeline", "render", "brief", "ffmpeg_utils")
        )
        scenes = pipeline._full_scenes(data, topic)
        if len(durations) != len(scenes) or self._words_changed(job, data, job / "narration.wav"):
            raise BridgeError(
                "The script or the language changed after the narration was made. Make the "
                "narration again."
            )

        video, previous, marker = job / "video.mp4", job / PREVIOUS_VIDEO, job / ASSEMBLY_MARKER
        moved = video.is_file()
        previous.unlink(missing_ok=True)
        _drop_extras(job)
        marker.write_text(json.dumps({"started": time.time(), "moved": moved}), encoding="utf-8")
        if moved:
            _set_aside_extras(job)  # before the video: see _recover_assembly
            os.replace(video, previous)
        self._note_style(job)
        current = "fit"
        warning: str | None = None
        try:
            veo = job / self._module("config").VEO_DIR
            (job / "scenes").mkdir(exist_ok=True)
            parts = []
            for i, (scene, length) in enumerate(zip(scenes, durations, strict=True), 1):
                self._progress(job, "fit", index=i, total=len(scenes))
                scene = _as_dict(scene)
                out = job / "scenes" / brief.clip_name(i)
                render.fit_clip(
                    veo / brief.clip_name(i),
                    length,
                    out,
                    start=scene.get("clip_start") or 0.0,
                    speed=scene.get("clip_speed") or 1.0,
                )
                if i == len(scenes):
                    render.cta_banner(
                        out, data.get("language") or {}
                    )  # "LIKE & SUBSCRIBE" on the outro
                parts.append(out)
            current = "join"
            self._progress(job, current)
            (job / "concat_list.txt").write_text(
                "".join(f"file 'scenes/{p.name}'\n" for p in parts), encoding="utf-8"
            )
            ff.ffmpeg(
                [
                    "-f",
                    "concat",
                    "-safe",
                    "0",
                    "-i",
                    "concat_list.txt",
                    "-c",
                    "copy",
                    "video_raw.mp4",
                ],
                cwd=job,
            )
            current = "subtitles"
            self._progress(job, current)
            self._module("subtitles").make_subs(
                job, [_as_dict(s).get("narration") or "" for s in scenes], durations
            )
            current = "mix"
            self._progress(job, current)
            if self._module("mux").mux(job) is False:
                warning = (
                    "The video is ready, but without subtitles: this FFmpeg could not draw them. "
                    "Open Settings → Video engine, press Install media tools, then build it again."
                )
            if not video.is_file():
                raise RuntimeError("FFmpeg did not write video.mp4")
            current = "thumbnails"
            self._progress(job, current)
            self._module("thumbnails").make_thumbnails(job, data, parts)
            current = "upload_text"
            self._progress(job, current)
            self._module("youtube").write_youtube(job, data)
        except (
            RuntimeError,
            OSError,
            ImportError,
            ValueError,
            KeyError,
            TypeError,
            AttributeError,
        ) as exc:
            # A broken pipe is the app being gone (it quit), not a failed thumbnail.
            gone = isinstance(exc, BrokenPipeError)
            if current in ("thumbnails", "upload_text") and video.is_file() and not gone:
                # The video itself is complete; only its extras failed. Keep it (a rebuild takes
                # minutes) and say what is missing.
                warning = f"{warning} " if warning else ""
                warning += (
                    f"The video is ready, but {ASSEMBLY_STEPS.get(current, current)} stopped: "
                    f"{_last_line(exc)} Build the video again to get the thumbnails and the "
                    "upload text."
                )
            else:
                self._recover_assembly(job)
                raise BridgeError(
                    f"Building the video stopped at {ASSEMBLY_STEPS.get(current, current)}: "
                    f"{_last_line(exc)}"
                ) from exc
        marker.unlink(missing_ok=True)  # first: from here on the new video is the video
        previous.unlink(missing_ok=True)
        _drop_extras(job)
        if params.get("record_topic", True):
            try:
                self._module("topics").append_topic(topic, data.get("title"), _channel(job))
            except Exception as exc:
                print(f"warning: topic log not updated: {exc}", file=sys.stderr)
        result = self.video({"job": str(job)})
        if warning:
            result["warning"] = warning
        return result
