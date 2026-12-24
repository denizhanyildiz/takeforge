"""Claude's animation recipe: checking and the FFmpeg arguments (TF-00094)."""

import shutil
import sys
import subprocess
from pathlib import Path

import pytest

from takeforge_worker.claude_scene import SceneError, check, render_args

GOOD = {
    "seconds": 5,
    "background": "#F4EAD8",
    "accent": "#B8860B",
    "items": [
        {"kind": "text", "text": "Thin layer, edge to edge", "size": "xl", "y": 0.3, "start": 0},
        {"kind": "bar", "y": 0.55, "start": 1.2, "fill": 0.72, "accent": True},
        {
            "kind": "box",
            "x": 0.15,
            "y": 0.65,
            "w": 0.7,
            "h": 0.1,
            "start": 2,
            "text": "No soggy bread",
        },
    ],
}


def test_a_good_recipe_is_kept_and_text_gets_ink_that_reads():
    spec = check(GOOD)
    assert spec["seconds"] == 5 and len(spec["items"]) == 3
    assert spec["items"][0]["color"] == "0x141414"  # dark ink on a light background
    assert spec["items"][1]["color"] == "0xB8860B"


@pytest.mark.parametrize(
    "change",
    [
        {"seconds": 30},
        {"background": "red"},
        {"items": []},
        {"items": [{"kind": "script", "y": 0.5, "start": 0}]},
        {"items": [{"kind": "text", "text": "x" * 61, "size": "m", "y": 0.5, "start": 0}]},
        {"items": [{"kind": "box", "x": 0.9, "y": 0.5, "w": 0.5, "h": 0.1, "start": 0}]},
    ],
)
def test_a_bad_recipe_is_refused_in_plain_words(change):
    with pytest.raises(SceneError):
        check({**GOOD, **change})


def test_text_reaches_ffmpeg_only_through_files(tmp_path: Path):
    spec = check(
        {
            **GOOD,
            "items": [{"kind": "text", "text": "a':b,c;d[e]", "size": "m", "y": 0.5, "start": 0}],
        }
    )
    # ' in the folder name (":" too off Windows, where folder names cannot hold it).
    odd = tmp_path / ("it's fonts" if sys.platform == "win32" else "it's: fonts")
    odd.mkdir()
    (odd / "Poppins-Bold.ttf").write_bytes(b"font")
    args = render_args(spec, odd / "Poppins-Bold.ttf", tmp_path, "s.mp4")
    graph = args[args.index("-vf") + 1]
    assert "a':b" not in graph and "textfile='s.mp4.t0-0.txt'" in graph
    assert "it's" not in graph and "fontfile='s.mp4.font.ttf'" in graph
    assert (tmp_path / "s.mp4.t0-0.txt").read_text() == "a':b,c;d[e]"
    assert args[-1] == "s.mp4" and "-an" in args


FONT = Path("/Library/Fonts/Arial Unicode.ttf")


@pytest.mark.skipif(
    shutil.which("ffmpeg") is None or not FONT.exists(), reason="needs FFmpeg and a font"
)
def test_real_ffmpeg_draws_a_vertical_clip(tmp_path: Path):
    args = render_args(check(GOOD), FONT, tmp_path, "s.mp4")
    subprocess.run(["ffmpeg", "-y", "-loglevel", "error", *args], cwd=tmp_path, check=True)
    probe = subprocess.run(
        [
            "ffprobe",
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
            "s.mp4",
        ],
        cwd=tmp_path,
        capture_output=True,
        text=True,
        check=True,
    )
    assert probe.stdout.strip() == "1080,1920"
