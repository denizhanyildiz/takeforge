"""Carousel slides (TF-00114): which slides a scenario gives, and a real FFmpeg draw."""

from __future__ import annotations

import shutil
import subprocess
from pathlib import Path

import pytest

from takeforge_worker.carousel import CarouselError, H, W, render_args, slides

DATA = {
    "title": "How to Froth Milk",
    "thumbnail_hook": ["SHAKE", "HEAT"],
    "verified_steps": {
        "steps": ["Fill the jar halfway", " ", "Shake for a minute"],
        "tip": "Use cold milk",
    },
}


def test_cover_then_one_slide_per_step_then_the_tip():
    s = slides(DATA, {})
    assert [x["kicker"] for x in s] == ["", "STEP 1 OF 2", "STEP 2 OF 2", "TIP"]
    assert s[0] == {"kicker": "", "text": "How to Froth Milk", "foot": "SHAKE · HEAT"}
    assert s[2]["text"] == "Shake for a minute"


def test_no_steps_is_refused_in_plain_words():
    with pytest.raises(CarouselError, match="verified steps"):
        slides({"title": "x", "verified_steps": {"steps": []}}, {})


def test_text_reaches_ffmpeg_only_through_files():
    args, files = render_args(
        {"kicker": "TIP", "text": "it's: 50%", "foot": ""}, "1/3", "f.ttf", "s.png"
    )
    assert "it's" not in " ".join(args)
    assert "it's: 50%" in files.values()


def test_long_text_gets_smaller_and_long_words_are_split():
    _, files = render_args({"kicker": "", "text": "W" * 70, "foot": ""}, "1/1", "f.ttf", "s.png")
    lines = [v for k, v in files.items() if ".l" in k]
    assert all(len(line) <= 28 for line in lines) and "".join(lines) == "W" * 70
    args, _ = render_args(
        {"kicker": "", "text": "word " * 300, "foot": ""}, "1/1", "f.ttf", "s.png"
    )
    assert "fontsize=40" in " ".join(args)


FONT = Path("/Library/Fonts/Arial Unicode.ttf")


@pytest.mark.skipif(
    shutil.which("ffmpeg") is None or not FONT.exists(), reason="needs FFmpeg and a font"
)
def test_real_ffmpeg_draws_a_4_by_5_slide(tmp_path: Path):
    shutil.copyfile(FONT, tmp_path / "f.ttf")
    # % and \ are drawn as written (#141), not read as FFmpeg codes.
    args, files = render_args(
        {"kicker": "STEP 1", "text": r"Fill it 50% full, C:\temp", "foot": ""},
        "2/4",
        "f.ttf",
        "s.png",
    )
    for name, text in files.items():
        (tmp_path / name).write_text(text, encoding="utf-8")
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *args], cwd=tmp_path, check=True)
    probe = subprocess.run(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
            "s.png",
        ],
        cwd=tmp_path,
        capture_output=True,
        text=True,
        check=True,
    )
    assert probe.stdout.strip() == f"{W},{H}"
