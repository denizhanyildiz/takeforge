"""Bridge to the legacy ``shorts`` pipeline (M1, ADR-0006).

Exposes the proven pipeline in ``~/Documents/shorts`` as JSON-RPC methods so every step becomes a
screen in the app — the user never runs the ``shorts`` CLI. The legacy functions print their
findings; here we call the underlying pure functions instead and return structured data the UI
can render.

Memory: the legacy package is imported lazily, per method. Light methods (health, topics,
duplicates, check, cast) never import the TTS/Whisper stack; only ``prepare``/``assemble`` do.

Method names are ``shorts.<verb>``; all params/results are JSON objects. Long steps send
``progress`` notifications: ``{"job": str, "stage": str, "state": "started" | "finished"}``.
Cancelling a long step = the host terminates the worker; every legacy step is restartable.
"""

from __future__ import annotations

import difflib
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
from pathlib import Path
from typing import Any

from .rpc import Server

#: Similarity (0..1) at or above which a new topic counts as a duplicate of a produced one.
DUPLICATE_THRESHOLD = 0.8

#: Legacy rule blocks (``shorts.prompts``) for the hand-off prompt, in reading order. Blocks that
#: another block already embeds (SCENARIO_GUIDE contains ACCURACY/VOICE, VEO_PROMPT_GUIDE contains
#: REALISM) are skipped so the chat model reads every rule exactly once.
PROMPT_BLOCKS = (
    "SCENARIO_GUIDE",
    "ACCURACY_RULES",
    "VOICE_RULES",
    "VEO_PROMPT_GUIDE",
    "REALISM_RULES",
)

#: Upper bound on pasted scenario text; a real scenario is a few kilobytes.
MAX_SCENARIO_CHARS = 200_000

#: Entity name ``casting.cast_list`` uses for the channel-wide presenter hands. An edited answer
#: becomes a per-video ``visual_bible["hands"]`` override; the unchanged default is not copied.
HANDS_DEFAULT_ENTITY = "hands (channel default)"

#: Upper bound on one cast answer (a look is a sentence or two).
MAX_ANSWER_CHARS = 2_000

#: Sidecar written by ``prepare``: the lines that were read aloud, so ``narration`` can tell
#: whether the words changed since (a re-saved cast changes the file, not the words).
NARRATION_LINES = "narration_lines.json"

#: Preview frames of a dropped clip's shots live here until the clip is imported.
IMPORT_DIR = ".import"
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

_FENCE = re.compile(r"```[ \t]*(?:json|JSON)?[ \t]*\r?\n(.*?)```", re.S)


class BridgeError(RuntimeError):
    """A user-facing error with a plain-language remedy (never a stack trace in the UI)."""

    #: Tells the RPC server to send the message as-is (code -32000) for the UI to show.
    public = True


def similar_topics(topic: str, produced: list[dict[str, Any]], limit: int = 3) -> list[dict]:
    """Rank produced videos by similarity to ``topic`` (case/space-insensitive, best first)."""

    def norm(text: str) -> str:
        words = text.lower().replace("how to", " ").split()
        return " ".join(words)

    wanted = norm(topic)
    scored = []
    for item in produced:
        candidates = [item.get("topic") or "", item.get("title") or ""]
        score = max(difflib.SequenceMatcher(None, wanted, norm(c)).ratio() for c in candidates)
        scored.append({**item, "score": round(score, 3)})
    scored.sort(key=lambda r: r["score"], reverse=True)
    return scored[:limit]


#: Below this similarity the pasted scenario is probably about another subject (warn only).
TOPIC_MISMATCH_BELOW = 0.5


def topic_mismatch(job_topic: str, pasted: dict[str, Any]) -> str | None:
    """A warning when the pasted scenario's topic/title look unrelated to the job topic.

    Never blocks: the job topic is kept either way, the user just gets a heads-up that the chat
    may have answered a different question.
    """
    if not job_topic.strip():
        return None
    candidates = [str(pasted.get(k) or "") for k in ("topic", "title")]
    candidates = [c for c in candidates if c.strip() and c.strip() != "How to ..."]
    if not candidates:
        return None
    best = similar_topics(job_topic, [{"topic": c} for c in candidates], limit=1)[0]
    if best["score"] >= TOPIC_MISMATCH_BELOW:
        return None
    return (
        f"Heads-up: the pasted scenario looks like it is about “{best['topic']}”, but this video "
        f"is “{job_topic}”. It was saved anyway — check it is the right reply."
    )


