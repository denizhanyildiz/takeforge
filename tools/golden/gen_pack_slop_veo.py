"""Generates pack data from the legacy code (ADR-0011 §7). Run: python3 tools/golden/gen_pack_slop_veo.py"""
import json, copy, re, types, tempfile, pathlib
import common
from common import PACK, write_json
from shorts import slop, realism, script
q = lambda s: json.dumps(s, ensure_ascii=False)
L = lambda s: "'''" + s + "'''"
out = ['# Anti-slop rules (ported from the shorts pipeline `slop.py`). Regexes are matched case-insensitively\n# unless they sit in [case_sensitive]. They may use look-around and back-references.\n']
out.append("hype_silence = " + L(slop._HYPE_SIL.pattern) + "\n")
out.append("hype_tag = " + L(slop._HYPE_TAG.pattern) + "\n")
out.append("cliche_opener = " + L(slop._CLICHE_OPENER.pattern) + "\n")
out.append("emoji = " + L(slop._EMOJI.pattern.encode('unicode_escape').decode().replace("\\U0001f300","\\x{1F300}").replace("\\U0001faff","\\x{1FAFF}").replace("\\u2600","\\x{2600}").replace("\\u27bf","\\x{27BF}").replace("\\U0001f000","\\x{1F000}").replace("\\U0001f2ff","\\x{1F2FF}")) + "\n")
out.append("contraction = " + L(slop._CONTRACTION.pattern) + "\n")
out.append("required_hashtags = [\"#shorts\", \"#howto\"]\n")
for pat, rep in slop._HYPE_MAP:
    out.append("[[hype_map]]\npattern = " + L(pat.pattern) + "\nreplace = " + q(rep) + "\n")
out.append("[case_sensitive]\nall_caps_title = " + L(r"\b[A-Z]{4,}\b") + "\n")
out.append("""[thresholds]
staccato_max_words = 4
staccato_run = 3
contractions_min_words = 40
rhythm_min_sentences = 6
rhythm_max_stdev = 2.0
opener_repeat = 3
max_exclamations = 1
max_dashes = 2
max_hashtags = 6
max_title_hashtags = 3
""")
out.append("""[messages]
emoji = "emoji - reads as auto-generated"
cliche_opener = "cliche opener (\\"Most people...\\", \\"Did you know...\\") - start with a concrete action, object or observation"
question_hook = "rhetorical-question hook - a statement or a visible problem usually lands better"
staccato = "{n} very short sentences in a row - the \\"Do X. Do Y. Done.\\" staccato is the #1 AI-narrator tell; merge some"
no_contractions = "no contractions anywhere (you'll, it's, don't) - sounds read, not spoken"
monotone = "every sentence is about {n} words long - vary the rhythm"
repeated_opener = "{n} scenes start with \\"{word}\\" - vary the openings"
exclamations = "{n} exclamation marks - calm, confident voice; at most one"
dashes = "em-dash chains - a typical LLM rhythm; use full stops"
hashtag_spam = "hashtag spam - at most 6 in the description, 3 in the title"
caps_title = "ALL-CAPS word in the title - clickbait look"
""")
for p in slop.SLOP_PHRASES:
    out.append("[[phrase]]\n" + f"id = {q(p['id'])}\nexamples = {q(p['examples'])}\nwhere = {q(p['where'])}\nseverity = {q(p['severity'])}\npattern = {L(p['re'])}\nwhy = {q(p['why'])}\n")
pathlib.Path("packs/youtube-short-howto/slop.toml").write_text("\n".join(out))

v = ['# Video-prompt realism lint (ported from `script.lint_veo_prompt` and `realism.lint_risks`).\n# Patterns are case-insensitive. The combination logic lives in code; wording and numbers live here.\nmax_words = 70\n']
pats = {"simultaneous": script._SIMULTANEOUS, "then": script._THEN, "abstract_verb": script._ABSTRACT_VERB,
 "uncounted_hands": script._UNCOUNTED_HANDS, "print_prop": script._PRINT_PROP, "plain": script._PLAIN,
 "utensil": script._UTENSIL, "pour": script._POUR, "pronoun_start": script._PRONOUN_START,
 "no_hands": realism._NO_HANDS, "one_hand": realism._ONE_HAND, "other_hand": realism._OTHER_HAND, "food_task": realism._FOOD_TASK}
v.append("[patterns]")
for k, r in pats.items(): v.append(f"{k} = {L(r.pattern)}")
v.append("static_subject = " + L(r"\b(sits?|stands?|rests?|lies?)\b"))
v.append("any_hands = " + L(r"\bhands?\b"))
v.append("end_state = " + L(r"\b(ends?|ending|by the end|stops?|finish\w*)\b"))
v.append("")
v.append('''[messages]
empty = "empty veo_prompt"
too_long = "over ~70 words; models drop details - keep one action, 2-3 sentences"
simultaneous = "simultaneous actions ('while'/'as'); show one action per clip"
many_then = "more than one 'then'; split the motion or show only the key moment"
abstract_verb = "abstract/risky verb '{match}'; use a concrete physical verb"
uncounted_hands = "'hands' without a count; say 'one hand' or 'two hands'"
utensil_pour = "a utensil and a pour in the same clip; utensils tend to clip through glass"
print_prop = "'{match}' without 'plain unlabeled'; risks garbled AI text"
pronoun_start = "starts with a pronoun; name the subject explicitly"
free_hand = "'one hand' does a hand task but the other hand is not described; say what it does (e.g. 'the other hand steadies the tomato') or 'the other hand stays out of frame' - otherwise the model invents a second person"
static_no_hands = "static subject without 'No hands.'; add it so the model does not add a person"
no_end_state = "no end state; say what the frame shows when the clip stops ('The clip ends with...')"
no_setting = "visual_bible has no 'setting'; the channel default set (settings.json set_description) will be used - add one that matches this video's props."''')
pathlib.Path("packs/youtube-short-howto/veo_lint.toml").write_text("\n".join(v)+"\n")
