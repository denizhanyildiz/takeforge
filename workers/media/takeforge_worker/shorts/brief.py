"""Production brief: scenario.json -> BRIEF.md (scene-by-scene prompts for Flow/Veo).

The manager (Claude) writes the scenario; this module lists, for each scene, the full prompt
handed to Veo (visual/motion + brand style + 9:16 + duration + the 'no text, no speech' rule)
and the exact filename to save it under. The user runs this brief in Flow with Gemini/Veo,
drops the resulting clips as `veo_clips/NN.mp4`, then `shorts assemble` assembles them."""

import json
import re

from .config import (
    VEO_ASPECT,
    VEO_CAMERA,
    VEO_DIR,
    VEO_FRAMING,
    VEO_HANDS,
    VEO_PHYSICS,
    VEO_SET,
    VEO_STYLE,
)
from .realism import scene_guards
from .render import suggested_veo_length


def clip_header(seconds=None, index=None, total=None):
    """Opening line of every prompt: ONE standalone clip of a stated length.
    Gemini merged two pasted scenes into one 20 s video (2026-12-11), so every prompt says
    explicitly that it is a single separate clip, how long it is, and that it has no cuts."""
    which = f"scene {index} of {total}" if index and total else "one scene"
    length = f"exactly {int(seconds)} seconds long" if seconds else "short"
    return (
        f"Generate ONE separate standalone video clip for {which} only: a single "
        f"continuous shot, {length}, no cuts, no transitions, no other scenes."
    )


_HAS_HANDS = re.compile(r"\b(hand|hands|fingers?|fingertips?|thumbs?|palms?)\b", re.I)
_NO_HANDS = re.compile(r"\bno hands\b", re.I)


def hands_line(prompt, hands=None):
    """Fixed presenter-hands description for scenes that show hands (else empty)."""
    p = prompt or ""
    if not _HAS_HANDS.search(p) or _NO_HANDS.search(p):
        return ""
    desc = (hands or VEO_HANDS or "").strip().rstrip(".")
    return f" The hands are {desc}; exactly these same hands in every scene." if desc else ""


_CAMERA_WORDS = re.compile(
    r"\b(close-?up|medium shot|wide shot|overhead|top-down|bird'?s-eye|eye-level|"
    r"counter height|\d+[- ]degrees?|low angle|high angle|macro)\b",
    re.I,
)


def cast_line(prompt, bible=None):
    """Fixed look of every visual_bible entity that this scene mentions (casting.py), so the
    writer can say just "the tomato" and the model still gets the approved description."""
    p = prompt or ""
    low = p.lower()
    items = []
    for key, desc in (bible or {}).items():
        if key.lower() in ("setting", "hands") or not isinstance(desc, str):
            continue
        if not re.search(rf"\b{re.escape(key)}(?:e?s)?\b", p, re.I):
            continue
        d = desc.strip().rstrip(".")
        core = re.sub(r"^(a|an|the)\s+", "", d, flags=re.I).lower()
        if core in low:
            continue  # already spelled out in the prompt
        items.append(f"the {key} is {d}")
    return (" Exact look: " + "; ".join(items) + "; identical in every scene.") if items else ""


def setting_line(setting=None):
    """Fixed location/light for every scene of a video (visual_bible.setting or channel set)."""
    s = (setting or VEO_SET or "").strip().rstrip(".")
    return f" Setting: {s}; the same place and light in every scene." if s else ""


def camera_line(prompt):
    """Default camera spec when the scene prompt does not name shot size/angle itself."""
    if _CAMERA_WORDS.search(prompt or "") or not VEO_CAMERA:
        return ""
    return f" Camera: {VEO_CAMERA.strip().rstrip('.')}."


def job_look(job):
    """The style sentence picked for this video (look.json, written by the app); "" = the
    channel's own style, also when the file is damaged."""
    try:
        look = json.loads((job / "look.json").read_text(encoding="utf-8"))["look"]
    except (OSError, ValueError, KeyError, TypeError):
        return ""
    return look.strip().rstrip(".") if isinstance(look, str) else ""


