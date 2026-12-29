"""What the bridge (``shorts_bridge``) uses of the legacy pipeline: the full scene list, rebuilding
the brief, and putting a downloaded clip in its place. Preparing and assembling a video are replayed
step by step by the bridge."""

import json
import time
from pathlib import Path

from .brief import clip_name, write_brief
from .casting import casting_status
from .config import VEO_DIR, VEO_HANDS
from .console import info, ok, warn
from .ffmpeg_utils import dur, ffmpeg, scene_cuts
from .render import build_outro
from .script import load_scenario


def _full_scenes(data, topic):
    """Append the outro to the scenario's scenes and return the full list."""
    scenes = list(data["scenes"])
    scenes.append(build_outro(data, topic))
    return scenes


def brief(job):
    """Rebuild BRIEF.md from scenario.json WITHOUT re-recording the narration.
    Use after editing only veo_prompts / visual_bible or after updating the prompt rules
    (realism guards, clip header). Narration text changes need `prepare` instead."""
    job = Path(job)
    data = load_scenario(job)
    good, problems = casting_status(data, VEO_HANDS)
    if not good:
        for p in problems:
            warn("Casting: " + p)
        return None
    topic = data.get("topic") or data.get("title") or job.name
    scenes = _full_scenes(data, topic)
    zp = job / "timing.json"
    if not zp.exists():
        warn("No timing.json yet; run `shorts prepare` first.")
        return None
    durs = json.loads(zp.read_text(encoding="utf-8"))["scene_durations"]
    if len(durs) != len(scenes):
        warn("Scene count changed since the narration was recorded; run `shorts prepare`.")
        return None
    write_brief(job, data, scenes, durs)
    ok(f"Brief rebuilt: {job / 'BRIEF.md'}")
    return job


def add_clip(job, src, scene, segment=None):
    """Copy a downloaded Gemini/Flow clip into veo_clips/NN.mp4 for scene `scene`.
    Gemini EXTENDS the previous video when a new prompt is sent in the same chat (scene 2 came
    back as 20 s, scene 4 as 40 s = all earlier scenes + the new one). So the clip is split at
    its hard cuts and, by default, only the LAST segment (the newly generated scene) is kept;
    `segment` (1-based) picks another segment."""
    job, src = Path(job), Path(src).expanduser()
    if not src.exists():
        warn(f"File not found: {src}")
        return None
    total = dur(src)
    cuts = [c for c in scene_cuts(src) if 0.5 < c < total - 0.5]
    bounds = [0.0, *cuts, total]
    segs = list(zip(bounds[:-1], bounds[1:]))
    if len(segs) > 1:
        warn(
            f"{src.name} contains {len(segs)} scenes ({total:.1f} s): Gemini extended the previous "
            "video. Generate every scene in a NEW chat. Keeping only one segment."
        )
    k = (segment or len(segs)) - 1
    if not 0 <= k < len(segs):
        warn(f"Segment {segment} does not exist (1..{len(segs)}).")
        return None
    start, end = segs[k]
    out = job / VEO_DIR / clip_name(int(scene))
    out.parent.mkdir(exist_ok=True)
    if out.exists():
        old = job / "old_clips" / f"{out.stem}_{time.strftime('%Y%m%d-%H%M%S')}.mp4"
        old.parent.mkdir(exist_ok=True)
        out.rename(old)
        info(f"Previous {out.name} moved to {old}")
    ffmpeg(
        [
            "-ss",
            f"{start + 0.04:.3f}",
            "-i",
            str(src),
            "-t",
            f"{end - start - 0.08:.3f}",
            "-an",
            "-c:v",
            "libx264",
            "-crf",
            "16",
            "-preset",
            "veryfast",
            str(out),
        ]
    )
    ok(f"Scene {int(scene)} <- segment {k + 1}/{len(segs)} ({end - start:.1f} s): {out}")
    return out
