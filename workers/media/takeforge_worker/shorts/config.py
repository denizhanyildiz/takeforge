"""Central configuration and constants. Every module imports from here.

Architecture (2026-12 migration): video GENERATION no longer happens locally — the
imagery/motion is produced with Google Gemini/Veo inside Google Flow (the manager,
Claude, writes the brief; the user generates the clips). This package is the LOCAL ASSEMBLY +
branding side: Kokoro narration, word-timed subtitles, music, CTA, thumbnails and FFmpeg muxing.
The data folders (fonts/ music/ voices/ output/ and settings.json) stay in the project root.
ROOT = project root (one level above this package).
"""

import os

os.environ.setdefault("PYTORCH_ENABLE_MPS_FALLBACK", "1")

import json
from pathlib import Path

# Data root (settings.json, fonts/, music/, voices/, output/): the pipeline folder the user chose
# in Settings → Video engine, handed over by the bridge (TF-00096: the code lives in Takeforge now).
ROOT = Path(os.environ.get("TAKEFORGE_SHORTS_ROOT") or Path(__file__).resolve().parents[1])
CFG = json.loads((ROOT / "settings.json").read_text(encoding="utf-8"))

# Video constants
W, H, FPS, SR = 1080, 1920, 30, 24000
ENC = [
    "-c:v",
    "libx264",
    "-preset",
    "veryfast",
    "-crf",
    "20",
    "-pix_fmt",
    "yuv420p",
    "-r",
    str(FPS),
]

# Folders
FONTS = ROOT / "fonts"  # OFL fonts (subtitles + thumbnails)
VOICES_DIR = ROOT / "voices"  # local Kokoro voice .pt files
OUTPUT_DIR = ROOT / "output"  # produced videos (each job in its own folder)
TOPICS_LOG = ROOT / "produced_topics.json"  # history of made topics (duplicate prevention)

# Settings for the Veo clips (generated in Flow)
VEO_DIR = CFG.get("veo_clip_dir", "veo_clips")  # subfolder in the job where Veo clips are dropped
VEO_LENGTHS = CFG.get("veo_lengths", [4, 6, 8])  # clip durations Veo supports (seconds)
VEO_ASPECT = CFG.get("veo_aspect", "9:16")

# The brand visual style appended to every Veo prompt (see settings.json -> visual_style).
# FLUX is gone; Veo now. Photorealistic look (user switched from flat-editorial illustration
# to photoreal on 2026-12-09 to escape the "AI look").
VEO_STYLE = CFG.get(
    "visual_style",
    "photorealistic cinematic video, natural light that fits the place, shallow depth of "
    "field, realistic textures, documentary look, vertical 9:16 framing, no on-screen text",
)
# Older settings.json files hold Takeforge's first style, written for cooking videos. The place comes
# from the scenario and the camera from the scene, so in a factory it contradicted both (TF-00188).
# Only that style is corrected; one the user wrote is left alone.
_COOKING = (
    ("real modern kitchen, soft natural window light", "natural light that fits the place"),
    ("subtle handheld camera movement, ", ""),
    ("documentary food-cinematography look", "documentary look"),
)
if all(old in str(VEO_STYLE) for old, _ in _COOKING):
    for _old, _new in _COOKING:
        VEO_STYLE = VEO_STYLE.replace(_old, _new)

# Physics guard appended to every Veo prompt (settings.json -> veo_physics). Video models tend to
# break real-world physics (utensils passing through glass, extra hands, morphing objects);
# this block states the invariants explicitly. See prompts.REALISM_RULES.
VEO_PHYSICS = CFG.get(
    "veo_physics",
    "physically accurate real-world motion, solid objects never "
    "pass through each other, utensils only enter containers through their "
    "open top, liquids flow out of the container opening and fall with gravity "
    "into the target, every object keeps the same shape, size and count for the "
    "whole clip, nothing appears or disappears, any hands are natural adult "
    "hands with five fingers entering from the edge of the frame, only one "
    "person's hands ever appear and no tool is ever duplicated, slow "
    "steady movements",
)

# The channel's on-screen "presenter hands" (settings.json -> hands_description). Without it every clip
# invents a different person's hands (gender, skin tone, sleeves, rings change between scenes).
# User decision 2026-12-11: a woman's hands, matching the female narrator (af_bella).
# A scenario can override it per video with visual_bible["hands"].
VEO_HANDS = CFG.get(
    "hands_description",
    "the hands of one young adult woman with light-medium skin, "
    "short natural unpainted nails, no rings, watch or jewellery, wearing a "
    "cream knit sweater with the sleeves pushed up to the forearms",
)

# Where the clip happens (settings.json -> set_description). A scenario should set its own
# visual_bible["setting"]; this channel default is used when it does not, so the room,
# counter and light never change between scenes of one video.
VEO_SET = CFG.get(
    "set_description",
    "a bright modern home kitchen with a light oak wooden countertop, a white tiled backsplash and soft morning daylight from a window on the left",
)

# Camera used when a scene prompt does not state shot size/angle itself
# (settings.json -> default_camera).
VEO_CAMERA = CFG.get(
    "default_camera",
    "medium close-up from about 30 degrees above, the action filling the centre of the vertical frame",
)
if "30 degrees above counter height, the action" in str(VEO_CAMERA):  # the first default (TF-00188)
    VEO_CAMERA = VEO_CAMERA.replace("above counter height", "above")

# Always appended: keep the key action centred and whole in the 9:16 frame.
VEO_FRAMING = (
    "Keep the key action centred in the vertical frame with a little space around "
    "it; nothing important is cut off at the edges"
)
