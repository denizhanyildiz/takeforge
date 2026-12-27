"""Orchestration — two phases (manager/producer split):

  prepare(job):   scenario.json -> Kokoro narration + durations -> BRIEF.md + veo_clips/ folder
                  (the user runs this brief in Flow with Gemini/Veo and drops the clips)
  assemble(job): Veo clips + narration -> fit -> subtitles -> music -> CTA -> thumbnails -> video.mp4

The MANAGER (Claude) writes the scenario and places it in the job folder; the imagery/motion is
produced by Veo; this module only runs the local preparation and assembly."""

import json
import subprocess
import time

from rich.progress import BarColumn, Progress, SpinnerColumn, TextColumn

from .brief import clip_name, write_brief
from .casting import casting_status, questions_markdown
from .config import OUTPUT_DIR, VEO_DIR, VEO_HANDS
from .console import console, info, ok, warn
from .ffmpeg_utils import dur, ffmpeg, scene_cuts, slugify
from .mux import mux
from .prompts import SCENARIO_GUIDE
from .render import build_outro, cta_banner, fit_clip
from .script import load_scenario
from .slop import slop_findings
from .subtitles import make_subs
from .thumbnails import make_thumbnails
from .topics import append_topic, load_topics, topics_summary
from .tts import make_voice
from .youtube import write_youtube


def _full_scenes(data, topic):
    """Append the outro to the scenario's scenes and return the full list."""
    scenes = list(data["scenes"])
    scenes.append(build_outro(data, topic))
    return scenes


def _print_scenario(data):
    steps = data.get("verified_steps", {})
    if steps:
        info(f"[bold]Method:[/] {steps.get('method', '')}")
        for st in steps.get("steps", []):
            info(f"  - {st}")
        if steps.get("tip"):
            info(f"  tip: {steps['tip']}")
    console.print(f"\n  [bold]{data.get('title', '')}[/]")
    for i, s in enumerate(data["scenes"], 1):
        info(f"{i}. {s['narration']}   [dim][veo: {(s.get('veo_prompt') or '')[:56]}][/]")
    console.print()


# ---- Phase 0: scaffold (optional) -----------------------------------------
def new_job(topic):
    """Create a new job folder + a scenario.json TEMPLATE (the manager fills it in).
    Warns if a similar topic was made before."""
    topics = load_topics()
    if topics:
        info("Topics already made (do not repeat):")
        console.print(topics_summary(topics))
        console.print()
    job = OUTPUT_DIR / f"{time.strftime('%Y%m%d-%H%M')}_{slugify(topic)}"
    job.mkdir(parents=True, exist_ok=True)
    if not (job / "scenario.json").exists():
        template = {
            "topic": topic,
            "title": "How to ...",
            "title_hashtags": ["#shorts", "#howto"],
            "description": "",
            "hashtags": ["#shorts", "#howto"],
            "thumbnail_hook": ["", "", ""],
            "verified_steps": {"method": "", "steps": [], "tip": ""},
            "review_changes": [],
            "scenes": [{"narration": "", "veo_prompt": ""}],
            "outro": {"narration": "", "veo_prompt": ""},
        }
        (job / "scenario.json").write_text(
            json.dumps(template, indent=2, ensure_ascii=False), encoding="utf-8"
        )
    info("Scenario writing rules (for the manager):")
    console.print(SCENARIO_GUIDE)
    ok(f"Job folder ready: {job}")
    info("Fill in scenario.json, then run: shorts prepare " + str(job))
    return job


# ---- Casting gate -----------------------------------------------------------
def cast_questions(job):
    """Write cast_questions.md (cast questions for the user) and print the casting status."""
    from pathlib import Path

    job = Path(job)
    data = load_scenario(job)
    (job / "cast_questions.md").write_text(questions_markdown(data, VEO_HANDS), encoding="utf-8")
    good, problems = casting_status(data, VEO_HANDS)
    for p in problems:
        warn("Casting: " + p)
    if good:
        ok("Cast approved; prompts can be produced.")
    info(f"Cast question sheet: {job / 'cast_questions.md'}")
    return good


def _casting_gate(job, data, skip_cast):
    """Stop before producing prompts if any visible entity is undescribed or the user has
    not approved the cast. `skip_cast=True` (--skip-cast-check) skips the gate, for tests only."""
    good, problems = casting_status(data, VEO_HANDS)
    if good:
        return True
    (job / "cast_questions.md").write_text(questions_markdown(data, VEO_HANDS), encoding="utf-8")
    for p in problems:
        warn("Casting: " + p)
    if skip_cast:
        warn("--skip-cast-check: continuing WITHOUT an approved cast (test only).")
        return True
    warn(
        f"Stopped. Answer the cast questions in {job / 'cast_questions.md'}, update visual_bible, "
        "set casting_confirmed: true, then rerun."
    )
    return False


def _slop_gate(data, skip_slop):
    """Stop before recording the narration if the scenario has blocking AI-slop findings
    (shorts/slop.py). `skip_slop=True` (--skip-slop-check) continues anyway, for tests only."""
    blocks = [f for f in slop_findings(data) if f[0] == "block"]
    if not blocks:
        return True
    if skip_slop:
        warn("--skip-slop-check: continuing WITH AI-slop findings (test only).")
        return True
    warn("Stopped: rewrite the lines flagged 'AI slop BLOCK' above in scenario.json, then rerun.")
    return False


def check(job):
    """One quality report before anything is produced: cast, AI slop, Veo realism."""
    from pathlib import Path

    job = Path(job)
    data = load_scenario(job)  # prints realism + slop findings
    good, problems = casting_status(data, VEO_HANDS)
    for p in problems:
        warn("Casting: " + p)
    blocks = [f for f in slop_findings(data) if f[0] == "block"]
    if good and not blocks:
        ok("Ready: cast approved and no blocking AI-slop findings.")
    return good and not blocks


