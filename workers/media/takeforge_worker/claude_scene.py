"""A scene drawn from Claude's animation recipe (TF-00094).

**Owns:** checking the recipe the user's Claude wrote (JSON, see the pack's
``claude_scene.schema.json``) and turning it into FFmpeg arguments that draw a 1080x1920 clip.
**Never:** runs anything the model wrote: the recipe is data, every value is checked and bounded
here, and text reaches FFmpeg only through files, never inside the filter string.
**Invariants:** the clip has no sound and lasts ``seconds``; a bad recipe raises
``SceneError`` with a plain sentence and writes nothing.
"""

from __future__ import annotations

import re
import shutil
from pathlib import Path
from typing import Any

W, H, FPS = 1080, 1920, 30
SIZES = {"s": 52, "m": 68, "l": 92, "xl": 124}
# Characters per line at each size, so text wraps inside the 9:16 frame.
LINE = {"s": 34, "m": 26, "l": 19, "xl": 14}
MAX_ITEMS = 8
MAX_TEXT = 60
_HEX = re.compile(r"#[0-9a-fA-F]{6}")
_ENC = ["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p"]


class SceneError(ValueError):
    """The recipe cannot be drawn; the message says why in plain words."""


def _num(v: Any, lo: float, hi: float, what: str) -> float:
    if isinstance(v, bool) or not isinstance(v, int | float) or not lo <= v <= hi:
        raise SceneError(f"The animation's {what} must be a number from {lo:g} to {hi:g}.")
    return float(v)


def _color(v: Any, what: str) -> str:
    if not isinstance(v, str) or not _HEX.fullmatch(v):
        raise SceneError(f"The animation's {what} must be a colour like #1A2B3C.")
    return "0x" + v[1:].upper()


def _ink(background: str) -> str:
    """Black or white, whichever reads better on ``background`` (0xRRGGBB)."""
    r, g, b = (int(background[i : i + 2], 16) / 255 for i in (2, 4, 6))
    return "0x141414" if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.5 else "0xFAFAFA"


def _wrap(text: str, width: int) -> str:
    lines: list[str] = []
    for word in text.split():
        if lines and len(lines[-1]) + 1 + len(word) <= width:
            lines[-1] += " " + word
        else:
            lines.append(word)
    return "\n".join(lines)


def _text(v: Any, what: str) -> str:
    if not isinstance(v, str) or not v.strip() or len(v) > MAX_TEXT:
        raise SceneError(f"The animation's {what} must be 1 to {MAX_TEXT} characters.")
    return " ".join(v.split())


def check(spec: Any) -> dict[str, Any]:
    """The recipe with every value checked and bounded."""
    if not isinstance(spec, dict):
        raise SceneError("The animation recipe is not an object.")
    seconds = _num(spec.get("seconds"), 2, 10, "length")
    bg = _color(spec.get("background"), "background")
    accent = _color(spec.get("accent"), "accent colour")
    items = spec.get("items")
    if not isinstance(items, list) or not 1 <= len(items) <= MAX_ITEMS:
        raise SceneError(f"The animation needs 1 to {MAX_ITEMS} items.")
    out = []
    for n, item in enumerate(items, 1):
        if not isinstance(item, dict):
            raise SceneError(f"Item {n} of the animation is not an object.")
        kind = item.get("kind")
        common = {
            "kind": kind,
            "y": _num(item.get("y"), 0.03, 0.95, f"item {n} height"),
            "start": _num(item.get("start"), 0, seconds, f"item {n} start"),
            "color": accent if item.get("accent") is True else _ink(bg),
        }
        if kind == "text":
            size = item.get("size")
            if size not in SIZES:
                raise SceneError(f"Item {n}: size must be s, m, l or xl.")
            out.append({**common, "size": size, "text": _text(item.get("text"), f"item {n} text")})
        elif kind == "bar":
            out.append({**common, "fill": _num(item.get("fill"), 0.05, 1, f"item {n} fill")})
        elif kind == "box":
            box = {
                **common,
                "x": _num(item.get("x"), 0, 0.95, f"item {n} left edge"),
                "w": _num(item.get("w"), 0.05, 1, f"item {n} width"),
                "h": _num(item.get("h"), 0.03, 0.6, f"item {n} box height"),
                "text": _text(item["text"], f"item {n} label") if item.get("text") else None,
            }
            if box["x"] + box["w"] > 1 or box["y"] + box["h"] > 1:
                raise SceneError(f"Item {n}: the box goes past the edge of the frame.")
            out.append(box)
        else:
            raise SceneError(f"Item {n}: kind must be text, bar or box.")
    return {"seconds": seconds, "background": bg, "items": out}


