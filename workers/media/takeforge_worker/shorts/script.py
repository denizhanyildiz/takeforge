"""Scenario loading/validation and anti-hype (anti-slop) cleanup.

The scenario is now written by the MANAGER (Claude), not a local LLM, and placed in the job
folder as `scenario.json`. This module validates that JSON with pydantic and strips banned hype
at the code level as a final safeguard (see CLAUDE.md anti-slop)."""

import json
import re

from .console import warn
from .language import job_language
from .models import Scenario
from .realism import lint_risks
from .slop import cliche_opener, sanitize_hype, slop_findings  # noqa: F401 (re-exported)

# ---- Veo prompt realism lint ----------------------------------------------
# Machine check of the pack's `rules/realism.md`. Video models break physics when a prompt is
# overloaded or vague (e.g. "a spoon holding back the foam then sliding it on top" produced a
# spoon passing through a glass jar). These warnings do not block; the writer (Claude or a
# future local LLM) rewrites the flagged prompt before the clips are generated.
_SIMULTANEOUS = re.compile(r"\b(while|as (?:it|they|the)|at the same time|simultaneously)\b", re.I)
_THEN = re.compile(r"\bthen\b", re.I)
_ABSTRACT_VERB = re.compile(
    r"\b(slid(?:e|es|ing)|fold(?:s|ing)? in|tuck(?:s|ing)?|work(?:s|ing)? (?:it|the)|"
    r"morph\w*|transform\w*|turn(?:s|ing)? into|magically|holding back|hold(?:s|ing)? back)\b",
    re.I,
)
_UNCOUNTED_HANDS = re.compile(r"(?<!one )(?<!two )(?<!a )(?<!both )(?<!no )\bhands\b", re.I)
_PRINT_PROP = re.compile(r"\b(carton|bottle|box|package|packet|can|tin|bag|label|jar)\b", re.I)
_PLAIN = re.compile(r"\b(plain|unlabeled|unlabelled|blank)\b", re.I)
_UTENSIL = re.compile(r"\b(spoon|knife|fork|whisk|spatula|ladle|chopsticks?|tongs)\b", re.I)
_POUR = re.compile(r"\bpour\w*\b", re.I)
_PRONOUN_START = re.compile(r"^\s*(it|they|this|that)\b", re.I)


def lint_veo_prompt(prompt, bible=None):
    """Return a list of realism warnings for one veo_prompt (empty list = clean)."""
    p = (prompt or "").strip()
    w = []
    if not p:
        return ["empty veo_prompt"]
    if len(p.split()) > 70:
        w.append("over ~70 words; models drop details - keep one action, 2-3 sentences")
    if _SIMULTANEOUS.search(p):
        w.append("simultaneous actions ('while'/'as'); show one action per clip")
    if len(_THEN.findall(p)) > 1:
        w.append("more than one 'then'; split the motion or show only the key moment")
    m = _ABSTRACT_VERB.search(p)
    if m:
        w.append(f"abstract/risky verb '{m.group(0)}'; use a concrete physical verb")
    if _UNCOUNTED_HANDS.search(p):
        w.append("'hands' without a count; say 'one hand' or 'two hands'")
    if _UTENSIL.search(p) and _POUR.search(p):
        w.append("a utensil and a pour in the same clip; utensils tend to clip through glass")
    m = _PRINT_PROP.search(p)
    if m and not _PLAIN.search(p):
        w.append(f"'{m.group(0)}' without 'plain unlabeled'; risks garbled AI text")
    if _PRONOUN_START.search(p):
        w.append("starts with a pronoun; name the subject explicitly")
    w.extend(lint_risks(p))
    # visual_bible wording is injected per scene by brief.cast_line, no check needed.
    return w


def lint_scenario_prompts(data):
    """Warn (console) about every veo_prompt that breaks the realism rules. Returns count."""
    bible = data.get("visual_bible") or {}
    if not bible.get("setting"):
        warn(
            "Veo realism (scenario): visual_bible has no 'setting'; the channel default set "
            "(settings.json set_description) will be used - add one that matches this video's props."
        )
    items = [(f"scene {i}", s.get("veo_prompt")) for i, s in enumerate(data.get("scenes", []), 1)]
    if data.get("outro"):
        items.append(("outro", data["outro"].get("veo_prompt")))
    n = 0
    for label, prompt in items:
        for msg in lint_veo_prompt(prompt, bible):
            warn(f"Veo realism ({label}): {msg}")
            n += 1
    return n


# ---- Scenario loading / validation ----------------------------------------
def validate_scenario(data, lang=None):
    """Validate the dict against the Scenario schema, clean hype, return a normalized dict.
    Raises ValueError on a validation error (the manager fixes it)."""
    scenario = Scenario.model_validate(data)
    out = scenario.model_dump()
    out["language"] = lang or {}  # read by the slop checks, the outro and the upload text
    lint_scenario_prompts(out)
    out = sanitize_hype(out)
    for sev, where, msg in slop_findings(out):
        warn(f"AI slop {sev.upper()} ({where}): {msg}")
    return out


def load_scenario(job):
    """Read and validate the scenario.json inside a job folder."""
    data = json.loads((job / "scenario.json").read_text(encoding="utf-8"))
    return validate_scenario(data, job_language(job))