def extract_scenario_json(text: str) -> dict[str, Any]:
    """Parse a scenario pasted from a chat reply.

    Accepts bare JSON, a fenced ```json block (the first one that parses), or JSON surrounded by
    a short chat preamble (first ``{`` to last ``}``). Raises :class:`BridgeError` in plain words.
    """
    text = (text or "").strip()
    if not text:
        raise BridgeError("Paste the JSON reply from your chat first.")
    if len(text) > MAX_SCENARIO_CHARS:
        raise BridgeError("That paste is far too long for a scenario; copy only the JSON reply.")
    candidates = [m.group(1) for m in _FENCE.finditer(text)]
    candidates.append(text)
    start, end = text.find("{"), text.rfind("}")
    if 0 <= start < end:
        candidates.append(text[start : end + 1])
    last_error: json.JSONDecodeError | None = None
    for candidate in candidates:
        try:
            data = json.loads(candidate)
        except json.JSONDecodeError as exc:
            last_error = last_error or exc
            continue
        if isinstance(data, dict):
            return data
    if last_error is None:
        raise BridgeError("The reply must be one JSON object ({ ... }), not a list or text.")
    raise BridgeError(
        f"The reply is not valid JSON (line {last_error.lineno}, column {last_error.colno}: "
        f"{last_error.msg}). Ask the chat to reply with the JSON only, then paste it again."
    )


def scene_prompts(data: dict[str, Any]) -> list[tuple[str, str]]:
    """``(label, veo_prompt)`` for every scene and the outro, labelled like the legacy reports."""
    items = [
        (f"scene {i}", s.get("veo_prompt") or "") for i, s in enumerate(data.get("scenes") or [], 1)
    ]
    if data.get("outro"):
        items.append(("outro", data["outro"].get("veo_prompt") or ""))
    return items


def _entity_word(word: str) -> re.Pattern[str]:
    """Whole-word match with a plural, the way ``casting`` recognises an entity in a prompt."""
    return re.compile(rf"\b{re.escape(word)}(?:e?s)?\b", re.I)


def describe_validation_error(exc: Exception) -> str:
    """Turn a pydantic ``ValidationError`` (or plain ``ValueError``) into one readable line."""
    errors = getattr(exc, "errors", None)
    if not callable(errors):
        return str(exc)
    parts = []
    for err in errors():
        where = ".".join(str(p) for p in err.get("loc", ())) or "scenario"
        msg = str(err.get("msg", "invalid")).removeprefix("Value error, ")
        parts.append(f"{where}: {msg}")
    return "; ".join(parts) or str(exc)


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
    return [p for p in [job / "youtube.txt", *job.glob("thumbnail*")] if p.is_file()]


def _set_aside_extras(job: Path) -> None:
    keep = job / EXTRAS_DIR
    keep.mkdir(exist_ok=True)
    for path in _extras(job):
        os.replace(path, keep / path.name)


def _restore_extras(job: Path) -> None:
    keep = job / EXTRAS_DIR
    if not keep.is_dir():
        return
    for path in _extras(job):
        path.unlink(missing_ok=True)  # the stopped build's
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


