"""Carousel slides from a video's scenario (TF-00114).

**Owns:** turning ``scenario.json``'s title, verified steps and tip into 4:5 (1080x1350) image
slides for an Instagram or TikTok photo carousel, and the FFmpeg arguments that draw one.
**Never:** asks a model: the slides reuse the text the scenario already has, checked earlier.
**Invariants:** text reaches FFmpeg only through files (like ``claude_scene``); a scenario
without steps raises ``CarouselError`` with a plain sentence.
"""

from __future__ import annotations

from typing import Any

from .claude_scene import _wrap

W, H = 1080, 1350
BACKGROUND, ACCENT, INK, MUTED = "0x1F2421", "0xE5A93C", "0xFAFAFA", "0x9AA39D"
MAX_STEPS = 9


class CarouselError(ValueError):
    """The slides cannot be made; the message says why in plain words."""


def slides(data: dict[str, Any]) -> list[dict[str, str]]:
    """The slides, in order: a cover (title and hook), one per verified step, the tip."""
    steps = (data.get("verified_steps") or {}).get("steps") or []
    steps = [s.strip() for s in steps if isinstance(s, str) and s.strip()][:MAX_STEPS]
    title = str(data.get("title") or data.get("topic") or "").strip()
    if not steps or not title:
        raise CarouselError("This video has no title or verified steps to put on slides.")
    hook = data.get("thumbnail_hook") or []
    out = [
        {
            "kicker": "",
            "text": title,
            "foot": " · ".join(str(h) for h in hook if str(h).strip()) or "Swipe for the steps",
        }
    ]
    out += [
        {"kicker": f"STEP {i} OF {len(steps)}", "text": s, "foot": ""}
        for i, s in enumerate(steps, 1)
    ]
    tip = (data.get("verified_steps") or {}).get("tip")
    if isinstance(tip, str) and tip.strip():
        out.append({"kicker": "TIP", "text": tip.strip(), "foot": ""})
    return out


def _text(font: str, textfile: str, size: int, color: str, y: int) -> str:
    return (
        f"drawtext=fontfile='{font}':textfile='{textfile}':fontsize={size}:fontcolor={color}"
        f":x=(w-tw)/2:y={y}"
    )


def render_args(slide: dict[str, str], page: str, font: str, name: str) -> tuple[list[str], dict]:
    """FFmpeg arguments (run in the output folder, ``font`` named relatively) drawing ``slide``
    into ``name``, and the text files to write first (file name -> text)."""
    files: dict[str, str] = {}
    size = 76 if len(slide["text"]) <= 60 else 60
    lines = _wrap(slide["text"], 22 if size == 76 else 28).split("\n")
    step = int(size * 1.3)
    top = (H - step * len(lines)) // 2
    filters = [f"drawbox=x={(W - 120) // 2}:y={top - 150}:w=120:h=10:color={ACCENT}:t=fill"]
    if slide["kicker"]:
        files[f"{name}.k.txt"] = slide["kicker"]
        filters.append(
            f"drawtext=fontfile='{font}':textfile='{name}.k.txt':fontsize=40:fontcolor={ACCENT}"
            f":x=(w-tw)/2:y={top - 110}"
        )
    for k, line in enumerate(lines):
        files[f"{name}.l{k}.txt"] = line
        filters.append(_text(font, f"{name}.l{k}.txt", size, INK, top + k * step))
    if slide["foot"]:
        files[f"{name}.f.txt"] = slide["foot"]
        filters.append(_text(font, f"{name}.f.txt", 44, ACCENT, top + step * len(lines) + 90))
    files[f"{name}.p.txt"] = page
    filters.append(
        f"drawtext=fontfile='{font}':textfile='{name}.p.txt':fontsize=34:fontcolor={MUTED}"
        f":x=w-tw-70:y=h-100"
    )
    args = [
        "-f",
        "lavfi",
        "-i",
        f"color=c={BACKGROUND}:s={W}x{H}:d=1",
        "-vf",
        ",".join(filters),
        "-frames:v",
        "1",
        name,
    ]
    return args, files
