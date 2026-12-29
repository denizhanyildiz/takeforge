"""Risk-guard catalog: predicted video-model failure modes -> mitigation text per scene.

Video models (Veo in Gemini/Flow) fail in predictable ways: an extra pair of hands appears,
a second copy of the knife shows up, bubbles erupt like a fizzy drink, a spoon passes through
glass. Rather than hoping each prompt writer remembers every trap, this module keeps them as
DATA: each entry has a trigger (what in the scene prompt makes the failure likely), a guard
(the sentence appended to that scene's prompt to prevent it) and the real case that taught us.

`brief.veo_full_prompt` appends `scene_guards(prompt)` to every scene automatically, and
`script.lint_veo_prompt` adds `lint_risks(prompt)` warnings. To teach the pipeline a new
failure: add one entry to RISK_GUARDS (and the observed case in `seen`). This is how the
product gets better over time without depending on who/what writes the scenario.
"""

import re

_NO_HANDS = re.compile(r"\bno hands\b", re.I)
_TOOL = re.compile(
    r"\b(knife|spoon|whisk|spatula|fork|scissors|peeler|ladle|tongs|"
    r"honing rod|grater|rolling pin|brush|screwdriver)\b",
    re.I,
)

# Each entry: id, trigger (regex on the scene's veo_prompt), guard (sentence for Veo),
# hands (True = only when hands appear), seen (the real failure that motivated it).
RISK_GUARDS = [
    {
        "id": "single_operator",
        "hands": True,
        "trigger": r"\b(hand|hands|fingers?|thumbs?|palms?)\b",
        "guard": "All hands belong to ONE single person seen from the same side for the whole "
        "clip; no second person, no extra pair of hands, no hand entering from the "
        "opposite side",
        "seen": "2026-12-11 knife hook: after the cut a second knife hand appeared, as if two "
        "people were working",
    },
    {
        "id": "single_tool_copy",
        "hands": False,
        "trigger": _TOOL.pattern,
        "guard": "There is exactly one {tool} in the scene; it stays in the same hand (or in the "
        "same place) for the whole clip and no second {tool} appears",
        "seen": "2026-12-11 knife hook: a second knife appeared right after the first cut",
    },
    {
        "id": "cutting",
        "hands": False,
        "trigger": r"\b(slic\w*|chop\w*|dic(?:e|es|ing)|scor(?:e|es|ing)|carv\w*)\b"
        # "cut" alone is also said of glass, wire or paper: only with a hand or a blade at it.
        r"|\bhands?\s+cut\w*|\bcut\w*\b[\s\S]*\b(?:knife|knives|scissors|cleaver)\b"
        r"|\b(?:knife|knives|scissors|cleaver)\b[\s\S]*\bcut\w*\b",
        "guard": "The free hand only steadies the food with curled fingertips and never holds a "
        "second blade; the knife moves in one continuous stroke and the food separates "
        "only along that cut",
        "seen": "2026-12-11 knife hook",
    },
    {
        "id": "subtle_bubbles",
        "hands": False,
        "trigger": r"\b(bubbl\w*|fizz\w*|air pockets?)\b",
        "guard": "Bubbles stay subtle and realistic: only a few tiny bubbles rising slowly, "
        "never a fizzing stream, foaming or boiling",
        "seen": "2026-12-11 whetstone soak: the stone gushed bubbles like a fizzy drink",
    },
    {
        "id": "submerged_still",
        "hands": False,
        "trigger": r"\b(soak\w*|submerg\w*|sinks?|under the water|underwater|bowl of water|in water|into [^.]*water)\b",
        "guard": "Anything resting in water stays still and keeps its exact shape and colour; "
        "the water surface stays calm",
        "seen": "2026-12-11 whetstone soak",
    },
    {
        "id": "faint_steam",
        "hands": False,
        "trigger": r"\b(steam\w*|smok\w*|vapou?r)\b",
        "guard": "Steam or smoke is faint and thin, drifting slowly upward, never hiding the subject",
        "seen": "preventive",
    },
    {
        "id": "gentle_frying",
        "hands": False,
        "trigger": r"\b(sizzl\w*|fry\w*|fried|skillet|frying pan|burner|stovetop|flame)\b",
        "guard": "Cooking stays calm: gentle sizzle, no flames rising from the pan, no large "
        "splatter; any burner flame is small, blue and steady",
        "seen": "preventive",
    },
    {
        "id": "liquid_flow",
        "hands": False,
        "trigger": r"\b(pour\w*|stream|drips?|dripping|flows?)\b",
        "guard": "Liquid leaves only through an open spout or rim in one thin continuous stream, "
        "lands inside the target and the level rises gradually without overflowing",
        "seen": "2026-12-10 froth: milk/foam handling broke physics",
    },
    {
        "id": "gradual_change",
        "hands": False,
        "trigger": r"\b(ris(?:e|es|ing)|puff\w*|doubl\w*|swell\w*|melt\w*|brown\w*|thicken\w*|"
        r"turns? (?:frothy|foamy|amber|brown|golden))\b",
        "guard": "Any change in size, colour or texture happens slowly and only partly within the "
        "clip; nothing expands or transforms suddenly",
        "seen": "preventive",
    },
    {
        "id": "eggs",
        "hands": False,
        "trigger": r"\beggs?\b",
        "guard": "Exactly the stated number of eggs; a shell breaks only once and its pieces stay "
        "in the hand; the yolk stays whole unless the prompt says it is cut",
        "seen": "preventive",
    },
    {
        "id": "lids",
        "hands": False,
        "trigger": r"\b(lid|cap)\b",
        "guard": "A lid only turns around the container's own axis and stays seated on its mouth",
        "seen": "preventive",
    },
    {
        "id": "sharpening_contact",
        "hands": False,
        "trigger": r"\b(whetstone|sharpening stone|honing rod|sharpen\w*|hon(?:e|es|ing))\b",
        "guard": "During the stroke the blade edge stays pressed flat against the stone or rod the "
        "whole time at the same shallow angle; it never lifts into the air, and the "
        "stone stays still on its towel",
        "seen": "2026-12-11 knife scene 4: the knife lifted off the stone and hovered; the hands "
        "kept shifting grip instead of making one stroke",
    },
    {
        "id": "splitting",
        "hands": False,
        "trigger": r"\b(pull\w* (?:it )?apart|split\w*|tear\w*)\b|\bhalves\s*(?:[.,;]|$)",
        "guard": "It separates only along existing cuts; the pieces keep their combined "
        "size and no extra pieces appear",
        "seen": "preventive",
    },
]