def veo_full_prompt(
    veo_prompt,
    seconds=None,
    index=None,
    total=None,
    hands=None,
    setting=None,
    bible=None,
    look="",
):
    """The full text handed to Veo, following prompts.SHOT_SPEC: clip header (length,
    standalone) + scene prompt (objects, start, action, end) + presenter hands + setting +
    camera + framing + risk guards (realism.py) + style + physics + no speech/text.
    `hands` / `setting` = the scenario's visual_bible overrides. `look` = the video's own style
    (job_look): it opens the prompt, where video models weigh it most, instead of VEO_STYLE."""
    base = (veo_prompt or "").strip().rstrip(".")
    guards = "".join(f" {g}." for g in scene_guards(base))
    opening = (
        f" Visual style of the whole clip: {look}; the same style in every scene." if look else ""
    )
    style = "" if look else f"{VEO_STYLE}. "
    return (
        f"{clip_header(seconds, index, total)}{opening} {base}.{cast_line(base, bible)}"
        f"{hands_line(base, hands)}"
        f"{setting_line(setting)}{camera_line(base)} {VEO_FRAMING}.{guards} "
        f"{style}{VEO_PHYSICS}. "
        f"No spoken words, no on-screen text or letters, ambient/natural sound only, "
        f"vertical {VEO_ASPECT}."
    )


def clip_name(i):
    """Expected clip filename for scene i (1-based)."""
    return f"{i:02d}.mp4"


def write_brief(job, data, scenes, durations):
    """scenes = all scenes including the outro; durations = narration length (s) per scene.
    Writes BRIEF.md and returns info about the expected clips."""
    title = (data.get("title") or "").strip()
    steps = data.get("verified_steps") or {}
    lines = []
    lines.append(f"# Production brief — {title or job.name}")
    lines.append("")
    lines.append(
        "Run this brief in **Gemini** (gemini.google.com → Create video, Portrait 9:16) or"
    )
    lines.append("**Google Flow** with Veo. For each scene, generate")
    lines.append(
        "a **9:16 vertical** clip using the prompt below, request the stated duration, and"
    )
    lines.append(
        f"save the resulting video into the `{VEO_DIR}/` folder under **exactly that filename**."
    )
    lines.append("")
    lines.append(
        "> Rules: the clip must have **no speech and no on-screen text** (the narration is"
    )
    lines.append(
        "> read locally by Kokoro and captions are burned in later). Ambient/natural sound only."
    )
    lines.append(
        "> Requesting a slightly longer clip is fine; assembly trims it to the narration length."
    )
    lines.append("> **Paste ONE scene per generation** - never several prompts at once - so each")
    lines.append("> scene comes back as its own separate video of the stated length.")
    lines.append(
        "> **Gemini: open a NEW chat for EVERY scene.** In the same chat Gemini extends the"
    )
    lines.append("> previous video (scene 4 came back as one 40 s video of scenes 1-4).")
    lines.append(
        "> Import each download with `shorts add-clip <job> <file> <scene>`; it keeps only the new scene."
    )
    lines.append("")
    lines.append("**Before keeping a clip, watch it once and REGENERATE it if you see:**")
    lines.append(
        "- an object passing through another (spoon/knife through a glass wall, hand through a lid)"
    )
    lines.append(
        "- extra or missing hands/fingers, a hand holding nothing that should hold something"
    )
    lines.append("- an object changing shape, size, colour or count; things appearing/vanishing")
    lines.append("- liquid flowing upward, through the side of a container, or missing the target")
    lines.append("- any readable or garbled text, labels or logos")
    lines.append("")
    if steps.get("method") or steps.get("steps"):
        lines.append(f"**Method:** {steps.get('method', '')}")
        for st in steps.get("steps", []):
            lines.append(f"- {st}")
        if steps.get("tip"):
            lines.append(f"- _tip:_ {steps['tip']}")
        lines.append("")
    lines.append("---")
    lines.append("")

    bible = data.get("visual_bible") or {}
    clips = []
    for i, (s, d) in enumerate(zip(scenes, durations), 1):
        is_outro = bool(s.get("_outro"))
        label = (
            "OUTRO (like & subscribe)" if is_outro else ("HOOK" if i == 1 else f"step/scene {i}")
        )
        target = suggested_veo_length(d)
        name = clip_name(i)
        clips.append(
            {
                "index": i,
                "file": name,
                "narration_s": round(d, 2),
                "target_veo_s": target,
                "outro": is_outro,
            }
        )
        lines.append(f"## Scene {i} — {label}  →  `{VEO_DIR}/{name}`")
        lines.append(f"- **Narration ({round(d, 1)} s):** {s.get('narration', '')}")
        lines.append(f"- **Request this clip length:** ~{target} s")
        lines.append("- **Veo prompt:**")
        lines.append("")
        lines.append(
            f"  > {veo_full_prompt(s.get('veo_prompt') or s.get('image_prompt'), target, i, len(scenes), bible.get('hands'), bible.get('setting'), bible, job_look(job))}"
        )
        lines.append("")

    (job / "BRIEF.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    (job / "veo_brief.json").write_text(
        json.dumps(
            {"title": title, "veo_dir": VEO_DIR, "clips": clips}, indent=2, ensure_ascii=False
        ),
        encoding="utf-8",
    )
    return clips


