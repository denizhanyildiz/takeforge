"""Splits the legacy prompt constants into pack rule files and writes the prompt goldens. Run: python3 tools/golden/gen_pack_rules.py"""
import pathlib
import common
from common import PACK, GOLDEN
from shorts import prompts as p
rules = PACK / "rules"
G, V = p.SCENARIO_GUIDE, p.VEO_PROMPT_GUIDE
a, v = p.ACCURACY_RULES, p.VOICE_RULES
i = G.index(a); head = G[:i]
rest = G[i+len(a):]
assert rest.startswith("\n\n"+v+"\n\n"), "layout"
shape = rest[len(v)+4:]
assert head.endswith("\n\n"); head = head[:-2]
j = V.index(p.REALISM_RULES); vhead = V[:j]
assert vhead.endswith("\n\n"); vhead = vhead[:-2]
r2 = V[j+len(p.REALISM_RULES):]
assert r2.startswith("\n\n"+p.SHOT_SPEC+"\n\n")
bible = r2[len(p.SHOT_SPEC)+4:]
files = {"accuracy":a,"voice":v,"scenario_head":head,"scenario_shape":shape,"veo_head":vhead,"realism":p.REALISM_RULES,"shot_spec":p.SHOT_SPEC,"veo_bible":bible}
for k,t in files.items(): (rules/f"{k}.md").write_text(t+"\n")
g = GOLDEN
(g/"scenario_guide.txt").write_text(G); (g/"veo_prompt_guide.txt").write_text(V)
print({k:len(t) for k,t in files.items()})
