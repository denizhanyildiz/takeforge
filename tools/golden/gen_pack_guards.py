"""Generates pack data from the legacy code (ADR-0011 §7). Run: python3 tools/golden/gen_pack_guards.py"""
import json, copy, re, types, tempfile, pathlib
import common
from common import PACK, write_json
from shorts import realism
q = lambda s: json.dumps(s, ensure_ascii=False)
out = ["# Predicted video-model failure modes. Ported from shorts/realism.py (all entries, TF-00061).",
"# trigger: case-insensitive regex on the scene prompt. guard: sentence appended to the prompt.",
"# {match} is replaced with the matched word. seen: the real case that taught us (never sent).", ""]
for r in realism.RISK_GUARDS:
    out += ["[[guard]]", f"id = {q(r['id'])}"]
    if r["hands"]: out.append("hands_only = true")
    out += [f"trigger = '''{r['trigger']}'''", f"guard = {q(r['guard'].replace('{tool}','{match}'))}", f"seen = {q(r['seen'])}", ""]
(PACK / "risk_guards.toml").write_text("\n".join(out))