def write_prompt_book(jobs, out, heading="Prompt book"):
    """One copy-paste file with every scene prompt of several jobs (reads each job's
    scenario.json + veo_brief.json, so run `shorts brief`/`prepare` first)."""
    from pathlib import Path

    from .render import build_outro
    from .script import load_scenario

    L = [
        f"# {heading}",
        "",
        "Generate each scene in **Gemini** (`+` → Create video → Portrait 9:16, format Video) or **Flow**.",
        "**Paste ONE code block per generation** (never several at once) so every scene comes back as its",
        "own separate clip. Each prompt already states its scene number and its length in seconds.",
        "**In Gemini, open a NEW chat for EVERY scene** - in the same chat it extends the previous",
        "video instead of making a new one.",
        "",
        "Regenerate a clip if you see: a second person / extra hands, a second copy of a tool, an object",
        "passing through another, exaggerated bubbles/steam/smoke, objects changing shape or count, liquid",
        "flowing the wrong way, or any text/logo.",
        "",
        "Downloads can keep their names; tell Claude which video they belong to.",
        "",
    ]
    for n, j in enumerate(jobs, 1):
        job = Path(j)
        data = load_scenario(job)
        scenes = list(data["scenes"]) + [build_outro(data, data.get("topic") or data["title"])]
        clips = json.loads((job / "veo_brief.json").read_text(encoding="utf-8"))["clips"]
        L += [
            f"## {n}. {data['title']}  ({len(scenes)} clips)",
            "",
            f"Folder: `{job}/{VEO_DIR}/`",
            "",
        ]
        for c, s in zip(clips, scenes):
            lab = "outro" if c["outro"] else ("hook" if c["index"] == 1 else f"scene {c['index']}")
            L += [
                f"**{c['file']} — {lab}, {c['target_veo_s']} s:** _{s['narration']}_",
                "",
                "```text",
                veo_full_prompt(
                    s.get("veo_prompt"),
                    c["target_veo_s"],
                    c["index"],
                    len(scenes),
                    (data.get("visual_bible") or {}).get("hands"),
                    (data.get("visual_bible") or {}).get("setting"),
                    data.get("visual_bible") or {},
                    job_look(job),
                ),
                "```",
                "",
            ]
    Path(out).write_text("\n".join(L) + "\n", encoding="utf-8")
    return out
