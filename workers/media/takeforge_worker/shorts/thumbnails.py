"""Thumbnail generation. Hero frames are pulled from the Veo clips (picked by a
saturation/fullness score), with a Poppins Bold title/hook overlaid (two variants)."""

import numpy as np

from .config import CFG, FONTS, H, W
from .console import log
from .ffmpeg_utils import ffmpeg, filter_path
from .language import font_name, upper

TEXT_WIDTH = W - 120  # 60 px free on each side


def _width(font, text, size):
    from PIL import ImageFont

    return ImageFont.truetype(str(font), size).getlength(text)


def _fit(font, text, size, width=TEXT_WIDTH):
    """``size``, or the largest smaller one at which ``text`` fits ``width``."""
    return min(size, int(size * width / max(_width(font, text, size), 1)))


def _title_lines(font, words, size, width=TEXT_WIDTH):
    """The words on as many lines as they need at ``size``."""
    lines = []
    for word in words:
        if lines and _width(font, f"{lines[-1]} {word}", size) <= width:
            lines[-1] += f" {word}"
        else:
            lines.append(word)
    return lines


def _grab_still(clip, out):
    """Grab a single PNG frame from the middle of a clip (a hero candidate)."""
    from .ffmpeg_utils import dur

    t = max(0.0, dur(clip) * 0.5)
    ffmpeg(["-ss", f"{t:.2f}", "-i", str(clip), "-frames:v", "1", str(out)])
    return out


def _frame_score(png):
    # High saturation + central fullness = a striking hero.
    try:
        from PIL import Image

        a = np.asarray(Image.open(png).convert("RGB").resize((160, 284))).astype(np.float32) / 255.0
    except Exception:
        return 0.0
    mx, mn = a.max(2), a.min(2)
    sat = np.where(mx > 0, (mx - mn) / (mx + 1e-6), 0.0).mean()
    h, w, _ = a.shape
    c = a[int(h * 0.2) : int(h * 0.8), int(w * 0.2) : int(w * 0.8)]
    fullness = (np.linalg.norm(c - np.array([0.98, 0.96, 0.88]), axis=2) > 0.18).mean()
    return float(0.6 * sat + 0.4 * fullness)


def _pick_heroes(frames, n=2):
    scored = sorted(((_frame_score(p), i, p) for i, p in enumerate(frames)), key=lambda x: -x[0])
    picks = [p for _, _, p in scored[:n]]
    while len(picks) < n and frames:
        picks.append(frames[-1])
    return picks


def make_thumbnails(job, data, scene_clips):
    """scene_clips: list of scene clip paths (scenes/NN.mp4). Skip the outro clip as a hero
    candidate (it carries the CTA banner) -> drop the last clip."""
    log("Generating thumbnails...")
    t = CFG.get("thumbnail", {})
    lang = data.get("language") or {}
    font = FONTS / f"{font_name(lang, t.get('font', 'Poppins'))}-Bold.ttf"
    ff = filter_path(font)
    fill = "0x" + t.get("fill_color", "#FFF8F0").lstrip("#")
    accent = "0x" + t.get("highlight_color", "#E85D04").lstrip("#")
    oc = "0x" + t.get("outline_color", "#3E2723").lstrip("#")
    ob = t.get("outline", 11)

    candidates = scene_clips[:-1] if len(scene_clips) > 2 else scene_clips
    tmp = job / "_hero_tmp"
    tmp.mkdir(exist_ok=True)
    frames = [_grab_still(c, tmp / f"h{i:02d}.png") for i, c in enumerate(candidates)]
    heroes = _pick_heroes(frames, 2)

    def esc(s):
        return upper(s, lang).replace("\\", "").replace(":", r"\:").replace("'", "’")

    def dt(text, size, color, x, y, width=TEXT_WIDTH):
        size = _fit(font, upper(text, lang), size, width)
        letters = (
            f"drawtext=expansion=none:fontfile={ff}:text='{esc(text)}':fontsize={size}:"
            f"fontcolor={color}:x={x}:y={y}"
        )
        outline = f":borderw={ob}:bordercolor={oc}:shadowcolor={oc}@0.4:shadowx=3:shadowy=4"
        return letters + outline, letters

    def draw(rows):
        # Every outline first: a line's outline would cut the tails (Ş, Ç) of the line above.
        return ",".join([outlined for outlined, _ in rows] + [letters for _, letters in rows])

    # Variant 1 "Topic": the title on top + a huge object word
    words = (data.get("title") or "VIDEO").split()
    obj = words[-1] if words else "VIDEO"
    d, y = [], 135
    for line in _title_lines(font, [upper(w, lang) for w in words[:-1]], 64):
        d.append(dt(line, 64, fill, "(w-tw)/2", y))
        y += 75
    d.append(dt(obj, 104, accent, "(w-tw)/2", y if d else 150))
    vf1 = f"crop=648:1152:(in_w-648)/2:(in_h-1152)/2,scale={W}:{H}," + draw(d)
    ffmpeg(["-i", str(heroes[0]), "-vf", vf1, "-frames:v", "1", str(job / "thumbnail_1.png")])

    # Variant 2 "Method": small object on top + hook (<=3 words, middle one highlighted)
    hook = data.get("thumbnail_hook") or [obj]
    if isinstance(hook, str):
        hook = hook.split()
    hook = [w for w in hook if w][:3] or [obj]
    d2 = [dt(obj, 56, fill, "70", 80)]
    y = 150
    for i, w in enumerate(hook):
        d2.append(dt(w, 122, accent if (i == 1 and len(hook) > 1) else fill, "66", y, W - 126))
        y += 135
    vf2 = f"scale={W}:{H}," + draw(d2)
    ffmpeg(["-i", str(heroes[1]), "-vf", vf2, "-frames:v", "1", str(job / "thumbnail_2.png")])

    for p in frames:
        p.unlink(missing_ok=True)
    tmp.rmdir()
