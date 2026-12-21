"""Generates golden fixtures from the legacy code (ADR-0011 §7). Run: python3 tools/golden/golden_casting.py"""
import json, copy, re, types, tempfile, pathlib
import common
from common import PACK, write_json
from shorts import casting as c
H = "the hands of one young adult woman, cream sleeves"
def sc(prompts, bible=None, outro=None, **kw):
    d = {"title": "How to peel a pomegranate", "scenes": [{"narration": "x", "veo_prompt": p} for p in prompts], "visual_bible": bible if bible is not None else {}}
    if outro is not None: d["outro"] = {"narration": "y", "veo_prompt": outro}
    d.update(kw); return d
scen = [
 sc(["one hand holds a pomegranate over a plain glass bowl on the counter.", "A knife scores the skin; paper towel beside the cutting board.", "A dog sits by the fridge and a woman smiles."]),
 sc(["one hand holds a pomegranate.", "Seeds drop into the bowl of water, foam and steam rise."], bible={"setting": "a bright kitchen", "pomegranate": "one ripe red pomegranate", "bowl": "a plain glass bowl", "hands": "a man's hands"}, outro="Wave goodbye with a hand."),
 sc(["The cat watches two eggs in a skillet on the stove.", "Puppies and kittens play near a mug of coffee."], bible={"egg": "two brown eggs", "skillet": "black cast iron", "Chef": "a tall chef in white"}, casting_confirmed=True),
 sc(["Parsley and basil on a board with tongs and a honing rod.", "A banana peel; berries in a colander; a lemon half."], bible={"setting": "x"}, casting_confirmed=False, title="Herbs"),
 sc([]),
 {"scenes": [{"narration": "a"}], "visual_bible": {"jar": "a clear jar with a lid", "mug": ""}},
 sc(["one hand tilts a jar over a mug.", "An open microwave beside a toaster and a blender."], bible={"jar": "clear glass jar", "mug": "black mug"}, outro="A hand points at the frame.", casting_confirmed=True),
]
texts = ["A woman holds a paper towel and a towel.", "", "Eggs, egg, EGGS and an eggplant.", "kid and kids and people", "the goldfish and fish, a hen"]
out = {"hands": H, "entities": [[t, c.entities_in(t)] for t in texts], "cases": []}
for d in scen:
    for h in ("", H):
        out["cases"].append({"data": d, "hands": h, "uncovered": c.uncovered(d, h), "cast_list": c.cast_list(d, h),
                             "status": [c.casting_status(d, h)[0], c.casting_status(d, h)[1]], "markdown": c.questions_markdown(d, h)})
write_json("casting.json", out)
print(len(out["cases"]))