class ShortsBridge:
    """Registers ``shorts.*`` methods on a :class:`Server` for one legacy checkout."""

    def __init__(self, server: Server, legacy_root: Path) -> None:
        self.server = server
        self.root = legacy_root.expanduser().resolve()
        for name in (
            "health",
            "topics",
            "duplicates",
            "new_job",
            "scenario_prompt",
            "save_scenario",
            "saved_scenario",
            "check",
            "cast",
            "save_cast",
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
        ):
            server.method(f"shorts.{name}")(getattr(self, name))

    # ---- helpers ---------------------------------------------------------
    def _module(self, name: str) -> Any:
        """Import ``shorts.<name>`` from the legacy checkout (cached by Python after first use)."""
        if not (self.root / "shorts" / "__init__.py").exists():
            raise BridgeError(
                f"No shorts pipeline found in {self.root}. "
                "Choose the folder in Settings → Pipeline."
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
        job = Path(str(self._require(params, "job"))).expanduser()
        if not (job / "scenario.json").is_file():
            raise BridgeError(f"Job folder {job} has no scenario.json.")
        return job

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
                f"{path} is damaged and cannot be read{where}. Restore scenario.prev.json "
                "or paste the scenario again."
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

    @staticmethod
    def _write_scenario(job: Path, scenario: dict[str, Any]) -> None:
        """Keep the current file as ``scenario.prev.json``, then replace it atomically."""
        current_file = job / "scenario.json"
        shutil.copyfile(current_file, job / "scenario.prev.json")
        tmp = job / "scenario.json.tmp"
        try:
            tmp.write_text(json.dumps(scenario, indent=2, ensure_ascii=False), encoding="utf-8")
            os.replace(tmp, current_file)
        finally:
            tmp.unlink(missing_ok=True)  # never leave a half-written temp file behind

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
        """Dependency checklist for Settings → Pipeline (each item: ok + remedy)."""
        checks: list[dict[str, Any]] = []

        def add(name: str, ok: bool, remedy: str = "") -> None:
            checks.append({"name": name, "ok": ok, "remedy": "" if ok else remedy})

        add(
            "pipeline folder",
            (self.root / "shorts" / "__init__.py").exists(),
            "Choose the shorts folder in Settings → Pipeline.",
        )
        add(
            "python 3.12+",
            sys.version_info >= (3, 12),
            "Select the pipeline's Python 3.12 environment.",
        )
        voices = sorted(p.stem for p in (self.root / "voices").glob("*.pt"))
        add("narration voices", bool(voices), "Voice files are missing from the voices folder.")
        ffmpeg = shutil.which("ffmpeg")
        libass = False
        if ffmpeg:
            out = subprocess.run(
                [ffmpeg, "-hide_banner", "-filters"], capture_output=True, text=True, timeout=20
            ).stdout
            libass = " ass " in out or " subtitles " in out
        add("ffmpeg", ffmpeg is not None, "FFmpeg is not installed.")
        add(
            "ffmpeg subtitles (libass)",
            libass,
            "This FFmpeg cannot burn subtitles; install the build with libass.",
        )
        return {
            "ok": all(c["ok"] for c in checks),
            "checks": checks,
            "voices": voices,
            "python": sys.executable,
            "root": str(self.root),
        }

    def topics(self, _params: dict[str, Any]) -> list[dict[str, Any]]:
        """Every produced video (topic, title, date)."""
        return self._module("topics").load_topics()

    def duplicates(self, params: dict[str, Any]) -> dict[str, Any]:
        """Closest produced videos for a topic and whether it is blocked as a duplicate."""
        if not str(params.get("topic") or "").strip():
            raise BridgeError("Type a topic first.")
        topic = str(params["topic"]).strip()
        matches = similar_topics(topic, self._module("topics").load_topics())
        blocked = bool(matches) and matches[0]["score"] >= DUPLICATE_THRESHOLD
        return {"blocked": blocked, "threshold": DUPLICATE_THRESHOLD, "matches": matches}

    def new_job(self, params: dict[str, Any]) -> dict[str, Any]:
        """Create a job folder with a scenario template; refuses blocked duplicates."""
        dup = self.duplicates(params)
        if dup["blocked"] and not params.get("force"):
            best = dup["matches"][0]
            raise BridgeError(
                f"Too similar to an existing video: {best.get('title') or best.get('topic')}."
            )
        job = self._module("pipeline").new_job(str(params["topic"]).strip())
        return {"job": str(job)}

    def scenario_prompt(self, params: dict[str, Any]) -> dict[str, Any]:
        """The full hand-off prompt for the user's own chat model (screen 2, manual writer)."""
        job = self._job(params)
        current = self._read_scenario_file(job)
        topic = str(current.get("topic") or "").strip()
        if not topic:
            raise BridgeError(f"Job folder {job} has no topic in scenario.json.")
        prompts = self._module("prompts")
        blocks: list[str] = []
        for name in PROMPT_BLOCKS:
            block = getattr(prompts, name, None)
            if isinstance(block, str) and block.strip() and not any(block in b for b in blocks):
                blocks.append(block.strip())
        shape = {
            "topic": topic,
            "title": "How to ...",
            "title_hashtags": ["#shorts", "#..."],
            "description": "...",
            "hashtags": ["#shorts", "#howto", "#..."],
            "thumbnail_hook": ["WORD", "WORD", "WORD"],
            "verified_steps": {"method": "...", "steps": ["...", "..."], "tip": "..."},
            "review_changes": ["what you corrected while fact-checking, or nothing"],
            "visual_bible": {"setting": "...", "<object>": "one fixed description"},
            "scenes": [
                {"narration": "hook", "veo_prompt": "..."},
                {"narration": "one verified step", "veo_prompt": "..."},
                {"narration": "the useful tip", "veo_prompt": "..."},
            ],
            "outro": {"narration": "...", "veo_prompt": "..."},
        }
        prompt = "\n\n".join(
            [
                "You are writing the scenario for one vertical How-to YouTube Short.",
                f"Topic: {topic}",
                *blocks,
                "Exact JSON shape (keys and types; at least 3 scenes and 2 verified steps; "
                "every scene needs a non-empty narration; keep the topic exactly as given):",
                json.dumps(shape, indent=2, ensure_ascii=False),
                "Reply with the JSON object only: no explanations, no markdown, no comments.",
            ]
        )
        return {"job": str(job), "topic": topic, "prompt": prompt}

    def save_scenario(self, params: dict[str, Any]) -> dict[str, Any]:
        """Validate a pasted scenario and write it as the job's ``scenario.json``.

        The previous file is kept as ``scenario.prev.json``. The job's topic is kept, and cast
        approval is reset because a new scenario has a new cast to approve.
        """
        job = self._job(params)
        raw = params.get("scenario")
        data = raw if isinstance(raw, dict) else extract_scenario_json(str(raw or ""))
        current = self._read_scenario_file(job)
        warning = topic_mismatch(str(current.get("topic") or ""), data)
        data = {**data, "topic": current.get("topic") or data.get("topic") or ""}
        data.pop("casting_confirmed", None)
        try:
            scenario = self._module("script").validate_scenario(data)
        except ValueError as exc:  # pydantic ValidationError subclasses ValueError
            raise BridgeError(
                f"The scenario does not fit the required shape: {describe_validation_error(exc)}"
            ) from exc
        self._write_scenario(job, scenario)
        findings, realism = self._findings(scenario)
        return {
            "job": str(job),
            "scenario": scenario,
            "slop": findings,
            "realism": realism,
            "topic_warning": warning,
        }

    def saved_scenario(self, params: dict[str, Any]) -> dict[str, Any]:
        """The scenario already saved for the job, in the shape ``save_scenario`` answers with,
        so the screen can show it without a paste. ``scenario`` is ``None`` while the job still
        has only the template (or a file that is not valid yet)."""
        job = self._job(params)
        try:
            scenario = self._scenario(job)
        except BridgeError:
            return {"job": str(job), "scenario": None, "slop": [], "realism": []}
        findings, realism = self._findings(scenario)
        return {"job": str(job), "scenario": scenario, "slop": findings, "realism": realism}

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

    def cast(self, params: dict[str, Any]) -> dict[str, Any]:
        """Entities the user must approve (for the cast form) and the current status."""
        job = self._job(params)
        data = self._scenario(job)
        config, casting = self._module("config"), self._module("casting")
        ok, problems = casting.casting_status(data, config.VEO_HANDS)
        entities = self._cast_rows(casting, data, config.VEO_HANDS)
        prompts = scene_prompts(data)
        for row in entities:
            row.setdefault("scenes", self._scenes_of(casting, row, prompts))
        return {"ok": ok, "problems": problems, "entities": entities}

    @staticmethod
    def _cast_rows(casting: Any, data: dict[str, Any], hands_default: str) -> list[dict[str, Any]]:
        """The legacy cast list with one hands card.

        A per-video ``visual_bible["hands"]`` override would otherwise appear twice: as the
        channel-default card and as a plain ``hands`` entry, both writing ``bible["hands"]``.
        The default card is kept and shows the override as its current look.
        """
        rows = list(casting.cast_list(data, hands_default))
        default = next((r for r in rows if r["entity"] == HANDS_DEFAULT_ENTITY), None)
        override = next((r for r in rows if r["entity"].lower() == "hands"), None)
        if default is None or override is None:
            return rows
        merged = {**default, "description": override.get("description") or default["description"]}
        return [merged if r is default else r for r in rows if r is not override]

    @staticmethod
    def _scenes_of(casting: Any, row: dict[str, Any], prompts: list[tuple[str, str]]) -> list[str]:
        """Scene labels whose video prompt shows this entity (every scene for the setting)."""
        if row["category"] == "setting":
            return [label for label, _ in prompts]
        if row["entity"] == HANDS_DEFAULT_ENTITY:
            return [
                label
                for label, prompt in prompts
                if "hands" in casting.entities_in(prompt).values()
            ]
        words = list(casting.entities_in(row["entity"])) or [row["entity"]]
        patterns = [_entity_word(w) for w in words]
        return [label for label, prompt in prompts if any(p.search(prompt) for p in patterns)]

    def save_cast(self, params: dict[str, Any]) -> dict[str, Any]:
        """Write the approved looks into ``visual_bible`` and approve the cast.

        ``answers`` maps each entity of :meth:`cast` to its description. Living beings
        (``ask_always``) must be answered explicitly; an empty answer for an object keeps its
        current description. ``casting_confirmed`` is set only when the legacy
        ``casting.uncovered`` reports nothing missing; otherwise nothing is written and the
        error lists what is still missing.
        """
        job = self._job(params)
        answers = params.get("answers")
        if not isinstance(answers, dict):
            raise BridgeError("Missing 'answers' (one description per cast entry).")
        data = self._scenario(job)
        config, casting = self._module("config"), self._module("casting")
        rows = {row["entity"]: row for row in self._cast_rows(casting, data, config.VEO_HANDS)}
        unknown = sorted(set(answers) - set(rows))
        if unknown:
            raise BridgeError(
                "These are not in this video's cast (re-open the cast form): " + ", ".join(unknown)
            )

        bible = dict(data.get("visual_bible") or {})
        must_decide: list[str] = []
        for entity, row in rows.items():
            answer = answers.get(entity)
            if answer is not None and not isinstance(answer, str):
                raise BridgeError(f"The description of '{entity}' must be text.")
            text = (answer or "").strip()
            if len(text) > MAX_ANSWER_CHARS:
                raise BridgeError(f"The description of '{entity}' is too long; keep it short.")
            if not text:
                if row.get("ask_always") and entity != HANDS_DEFAULT_ENTITY:
                    must_decide.append(entity)
                continue
            if entity == HANDS_DEFAULT_ENTITY:
                if text != (row.get("description") or "").strip():
                    bible["hands"] = text
                continue
            # The legacy cast list lowercases names ("Setting" → "setting"): write the look back
            # under the key the scenario already uses instead of adding a second one.
            key = next((k for k in bible if k.lower() == entity.lower()), entity)
            bible[key] = text
        if must_decide:
            raise BridgeError(
                "You must decide how these look (people and animals are never chosen for you): "
                + ", ".join(must_decide)
            )

        updated = {**data, "visual_bible": bible}
        missing = casting.uncovered(updated, config.VEO_HANDS)
        if missing:
            raise BridgeError(
                "Still missing a description: "
                + ", ".join(
                    f"{word} ({info['category']}, {', '.join(info['scenes'])})"
                    for word, info in missing.items()
                )
            )
        updated["casting_confirmed"] = True
        try:
            scenario = self._module("script").validate_scenario(updated)
        except ValueError as exc:
            raise BridgeError(
                f"The cast could not be saved: {describe_validation_error(exc)}"
            ) from exc
        self._write_scenario(job, scenario)
        ok, problems = casting.casting_status(scenario, config.VEO_HANDS)
        return {"job": str(job), "ok": ok, "problems": problems, "visual_bible": bible}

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
        pipeline, tts, brief = (self._module(m) for m in ("pipeline", "tts", "brief"))
        topic = data.get("topic") or data.get("title") or job.name
        scenes = pipeline._full_scenes(data, topic)
        # An old record of the words must never vouch for a new recording that is cut short.
        (job / NARRATION_LINES).unlink(missing_ok=True)
        durations = self._run_stage(job, "narration", tts.make_voice, scenes, job)
        (job / "timing.json").write_text(
            json.dumps({"scene_durations": durations}, indent=2, ensure_ascii=False),
            encoding="utf-8",
        )
        # The words as read aloud: after the legacy clean-up (hype words, spacing), like `data`.
        (job / NARRATION_LINES).write_text(
            json.dumps(narration_lines(data), indent=2, ensure_ascii=False), encoding="utf-8"
        )
        self._run_stage(job, "brief", brief.write_brief, job, data, scenes, durations)
        (job / self._module("config").VEO_DIR).mkdir(exist_ok=True)
        return self.narration({"job": str(job)})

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
        result: dict[str, Any] = {
            "job": str(job),
            "voice": cfg.get("voice") or "",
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

    @staticmethod
    def _words_changed(job: Path, data: dict[str, Any], audio: Path) -> bool:
        """Whether the lines differ from the recorded ones (by the sidecar; recordings made
        before it existed fall back to "scenario saved after the recording")."""
        try:
            recorded = json.loads((job / NARRATION_LINES).read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return (job / "scenario.json").stat().st_mtime > audio.stat().st_mtime + 1
        return recorded != narration_lines(data)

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
                    "seconds": _seconds(clip.get("narration_s")),
                    "target": target,
                    "prompt": brief.veo_full_prompt(
                        scene.get("veo_prompt") or scene.get("image_prompt"),
                        target,
                        i,
                        len(scenes),
                        bible.get("hands"),
                        bible.get("setting"),
                        bible,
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
            "thumbnails": sorted(str(p) for p in job.glob("thumbnail_*.png")),
            "published": None,
        }
        if text_file.is_file():
            try:
                result.update(parse_upload_text(text_file.read_text(encoding="utf-8")))
            except (OSError, UnicodeDecodeError) as exc:
                raise BridgeError(
                    "The upload text of this video cannot be read. Build the video again."
                ) from exc
        result["published"] = self._published(job)
        return result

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
            # The old video was set aside: whatever is at video.mp4 is the stopped build's.
            os.replace(previous, job / "video.mp4")
            _restore_extras(job)
        elif not moved:
            # A first build: nothing was built before, so a video.mp4 here is the stopped one.
            (job / "video.mp4").unlink(missing_ok=True)
        # Otherwise the build stopped before the old video was set aside: it is intact.
        if marker.is_dir() and not marker.is_symlink():
            shutil.rmtree(marker, ignore_errors=True)
        else:
            marker.unlink(missing_ok=True)

    def _progress(self, job: Path, stage: str, **extra: Any) -> None:
        self.server.notify(
            "progress", {"job": str(job), "stage": stage, "state": "started", **extra}
        )

    def assemble(self, params: dict[str, Any]) -> dict[str, Any]:
        """Build ``video.mp4``: fit every clip to its narration, join them, subtitles (Whisper),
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
                "The script changed after the narration was made. Make the narration again."
            )

        video, previous, marker = job / "video.mp4", job / PREVIOUS_VIDEO, job / ASSEMBLY_MARKER
        moved = video.is_file()
        previous.unlink(missing_ok=True)
        _drop_extras(job)
        marker.write_text(json.dumps({"started": time.time(), "moved": moved}), encoding="utf-8")
        if moved:
            os.replace(video, previous)
            _set_aside_extras(job)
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
                    render.cta_banner(out)  # "LIKE & SUBSCRIBE" on the outro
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
            self._module("subtitles").make_subs(job)
            current = "mix"
            self._progress(job, current)
            self._module("mux").mux(job)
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
            if current in ("thumbnails", "upload_text") and video.is_file():
                # The video itself is complete; only its extras failed. Keep it (a rebuild takes
                # minutes) and say what is missing.
                warning = (
                    f"The video is ready, but {ASSEMBLY_STEPS.get(current, current)} stopped: "
                    f"{_last_line(exc)} Build the video again to get the thumbnails and the "
                    "upload text."
                )
            else:
                video.unlink(missing_ok=True)
                if previous.is_file():
                    os.replace(previous, video)
                    _restore_extras(job)
                marker.unlink(missing_ok=True)
                raise BridgeError(
                    f"Building the video stopped at {ASSEMBLY_STEPS.get(current, current)}: "
                    f"{_last_line(exc)}"
                ) from exc
        marker.unlink(missing_ok=True)  # first: from here on the new video is the video
        previous.unlink(missing_ok=True)
        _drop_extras(job)
        if params.get("record_topic", True):
            try:
                self._module("topics").append_topic(topic, data.get("title"))
            except Exception as exc:
                print(f"warning: topic log not updated: {exc}", file=sys.stderr)
        result = self.video({"job": str(job)})
        if warning:
            result["warning"] = warning
        return result
