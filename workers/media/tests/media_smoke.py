"""End-to-end media check with the real libraries: narration, subtitles and a finished video.

Not collected by pytest (it needs requirements-media.txt, FFmpeg with libass and the Kokoro model
from the internet). `.github/workflows/media-smoke.yml` runs it on Windows, where nobody on the
project can try a build by hand. Usage: python tests/media_smoke.py
"""

import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

from takeforge_worker.rpc import Server
from takeforge_worker.shorts_bridge import ShortsBridge

LINES = [
    "Warm the mug first, because a cold one steals the heat.",
    "Don't pour yet; wait 30 seconds.",
    "Now pour slowly, and stop just below the rim.",
]


def main() -> None:
    # Characters that mean something to FFmpeg filters; a drive's ":" comes by itself on Windows.
    root = Path(tempfile.mkdtemp()) / ("it's, [x]" if os.name == "nt" else "it's: a, [x]")
    shutil.copytree(Path(__file__).resolve().parents[1] / "engine-template", root)
    job = root / "output" / "20260101-0000_smoke"
    job.mkdir(parents=True)
    scenes = [{"narration": t, "veo_prompt": "A calm view of the sea at dawn."} for t in LINES]
    scenario = {
        "topic": "How to pour a hot drink",
        "title": "How to Pour a Hot Drink",
        "description": "A short test.",
        "hashtags": ["#shorts"],
        "verified_steps": {"method": "pour", "steps": ["warm", "wait", "pour"], "tip": "slowly"},
        "visual_bible": {"setting": "the open sea at dawn"},
        "scenes": scenes,
        "outro": {"narration": "Thanks for watching.", "veo_prompt": "The sea at dawn."},
        "casting_confirmed": True,
    }
    (job / "scenario.json").write_text(json.dumps(scenario), encoding="utf-8")

    bridge = ShortsBridge(Server(idle_timeout=5), root)
    params = {"job": str(job), "record_topic": False}
    bridge.prepare(params)
    words = [w for _, _, w in json.loads((job / "words.json").read_text(encoding="utf-8"))]
    assert " ".join(words).startswith(" ".join(LINES)), words

    clips = job / "veo_clips"
    clips.mkdir(exist_ok=True)
    for i in range(1, len(scenes) + 2):
        subprocess.run(
            [
                "ffmpeg",
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=s=540x960:r=30:d=8",
                "-pix_fmt",
                "yuv420p",
                str(clips / f"{i:02d}.mp4"),
            ],
            check=True,
        )
    from takeforge_worker.shorts.ffmpeg_utils import has_sound

    assert has_sound(job / "narration.wav") and not has_sound(clips / "01.mp4")
    result = bridge.assemble(params)
    assert result["video"] and not result.get("warning"), result
    subtitles = (job / "subtitles.ass").read_text(encoding="utf-8")
    assert subtitles.count("Dialogue:") >= len(words) and "DON'T" in subtitles
    # mux keeps going without subtitles when FFmpeg cannot burn them; that must not pass here.
    raw, video = (
        subprocess.run(
            [
                "ffmpeg",
                "-v",
                "error",
                "-ss",
                "1",
                "-i",
                str(job / name),
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "gray",
                "-",
            ],
            check=True,
            capture_output=True,
        ).stdout
        for name in ("video_raw.mp4", "video.mp4")
    )
    changed = sum(abs(a - b) > 60 for a, b in zip(raw, video, strict=True))
    assert changed > 500, f"no subtitles on the picture ({changed} pixels differ)"
    from takeforge_worker.shorts import thumbnails

    font = root / "fonts" / "Poppins-Bold.ttf"
    title = ["HOW", "TO", "WATCH", "A", "MARADONA", "LIFE", "DOCUMENTARY", "WITH", "A", "BACKPACK"]
    rows = thumbnails._title_lines(font, title, 64)
    assert " ".join(rows).split() == title and len(rows) > 1, rows
    assert all(thumbnails._width(font, r, 64) <= thumbnails.TEXT_WIDTH for r in rows)
    long = "UNCHARACTERISTICALLY"
    assert thumbnails._width(font, long, thumbnails._fit(font, long, 122)) <= thumbnails.TEXT_WIDTH
    # The title's small lines must be readable on a dark picture too (TF-00192).
    dark = job / "dark"
    dark.mkdir()
    subprocess.run(
        [
            "ffmpeg",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=black:s=1080x1920:d=1",
            str(dark / "01.mp4"),
        ],
        check=True,
    )
    thumbnails.make_thumbnails(dark, {"title": "Make a Glass Bottle"}, [dark / "01.mp4"] * 2)
    from PIL import Image

    for name, box in (
        ("thumbnail_1.png", (0, 130, 1080, 200)),
        ("thumbnail_2.png", (0, 75, 1080, 140)),
    ):
        light = sum(Image.open(dark / name).convert("L").crop(box).histogram()[200:])
        assert light > 1000, f"{name}: the small line cannot be read on a dark picture ({light})"
    rate = subprocess.run(
        [
            "ffprobe",
            "-v",
            "error",
            "-select_streams",
            "a",
            "-show_entries",
            "stream=sample_rate",
            "-of",
            "csv=p=0",
            str(job / "video.mp4"),
        ],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()
    assert rate == "48000", rate
    print(f"ok: {len(words)} words, {changed} subtitle pixels")


if __name__ == "__main__":
    main()
