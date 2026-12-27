"""Preparing Veo clips for assembly: fit to 1080x1920 + trim/extend to the narration length,
building the outro section and the "LIKE & SUBSCRIBE" banner. (Ken Burns was dropped — the
clips now arrive as real motion from Veo; the local side only scales and brands.)"""

import re

from .config import CFG, ENC, FONTS, FPS, VEO_LENGTHS, H, W
from .ffmpeg_utils import dur, ffmpeg, filter_path
from .language import font_name


def suggested_veo_length(narration_dur):
    """The clip length to request from Veo for a given narration duration (nearest supported
    value at or above it). Asking for a slightly longer clip and trimming beats coming up short."""
    for length in sorted(VEO_LENGTHS):
        if length >= narration_dur:
            return length
    return max(VEO_LENGTHS)


def fit_clip(src, dur_s, out, start=0.0, speed=1.0):
    """Scale/crop a Veo clip to 9:16 1080x1920 and fit it to the narration length (dur_s).
    If the clip is longer it is trimmed; if shorter the last frame is held.
    `start` (s) skips the clip's set-up so the key action lands inside the narration window
    (Gemini clips are 10 s and the action often happens mid-clip); `speed` (1.0-1.5) gently
    speeds the clip up to fit more of the action. Both come from the scene's optional
    `clip_start` / `clip_speed` in scenario.json."""
    source = dur(src)
    speed = min(max(float(speed or 1.0), 1.0), 1.5)
    start = max(0.0, min(float(start or 0.0), max(0.0, source - 0.5)))
    # Fill 1080x1920 (keep aspect, crop overflow), drop the audio (narration comes from Kokoro).
    vf = f"scale={W}:{H}:force_original_aspect_ratio=increase,crop={W}:{H},setsar=1"
    if speed != 1.0:
        vf += f",setpts=PTS/{speed:.3f}"
    vf += f",fps={FPS}"
    source = (source - start) / speed  # usable output length after skip + speed-up
    pre = ["-ss", f"{start:.3f}"] if start > 0 else []
    if source >= dur_s - 0.05:
        # Long enough: take dur_s seconds from the chosen start.
        ffmpeg([*pre, "-i", str(src), "-t", f"{dur_s:.3f}", "-vf", vf, "-an", *ENC, str(out)])
    else:
        # Short: play it, then hold the last frame to fill up to dur_s (tpad).
        vf2 = vf + f",tpad=stop_mode=clone:stop_duration={max(0.0, dur_s - source):.3f}"
        ffmpeg([*pre, "-i", str(src), "-vf", vf2, "-t", f"{dur_s:.3f}", "-an", *ENC, str(out)])


def build_outro(data, topic):
    """The "like & subscribe" section at the end of every video (themed to the topic).
    Use the scenario's 'outro'; fall back to a safe default if missing/incomplete."""
    o = data.get("outro") or {}
    narr = (o.get("narration") or "").strip()
    veo = (o.get("veo_prompt") or o.get("image_prompt") or "").strip()
    lang = data.get("language") or {}
    if not narr or not re.search(lang.get("subscribe") or r"subscrib", narr, re.I):
        narr = (
            lang.get("outro")
            or f"Hope that helps with {topic.lower().removeprefix('how to ')}. Like and subscribe for more kitchen basics."
        )
    if not veo:
        last = (data.get("scenes") or [{}])[-1]
        veo = (
            last.get("veo_prompt")
            or last.get("image_prompt")
            or f"the finished result of {topic}, presented neatly on a table, slow gentle push-in"
        )
    res = {"narration": narr, "veo_prompt": veo, "_outro": True}
    for k in ("clip_start", "clip_speed"):
        if o.get(k) is not None:
            res[k] = o[k]
    return res


def cta_banner(clip, lang):
    # Overlay a plain, single-line branded "LIKE & SUBSCRIBE" on the outro clip
    # (we ask Veo not to write text; we burn the brand line in with FFmpeg drawtext).
    a = CFG.get("subtitles", {})
    ff = filter_path(FONTS / f"{font_name(lang, a.get('font', 'Poppins'))}-Bold.ttf")
    accent = "0x" + a.get("highlight_color", "#FFC300").lstrip("#")
    oc = "0x" + a.get("outline_color", "#3E2723").lstrip("#")

    vf = (
        f"drawtext=fontfile={ff}:text='{lang.get('banner') or 'LIKE & SUBSCRIBE'}':fontsize=58:fontcolor={accent}:"
        f"borderw=4:bordercolor={oc}:shadowcolor={oc}@0.35:shadowx=2:shadowy=2:"
        f"x=(w-tw)/2:y=200"
    )
    tmp = clip.parent / (clip.stem + "_cta.mp4")
    ffmpeg(["-i", clip.name, "-vf", vf, *ENC, "-an", tmp.name], cwd=clip.parent)
    tmp.replace(clip)
