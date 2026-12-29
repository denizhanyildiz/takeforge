"""Carousel slides from a video's scenario (TF-00114).

**Owns:** turning ``scenario.json``'s title, verified steps and tip into 4:5 (1080x1350) image
slides for an Instagram or TikTok photo carousel, and the FFmpeg arguments that draw one.
**Never:** asks a model: the slides reuse the text the scenario already has, checked earlier.
**Invariants:** text reaches FFmpeg only through files, drawn literally (``expansion=none``, so
``%`` and ``\\`` stay as written; #141); long text gets a smaller size and long words are split so
it stays on the slide; a scenario without steps raises ``CarouselError`` with a plain sentence.
"""

from __future__ import annotations

from typing import Any

# (most characters, font size, characters per line): longer text, smaller type, so it fits.
SIZES = [(60, 76, 22), (160, 60, 28), (320, 48, 36), (10_000, 40, 44)]
MAX_TEXT = 600

W, H = 1080, 1350
BACKGROUND, ACCENT, INK, MUTED = "0x1F2421", "0xE5A93C", "0xFAFAFA", "0x9AA39D"
MAX_STEPS = 9


class CarouselError(ValueError):
    """The slides cannot be made; the message says why in plain words."""


def _wrap(text: str, width: int) -> str:
    lines: list[str] = []
    for word in text.split():
        if lines and len(lines[-1]) + 1 + len(word) <= width:
            lines[-1] += " " + word
        else:
            lines.append(word)
    return "\n".join(lines)


def slides(data: dict[str, Any], lang: dict[str, str]) -> list[dict[str, str]]:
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
            "foot": " · ".join(str(h) for h in hook if str(h).strip())
            or lang.get("swipe")
            or "Swipe for the steps",
        }
    ]
    step = lang.get("step") or "STEP {i} OF {n}"
    out += [
        {
            "kicker": step.replace("{i}", str(i)).replace("{n}", str(len(steps))),
            "text": s,
            "foot": "",
        }
        for i, s in enumerate(steps, 1)
    ]
    tip = (data.get("verified_steps") or {}).get("tip")
    if isinstance(tip, str) and tip.strip():
        out.append({"kicker": lang.get("tip") or "TIP", "text": tip.strip(), "foot": ""})
    return out


def _text(font: str, textfile: str, size: int, color: str, y: int) -> str:
    return (
        f"drawtext=expansion=none:fontfile='{font}':textfile='{textfile}':fontsize={size}:fontcolor={color}"
        f":x=(w-tw)/2:y={y}"
    )


def render_args(slide: dict[str, str], page: str, font: str, name: str) -> tuple[list[str], dict]:
    """FFmpeg arguments (run in the output folder, ``font`` named relatively) drawing ``slide``
    into ``name``, and the text files to write first (file name -> text)."""
    files: dict[str, str] = {}
    text = slide["text"]
    if len(text) > MAX_TEXT:
        text = text[: MAX_TEXT - 1].rstrip() + "…"
    _, size, width = next(t for t in SIZES if len(text) <= t[0])
    # A word longer than a line is split, so it cannot run off the side.
    words = [w[i : i + width] for w in text.split() for i in range(0, len(w), width)]
    lines = _wrap(" ".join(words), width).split("\n")
    step = int(size * 1.3)
    top = (H - step * len(lines)) // 2
    filters = [f"drawbox=x={(W - 120) // 2}:y={top - 150}:w=120:h=10:color={ACCENT}:t=fill"]
    if slide["kicker"]:
        files[f"{name}.k.txt"] = slide["kicker"]
        filters.append(
            f"drawtext=expansion=none:fontfile='{font}':textfile='{name}.k.txt':fontsize=40:fontcolor={ACCENT}"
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
        f"drawtext=expansion=none:fontfile='{font}':textfile='{name}.p.txt':fontsize=34:fontcolor={MUTED}"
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
