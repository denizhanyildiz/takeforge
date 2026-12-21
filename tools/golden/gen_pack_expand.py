"""Generates pack data from the legacy code (ADR-0011 §7). Run: python3 tools/golden/gen_pack_expand.py"""
import json
import common
from common import PACK
cfg = json.load(open(common.LEGACY / "settings.json"))
q = json.dumps
L = lambda s: "'''\n" + s + "'''"
T = []
T.append("""# Expanders: the deterministic text code adds around the model's compact scene (ported from
# shorts/brief.py). Wording lives here; the order and the conditions live in code.
# [channel] holds this channel's defaults (the legacy settings.json values); project.toml
# (TF-00064) overrides them per channel.
""")
T.append("[channel]")
for k, kk in [("style","visual_style"),("physics","veo_physics"),("hands","hands_description"),("set","set_description"),("camera","default_camera"),("aspect","veo_aspect"),("clip_dir","veo_clip_dir")]:
    T.append(f"{k} = {q(cfg[kk], ensure_ascii=False)}")
T.append('framing = "Keep the key action centred in the vertical frame with a little space around it; nothing important is cut off at the edges"')
T.append(f"lengths = {q(cfg['veo_lengths'])}")
T.append("")
T.append("[patterns]")
T.append("has_hands = '''\\b(hand|hands|fingers?|fingertips?|thumbs?|palms?)\\b'''")
T.append("no_hands = '''\\bno hands\\b'''")
T.append("camera_words = '''\\b(close-?up|medium shot|wide shot|overhead|top-down|bird'?s-eye|eye-level|counter height|\\d+[- ]degrees?|low angle|high angle|macro)\\b'''")
T.append("")
T.append('''[text]
header_scene = "scene {index} of {total}"
header_one = "one scene"
length_exact = "exactly {seconds} seconds long"
length_short = "short"
header = "Generate ONE separate standalone video clip for {which} only: a single continuous shot, {length}, no cuts, no transitions, no other scenes."
hands = " The hands are {desc}; exactly these same hands in every scene."
cast_prefix = " Exact look: "
cast_item = "the {key} is {desc}"
cast_suffix = "; identical in every scene."
setting = " Setting: {setting}; the same place and light in every scene."
camera = " Camera: {camera}."
tail = "No spoken words, no on-screen text or letters, ambient/natural sound only, vertical {aspect}."
outro_label = "OUTRO (like & subscribe)"
hook_label = "HOOK"
scene_label = "step/scene {index}"''')
T.append("")
T.append("""[outro]
# Used when the scenario's outro is missing or does not ask to subscribe (legacy render.build_outro).
require = "subscrib"
fallback_narration = "Hope that helps with {topic}. Like and subscribe for more kitchen basics."
fallback_veo = "the finished result of {topic}, presented neatly on a table, slow gentle push-in"
strip_prefix = "how to "
""")
T.append("[brief]")
T.append("intro = " + L("""# Production brief — {title}

Run this brief in **Gemini** (gemini.google.com → Create video, Portrait 9:16) or
**Google Flow** with Veo. For each scene, generate
a **9:16 vertical** clip using the prompt below, request the stated duration, and
save the resulting video into the `{clip_dir}/` folder under **exactly that filename**.

> Rules: the clip must have **no speech and no on-screen text** (the narration is
> read locally by Kokoro and captions are burned in later). Ambient/natural sound only.
> Requesting a slightly longer clip is fine; assembly trims it to the narration length.
> **Paste ONE scene per generation** - never several prompts at once - so each
> scene comes back as its own separate video of the stated length.
> **Gemini: open a NEW chat for EVERY scene.** In the same chat Gemini extends the
> previous video (scene 4 came back as one 40 s video of scenes 1-4).
> Import each download with `shorts add-clip <job> <file> <scene>`; it keeps only the new scene.

**Before keeping a clip, watch it once and REGENERATE it if you see:**
- an object passing through another (spoon/knife through a glass wall, hand through a lid)
- extra or missing hands/fingers, a hand holding nothing that should hold something
- an object changing shape, size, colour or count; things appearing/vanishing
- liquid flowing upward, through the side of a container, or missing the target
- any readable or garbled text, labels or logos
"""))
T.append('method = "**Method:** {method}"')
T.append('step = "- {step}"')
T.append('tip = "- _tip:_ {tip}"')
T.append('scene_heading = "## Scene {index} — {label}  →  `{clip_dir}/{file}`"')
T.append('narration = "- **Narration ({seconds} s):** {text}"')
T.append('length = "- **Request this clip length:** ~{target} s"')
T.append('prompt_label = "- **Veo prompt:**"')
T.append('prompt_line = "  > {prompt}"')
(PACK / "expand.toml").write_text("\n".join(T)+"\n")
