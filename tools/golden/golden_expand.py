"""Generates golden fixtures from the legacy code (ADR-0011 §7). Run: python3 tools/golden/golden_expand.py"""
import json, copy, re, sys, types, tempfile, pathlib
import common
from common import PACK, write_json
from shorts import config
r = types.ModuleType("shorts.render")
def suggested_veo_length(narration_dur):
    for length in sorted(config.VEO_LENGTHS):
        if length >= narration_dur:
            return length
    return max(config.VEO_LENGTHS)
r.suggested_veo_length = suggested_veo_length
sys.modules["shorts.render"] = r
from shorts import brief as b, topics as t
bible = {"setting": "a sunny kitchen with a blue table.", "hands": "a man's hands with a ring.", "tomato": "a ripe red tomato", "Jar": "a clear glass jar with a silver lid", "knife": "the sharp chef's knife", "mug": 5}
prompts = [
 "one hand holds a ripe red tomato over the jar. The clip ends with the tomato in the jar.",
 "A close-up of the knife slicing the tomato on a board, no hands. Ends with two halves.",
 "Wide shot: two hands pour milk from a jar into a mug; the jars sit still.", "", None,
 "The tomatoes and jars rest. A hand points at the knife.....",
 "An overhead view of the mug. It ends.", "Eight degrees; 45 degrees above the counter, hand and fingertips on the lid.",
]
out = {"headers": [[x, b.clip_header(*x)] for x in [(None,None,None),(6,2,5),(7.9,1,1),(0,0,3),(8,None,None),(4,3,None)]],
       "lines": [], "full": [], "lengths": [[d, suggested_veo_length(d)] for d in [0,3.9,4,4.01,6,7.99,8,8.5,12]], "briefs": [], "topics": []}
for p in prompts:
    for hands in (None, "", "the hands of a chef.", "  a child's hands  "):
        out["lines"].append({"prompt": p, "hands": hands, "bible": bible, "hands_line": b.hands_line(p, hands), "cast": b.cast_line(p, bible), "camera": b.camera_line(p),
                             "no_bible_cast": b.cast_line(p, None)})
for setting in (None, "", "a dim cellar.", "  a bright loft  "):
    out["lines"].append({"setting": setting, "setting_line": b.setting_line(setting)})
for i, p in enumerate(prompts):
    for h, s, bb in ((None, None, None), ("a man's hands.", "a loft.", bible)):
        out["full"].append({"prompt": p, "seconds": [None, 4, 6.5][i % 3], "index": [None, 1, 3][i % 3], "total": [None, 5, 5][i % 3], "hands": h, "setting": s, "bible": bb,
                            "text": b.veo_full_prompt(p, [None, 4, 6.5][i % 3], [None, 1, 3][i % 3], [None, 5, 5][i % 3], h, s, bb)})
scen = [
 ({"title": " How to peel a pomegranate ", "verified_steps": {"method": "Score and soak", "steps": ["Cut the top", "Score the skin"], "tip": "Use cold water"}, "visual_bible": bible},
  [{"narration": "Cut the top off.", "veo_prompt": prompts[0]}, {"narration": "Score it.", "veo_prompt": prompts[1]}, {"narration": "Soak.", "image_prompt": prompts[2]}, {"narration": "Like and subscribe!", "veo_prompt": "One hand waves. It ends.", "_outro": True}],
  [3.2, 2.25, 5.05, 9.0]),
 ({"title": "", "visual_bible": {}}, [{"narration": "Only one.", "veo_prompt": prompts[5]}], [0.125]),
 ({"verified_steps": {"steps": []}}, [{"narration": "A", "veo_prompt": prompts[3]}, {"narration": "B"}], [4.0, 7.95]),
 ({"title": "T", "verified_steps": {"method": "m"}}, [{"narration": "Z", "veo_prompt": "x"}], [6.0]),
]
for data, scenes, durs in scen:
    with tempfile.TemporaryDirectory() as d:
        job = pathlib.Path(d) / "job one"; job.mkdir()
        clips = b.write_brief(job, data, scenes, durs)
        out["briefs"].append({"data": data, "scenes": scenes, "durations": durs, "fallback": "job one", "md": (job / "BRIEF.md").read_text(encoding="utf-8"), "clips": clips})
# build_outro lives in render.py, which needs ffmpeg tools; its source is read from the file instead.
import re as _re
_src = (common.LEGACY / "shorts" / "render.py").read_text(encoding="utf-8")
_fn = _src[_src.index("def build_outro"):_src.index("def cta_banner")]
_ns = {"re": _re}
exec(_fn, _ns)
build_outro = _ns["build_outro"]
_outro_cases = [
    ({"outro": {"narration": "Thanks! Like and SUBSCRIBE for more.", "veo_prompt": " One hand waves. ", "clip_start": 1.5, "clip_speed": None}}, "How to peel a pomegranate"),
    ({"outro": {"narration": "Bye now.", "image_prompt": "A wave."}, "scenes": [{"veo_prompt": "last prompt"}]}, "How to Boil Eggs"),
    ({"scenes": [{"veo_prompt": "", "image_prompt": "old image prompt"}]}, "Peel a tomato"),
    ({"scenes": [{"narration": "x"}], "outro": {}}, "How to"),
    ({}, "Slice bread"),
    ({"outro": {"narration": "  ", "veo_prompt": "   ", "clip_speed": 1.2}, "scenes": [{"veo_prompt": " p "}]}, "how to fold a shirt"),
]
out["outros"] = [[d, tp, build_outro(d, tp)] for d, tp in _outro_cases]
import datetime
class D(datetime.date):
    @classmethod
    def today(cls): return cls(2026, 12, 21)
t.date = D
import shorts.config as cc
with tempfile.TemporaryDirectory() as d:
    t.TOPICS_LOG = pathlib.Path(d) / "log.json"
    seq = [("How to peel", "Peel it"), (" how TO peel ", None), ("Boil an egg", None), ("", "x"), ("", "y")]
    for topic, title in seq:
        res = t.append_topic(topic, title)
    out["topics"] = {"seq": seq, "final": res, "summary": t.topics_summary(res)}
write_json("expand.json", out)
print(len(out["lines"]), len(out["full"]), len(out["briefs"]))
