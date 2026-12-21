"""Fixture for Pack::normalize_scenario: legacy `script.validate_scenario` (pydantic). Needs pydantic:
python3 -m venv /tmp/pv && /tmp/pv/bin/pip install pydantic && /tmp/pv/bin/python tools/golden/golden_scenario.py"""
import json, sys, types
import common
from common import write_json
import importlib.util, pathlib
for m in ("shorts.models",):
    sys.modules.pop(m, None)
spec = importlib.util.spec_from_file_location("shorts.models", common.LEGACY / "shorts" / "models.py")
models = importlib.util.module_from_spec(spec); sys.modules["shorts.models"] = models; spec.loader.exec_module(models)
from shorts import script

good = {"topic": "How to peel garlic", "title": "How to peel garlic fast", "title_hashtags": ["#shorts"], "description": "A game-changer hack.",
        "hashtags": ["#shorts", "#howto"], "thumbnail_hook": ["PEEL", "GARLIC", "FAST"],
        "verified_steps": {"method": "m", "steps": ["a", "b"], "tip": "t"}, "review_changes": ["x"],
        "visual_bible": {"setting": "a kitchen", "garlic": "one bulb"},
        "scenes": [{"narration": " Hook line. ", "veo_prompt": "p1"}, {"narration": "Step one.", "veo_prompt": "p2", "_outro": True},
                   {"narration": "Tip.", "extra": 1}], "outro": {"narration": "Follow for more!", "veo_prompt": "o", "z": 2}}
cases = [good]
c = json.loads(json.dumps(good)); c.pop("outro"); cases.append(c)
c = json.loads(json.dumps(good)); c["outro"] = None; c.pop("title"); c.pop("hashtags"); cases.append(c)
c = json.loads(json.dumps(good)); c.pop("visual_bible"); c["scenes"][0].pop("veo_prompt"); cases.append(c)
c = json.loads(json.dumps(good)); c["outro"] = {}; c["zeta"] = [1]; c["alpha"] = "a"; cases.append(c)
bad = []
c = json.loads(json.dumps(good)); c["scenes"] = c["scenes"][:2]; bad.append((c, ["scenes"]))
c = json.loads(json.dumps(good)); c["scenes"][1]["narration"] = "  "; bad.append((c, ["scenes.1.narration"]))
c = json.loads(json.dumps(good)); c["scenes"][2].pop("narration"); bad.append((c, ["scenes.2.narration"]))
c = json.loads(json.dumps(good)); c["scenes"][0]["narration"] = "Please subscribe now"; bad.append((c, ["scenes"]))
c = json.loads(json.dumps(good)); c.pop("scenes"); bad.append((c, ["scenes"]))
c = json.loads(json.dumps(good)); c["title"] = 5; c["hashtags"] = "x"; bad.append((c, ["title", "hashtags"]))
c = json.loads(json.dumps(good)); c["visual_bible"] = {"a": 1}; bad.append((c, ["visual_bible"]))
c = json.loads(json.dumps(good)); c["scenes"][0] = "text"; bad.append((c, ["scenes.0"]))
c = json.loads(json.dumps(good)); c["outro"] = {"narration": 3}; bad.append((c, ["outro.narration"]))
out = []
for c in cases:
    out.append({"input": c, "output": script.validate_scenario(json.loads(json.dumps(c)))})
for c, places in bad:
    try:
        script.validate_scenario(json.loads(json.dumps(c)))
        raise SystemExit("expected failure: %r" % places)
    except ValueError:
        out.append({"input": c, "output": None, "places": places})
write_json("scenario.json", {"cases": out})
