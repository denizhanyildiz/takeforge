"""FFmpeg / FFprobe wrappers and small helpers."""

import os
import re
import subprocess


def filter_path(p):
    """A file path as an FFmpeg filter value (unquoted). FFmpeg reads it twice, as an option and
    as part of the filter graph, so a Windows drive ("C:") or an apostrophe is escaped twice."""
    option = re.sub(r"([\\':])", r"\\\1", str(p).replace("\\", "/") if os.name == "nt" else str(p))
    return re.sub(r"([\\',;\[\]])", r"\\\1", option)


def ffmpeg(args, cwd=None):
    r = subprocess.run(
        ["ffmpeg", "-y", "-loglevel", "error", *args],
        cwd=cwd,
        capture_output=True,
        encoding="utf-8",
        errors="replace",
    )
    if r.returncode != 0:
        raise RuntimeError("FFmpeg error:\n" + r.stderr[-1500:])


def dur(p):
    """Media duration (s). 0.0 if it cannot be parsed."""
    r = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(p)],
        capture_output=True,
        text=True,
    )
    try:
        return float(r.stdout.strip())
    except ValueError:
        return 0.0


def has_sound(p):
    """Whether FFmpeg can decode sound from the file (a silent video renamed .mp3 has none)."""
    r = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", str(p), "-map", "0:a:0", "-t", "1", "-f", "null", "-"],
        capture_output=True,
    )
    return r.returncode == 0 and dur(p) > 0


def slugify(s):
    s = re.sub(r"[^a-zA-Z0-9]+", "-", s.lower()).strip("-")
    return s[:50] or "video"


def scene_cuts(p, threshold=0.08):
    """Times (s) of hard cuts inside a video (ffprobe scene-change detection)."""
    r = subprocess.run(
        [
            "ffprobe",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            f"movie={filter_path(p)},select=gt(scene\\,{threshold})",
            "-show_entries",
            "frame=pts_time",
            "-of",
            "csv=p=0",
        ],
        capture_output=True,
        text=True,
    )
    out = []
    for line in r.stdout.split():
        try:
            out.append(float(line.strip().strip(",")))
        except ValueError:
            pass
    return out