# ---- Phase 1: prepare (narration + brief) ---------------------------------
def prepare(job, skip_cast=False, skip_slop=False):
    """scenario.json -> Kokoro narration + durations -> BRIEF.md + veo_clips/ folder."""
    from pathlib import Path

    job = Path(job)
    data = load_scenario(job)
    if not _casting_gate(job, data, skip_cast) or not _slop_gate(data, skip_slop):
        return None
    topic = data.get("topic") or data.get("title") or job.name
    _print_scenario(data)

    scenes = _full_scenes(data, topic)
    durs = make_voice(scenes, job)  # narration.wav + per-scene durations
    (job / "timing.json").write_text(
        json.dumps({"scene_durations": durs}, indent=2, ensure_ascii=False), encoding="utf-8"
    )

    clips = write_brief(job, data, scenes, durs)
    (job / VEO_DIR).mkdir(exist_ok=True)

    ok("Brief ready.")
    info(f"1) Generate the clips in Gemini (Create video, 9:16) or Flow: {job / 'BRIEF.md'}")
    info(
        f"2) Drop the clips here: {job / VEO_DIR}/  (filenames: "
        + ", ".join(k["file"] for k in clips)
        + ")"
    )
    info(f"3) Then run: shorts assemble {job}")
    try:
        subprocess.run(["open", str(job)])
    except Exception:
        pass
    return job


def brief(job, skip_cast=False):
    """Rebuild BRIEF.md from scenario.json WITHOUT re-recording the narration.
    Use after editing only veo_prompts / visual_bible or after updating the prompt rules
    (realism guards, clip header). Narration text changes need `prepare` instead."""
    from pathlib import Path

    job = Path(job)
    data = load_scenario(job)
    if not _casting_gate(job, data, skip_cast):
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


# ---- Importing downloaded clips ---------------------------------------------
def add_clip(job, src, scene, segment=None):
    """Copy a downloaded Gemini/Flow clip into veo_clips/NN.mp4 for scene `scene`.
    Gemini EXTENDS the previous video when a new prompt is sent in the same chat (scene 2 came
    back as 20 s, scene 4 as 40 s = all earlier scenes + the new one). So the clip is split at
    its hard cuts and, by default, only the LAST segment (the newly generated scene) is kept;
    `segment` (1-based) picks another segment."""
    from pathlib import Path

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


# ---- Phase 2: assemble ----------------------------------------------------
def assemble(job, allow_missing=False):
    """Veo clips + narration -> fit -> subtitles -> music -> CTA -> thumbnails -> video.mp4."""
    from pathlib import Path

    job = Path(job)
    t0 = time.time()
    data = load_scenario(job)
    topic = data.get("topic") or data.get("title") or job.name
    scenes = _full_scenes(data, topic)
    outro_index = len(scenes) - 1

    # Durations: the timing saved by prepare; otherwise regenerate the narration.
    zt = job / "timing.json"
    if zt.exists() and (job / "narration.wav").exists():
        durs = json.loads(zt.read_text(encoding="utf-8"))["scene_durations"]
    else:
        warn("No timing.json/narration.wav; regenerating the narration.")
        durs = make_voice(scenes, job)

    veo_dir = job / VEO_DIR
    missing = [
        clip_name(i) for i in range(1, len(scenes) + 1) if not (veo_dir / clip_name(i)).exists()
    ]
    if missing and not allow_missing:
        warn(f"Missing Veo clips ({veo_dir}): " + ", ".join(missing))
        info(
            "Generate them in Flow and drop them in, then run again (or use --allow-missing to hold the last frame)."
        )
        return None

    (job / "scenes").mkdir(exist_ok=True)
    parts = []
    with Progress(
        SpinnerColumn(),
        TextColumn("[progress.description]{task.description}"),
        BarColumn(),
        TextColumn("{task.completed}/{task.total}"),
        console=console,
    ) as prog:
        task = prog.add_task("clips", total=len(scenes))
        for i, d in enumerate(durs, 1):
            src = veo_dir / clip_name(i)
            out = job / "scenes" / clip_name(i)
            prog.update(task, description=f"scene {i}")
            if src.exists():
                sc = scenes[i - 1] if i - 1 < len(scenes) else {}
                fit_clip(
                    src,
                    d,
                    out,
                    start=sc.get("clip_start") or 0.0,
                    speed=sc.get("clip_speed") or 1.0,
                )
            else:
                warn(f"  {src.name} missing, skipped.")
                prog.advance(task)
                continue
            if (i - 1) == outro_index:
                cta_banner(out, data["language"])  # "LIKE & SUBSCRIBE" on the outro clip
            parts.append(out)
            prog.advance(task)

    if not parts:
        warn("No clips could be assembled.")
        return None

    (job / "concat_list.txt").write_text("".join(f"file 'scenes/{p.name}'\n" for p in parts))
    ffmpeg(
        ["-f", "concat", "-safe", "0", "-i", "concat_list.txt", "-c", "copy", "video_raw.mp4"],
        cwd=job,
    )

    make_subs(job, [s["narration"] for s in scenes], durs)
    mux(job)
    make_thumbnails(job, data, parts)
    write_youtube(job, data)

    try:
        append_topic(topic, data.get("title"))
        info("Topic appended to the log (produced_topics.json).")
    except Exception as e:
        warn(f"Could not append topic to the log: {e}")

    ok(f"Done! {time.time() - t0:.0f} s")
    info(str(job / "video.mp4"))
    try:
        subprocess.run(["open", str(job)])
    except Exception:
        pass
    return job