for _r in RISK_GUARDS:
    _r["_re"] = re.compile(_r["trigger"], re.I)


def scene_guards(prompt):
    """Guard sentences to append to one scene prompt (deduplicated, catalog order)."""
    p = prompt or ""
    no_hands = bool(_NO_HANDS.search(p))
    out = []
    for r in RISK_GUARDS:
        m = r["_re"].search(p)
        if not m or (r["hands"] and no_hands):
            continue
        text = r["guard"]
        if "{tool}" in text:
            text = text.format(tool=m.group(0).lower())
        if text not in out:
            out.append(text)
    return out


_ONE_HAND = re.compile(r"\bone hand\b", re.I)
_OTHER_HAND = re.compile(
    r"\b(other hand|second hand|free hand|both hands|two hands|"
    r"out of frame|left hand|right hand)\b",
    re.I,
)
_FOOD_TASK = re.compile(r"\b(slic\w*|cut\w*|chop\w*|scor\w*|peel\w*|crack\w*|hold\w*)\b", re.I)


def lint_risks(prompt):
    """Extra warnings that need the writer's judgement (guards cannot fix them alone)."""
    p = prompt or ""
    w = []
    if _ONE_HAND.search(p) and _FOOD_TASK.search(p) and not _OTHER_HAND.search(p):
        w.append(
            "'one hand' does a hand task but the other hand is not described; say what "
            "it does (e.g. 'the other hand steadies the tomato') or 'the other hand stays "
            "out of frame' - otherwise the model invents a second person"
        )
    if (
        _NO_HANDS.search(p) is None
        and re.search(r"\b(sits?|stands?|rests?|lies?)\b", p, re.I)
        and not re.search(r"\bhands?\b", p, re.I)
    ):
        w.append("static subject without 'No hands.'; add it so the model does not add a person")
    if not re.search(r"\b(ends?|ending|by the end|stops?|finish\w*)\b", p, re.I):
        w.append(
            "no end state; say what the frame shows when the clip stops ('The clip ends with...')"
        )
    return w
