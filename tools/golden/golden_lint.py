"""Generates golden fixtures from the legacy code (ADR-0011 §7). Run: python3 tools/golden/golden_lint.py"""
import json, copy, re, types, tempfile, pathlib
import common
from common import PACK, write_json
from shorts import slop, realism, script
def sc(narr, **kw):
    d = {"title":"How to peel a pomegranate","description":"A simple method.","title_hashtags":["#shorts","#pomegranate"],
         "hashtags":["#shorts","#howto","#fruit"],"thumbnail_hook":["CUT","SCORE","PEEL"],
         "scenes":[{"narration":n,"veo_prompt":"one hand holds a plain bowl. The clip ends with the bowl on the counter."} for n in narr],
         "outro":{"narration":"Thanks for watching, like and subscribe for more fruit tricks.","veo_prompt":"One hand waves. The clip ends with the frame empty."}}
    d.update(kw); return d
cases = {
 "clean": ["Perfect results, easily, in seconds!", "It's a mess-free hack - no fuss at all.", "Do this, instantly, like a pro.", "easy , secret ;; trick..", "", "the secret is simple. perfectly done. 100% foolproof", "Pour it — slowly, then wait."],
}
scen = [
 sc(["Slice the top off the fruit and set it aside.","Score the skin in four places, just through the rind.","Submerge it in a bowl of water and pull it apart.","Let the seeds sink and the pith float, then skim it."]),
 sc(["Most people peel it wrong!","Let's dive in. It's that simple.","Cut. Score. Open. Done.","Amazing, incredible, absolutely stunning 😀"], title="HOW TO PEEL A POMEGRANATE FAST", hashtags=["#a","#b","#c","#d","#e","#f","#g"], title_hashtags=["#1","#2","#3","#4"]),
 sc(["Did you know this works?","Do it. Flip it. Taste it. Done.","Ok.","Fine."]),
 sc(["Whether you're new or not, look no further.","Trust me, here's the thing - the secret.","Game-changer! Unlock the ultimate seamless flow!","Boom, voila, there you have it."], outro={"narration":"Don't forget to smash that like and ring the bell, comment below.","veo_prompt":"Zoom."}),
 sc(["Cut the fruit open - gently - along the score - then pull - slowly - apart - and rest - it.","Water first.","Water next.","Water last."], outro={}),
 sc(["First cut. Next cut. Then more. Then done. Okay then. Yes then. Alright then. Fine then."]*1 + ["Water helps. Seeds sink. Pith floats. Skim it off. Pour it out. Rinse them. Dry them."]),
 sc(["We cut it. We score it. We open it. We rinse it. We skim it. We dry it. We eat it."]*2, outro=None),
 {"scenes":[{"narration":"hello there friend"},{"narration":"hello again you"},{"narration":"hello once more"},{"narration":"hello for last"}],"title":"","description":""},
 sc(["Cut it?","Then you'll score it, and it's fine.","You'll rinse them.","It's done."], title="Pomegranate in seconds - the perfect hack"),
]
prompts = [
 "one hand tilts a plain clear glass jar of milk over a black mug. A thin stream of milk pours from the jar's open mouth into the mug. The clip ends with the jar upright beside the mug.",
 "A spoon holding back the foam then sliding it on top while another pours then waits then stirs.",
 "Hands cut a tomato on a board.",
 "A carton of milk sits on a marble counter.",
 "It slices the bread. A knife and a pour at the same time.",
 "one hand slices a tomato with a knife. The clip ends with two halves.",
 "one hand holds a knife and the other hand steadies the tomato. It stops with two slices.",
 "", "   ",
 "A bottle and a jar rest on the table, no hands. Finish with both visible.",
 "Two hands tuck the dough while another folds in the flour, magically transforming it. " + "word " * 70,
 "one hand pours water from a plain unlabeled bottle into a glass; the clip ends with the glass full.",
 "The whetstone sits in a bowl of water, soaking. A knife hones against it. Ends with the knife flat.",
 "A can of beans stands on the counter. Bubbles rise as steam drifts, sizzling in the skillet.",
]
out = {"clean": [[t, slop._clean(t)] for t in cases["clean"]],
       "sanitize": [], "slop": [], "veo": [[p, script.lint_veo_prompt(p)] for p in prompts],
       "guards": [[p, realism.scene_guards(p)] for p in prompts],
       "prompts": []}
for d in scen:
    a = copy.deepcopy(d)
    out["slop"].append([d, [list(f) for f in slop.slop_findings(copy.deepcopy(d))]])
    b = slop.sanitize_hype(copy.deepcopy(d))
    out["sanitize"].append([d, b])
out["banned_phrases_text"] = slop.banned_phrases_text()
write_json("lint.json", out)
print(len(out["slop"]), sum(len(x[1]) for x in out["slop"]), sum(len(x[1]) for x in out["veo"]))
