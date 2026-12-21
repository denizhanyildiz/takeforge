"""Generates pack data from the legacy code (ADR-0011 §7). Run: python3 tools/golden/gen_pack_casting.py"""
import json, copy, re, types, tempfile, pathlib
import common
from common import PACK, write_json
from shorts import casting
q = lambda s: json.dumps(s, ensure_ascii=False)
lst = lambda a: "[" + ", ".join(q(x) for x in a) + "]"
hands = ("the hands of one young adult woman with light-medium skin, short natural unpainted nails, no rings, watch or jewellery, wearing a cream knit sweater with the sleeves pushed up to the forearms")
out = ["# Casting: every visible thing gets a fixed look the user approved (ported from shorts/casting.py).",
"# A category lists the words that signal it in a prompt and the attributes the user must decide.",
"# ask_always = living beings: never let the writer pick silently. Longer words are tried first, so 'paper towel' is not also 'towel'.", "",
"# Channel presenter hands used when a video does not describe its own (user decision 2026-12-11).",
f"default_hands = {q(hands)}", "",
"# Substances and effects that never need casting (the physics and style guards cover them).",
f"ignore = {lst(sorted(casting._IGNORE))}", "",
f"setting_attributes = {lst(['room','surfaces and materials','backdrop','light direction and time of day'])}", ""]
for name, c in casting.CATEGORIES.items():
    out += ["[[category]]", f"name = {q(name)}", f"ask_always = {str(c['ask_always']).lower()}", f"words = {lst(c['words'])}", f"attributes = {lst(c['attributes'])}", ""]
(PACK / "casting.toml").write_text("\n".join(out))