def _drawtext(font: str, textfile: str, size: int, color: str, x: str, y: str, start: float) -> str:
    # Fades in and rises 60 px over half a second from `start`.
    rise = f"{y}+60*max(0,1-(t-{start:g})/0.5)"
    return (
        f"drawtext=expansion=none:fontfile='{font}':textfile='{textfile}':fontsize={size}:fontcolor={color}"
        f":line_spacing=12:x='{x}':y='{rise}'"
        f":alpha='min(1,max(0,(t-{start:g})/0.5))':enable='gte(t,{start:g})'"
    )


def render_args(spec: dict[str, Any], font: Path, out_dir: Path, name: str) -> list[str]:
    """Write the text files under ``out_dir`` and return the FFmpeg arguments (run in
    ``out_dir``) that draw the checked ``spec`` into ``name``."""
    # The font is copied next to the clip and named relatively, like the text files, so a folder
    # path with ' or : never reaches the filter string.
    font_s = f"{name}.font.ttf"
    shutil.copyfile(font, out_dir / font_s)
    filters = []
    for n, it in enumerate(spec["items"]):
        y = int(it["y"] * H)
        if it["kind"] == "text":
            # One drawtext per line, so every line is centred on its own.
            size = SIZES[it["size"]]
            for k, line in enumerate(_wrap(it["text"], LINE[it["size"]]).split("\n")):
                tf = f"{name}.t{n}-{k}.txt"
                (out_dir / tf).write_text(line, encoding="utf-8")
                line_y = str(y + k * int(size * 1.25))
                filters.append(
                    _drawtext(font_s, tf, size, it["color"], "(w-tw)/2", line_y, it["start"])
                )
        elif it["kind"] == "bar":
            x0, bw, bh = 120, W - 240, 36
            on = f"enable='gte(t,{it['start']:g})'"
            filters.append(
                f"drawbox=x={x0}:y={y}:w={bw}:h={bh}:color={it['color']}@0.25:t=fill:{on}"
            )
            # The fill grows in 12 steps over one second.
            for k in range(1, 13):
                w = max(1, int(bw * it["fill"] * k / 12))
                t0, t1 = it["start"] + (k - 1) / 12, it["start"] + k / 12
                when = f"gte(t,{t0:.3f})" if k == 12 else f"between(t,{t0:.3f},{t1:.3f})"
                filters.append(
                    f"drawbox=x={x0}:y={y}:w={w}:h={bh}:color={it['color']}:t=fill:enable='{when}'"
                )
        else:
            bx, by = int(it["x"] * W), y
            bw, bh = int(it["w"] * W), int(it["h"] * H)
            on = f"enable='gte(t,{it['start']:g})'"
            filters.append(f"drawbox=x={bx}:y={by}:w={bw}:h={bh}:color={it['color']}:t=8:{on}")
            if it["text"]:
                # One drawtext per line, each centred in the box, the block centred vertically.
                lines = _wrap(it["text"], max(6, bw // 40)).split("\n")
                step = 60
                top = by + (bh - step * len(lines)) // 2 + 6
                for k, line in enumerate(lines):
                    tf = f"{name}.t{n}-{k}.txt"
                    (out_dir / tf).write_text(line, encoding="utf-8")
                    filters.append(
                        _drawtext(
                            font_s,
                            tf,
                            48,
                            it["color"],
                            f"{bx}+({bw}-tw)/2",
                            str(top + k * step),
                            it["start"],
                        )
                    )
    color = f"color=c={spec['background']}:s={W}x{H}:r={FPS}:d={spec['seconds']:g}"
    return ["-f", "lavfi", "-i", color, "-vf", ",".join(filters) or "null", *_ENC, "-an", name]
