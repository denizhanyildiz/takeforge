"""Anti-"AI slop" rules, as data + code (one place for everything that makes a Short sound or
look machine-made).

Viewers called early videos "AI slop". Every lesson learned since lives here instead of in a
notes file, so any writer (Claude now, a local LLM later) is held to the same standard:

1. `sanitize_hype` - banned hype ("easy", "perfect", "in seconds", "hack"...) is REMOVED or
   replaced automatically from title / description / narration / hashtags.
2. `SLOP_PHRASES` - a catalog of AI-tell phrases (trigger regex -> why it reads as slop, plus
   the case that taught it). `prompts.VOICE_RULES` lists them for the writer up front.
3. `slop_findings` - structural tells the regexes cannot see: staccato "Do X. Do Y. Done."
   runs, no contractions, monotone sentence length, the same opener word over and over,
   exclamation marks, em-dash chains, emoji, a rhetorical-question hook, hashtag spam.
   Severity "block" stops `shorts prepare` (narration is recorded there) until the scenario is
   rewritten; "warn" is printed for the writer to judge.
Also enforced elsewhere: a CTA in a scene is rejected by the schema (models.py), the outro CTA
is guaranteed by render.build_outro, subtitles/banner are deliberately understated
(settings.json `subtitles`, render.cta_banner), and the realism guards (realism.py) keep the
footage itself from showing typical AI-video artefacts.

When a viewer or the user spots a new slop tell: add a SLOP_PHRASES entry (or a structural
check below) so every future video is protected - do not just fix that one video.
"""

import re
import statistics

# ---- Anti-hype (anti-slop) cleanup ----------------------------------------
# Banned hype -> either removed or replaced with a plainer synonym. Even though the scenario
# is written by Claude, this is an invariant last-line safeguard at the code level.
_HYPE_SIL = re.compile(
    r"\s*(?:[—–,-]\s*)?\b(?:no[- ]?mess|mess[- ]?free|mess free|without (?:any )?mess|"
    r"no[- ]?fuss(?: at all)?|fuss[- ]?free|foolproof|instantly|in \d+ seconds|in seconds|100\s*%|like a pro|every single time)(?!\w)",
    re.I,
)
_HYPE_MAP = [
    (re.compile(r"\bperfectly\b", re.I), "nicely"),
    (re.compile(r"\bperfect\b", re.I), "great"),
    (re.compile(r"\beasily\b", re.I), "smoothly"),
    (re.compile(r"\beasy\b", re.I), "simple"),
    (re.compile(r"\bhacks\b", re.I), "tricks"),
    (re.compile(r"\bhack\b", re.I), "trick"),
    (re.compile(r"\bsecret\b", re.I), ""),
]


def _clean(t):
    if not t:
        return t
    t = _HYPE_SIL.sub("", t)
    for pat, rep in _HYPE_MAP:
        t = pat.sub(rep, t)
    t = re.sub(r"\s{2,}", " ", t)
    t = re.sub(r"\s+([,.;!?])", r"\1", t)
    t = re.sub(r"([,;])\s*([,;.])", r"\2", t)
    t = re.sub(r"[—–-]\s*([.,;!?])", r"\1", t)
    t = re.sub(r"\.{2,}", ".", t)
    t = re.sub(r"([.!?])\s*([,;])", r"\2", t)
    t = re.sub(r"([.!?;,])\s*\1", r"\1", t)
    t = re.sub(r"(^[\s,;:—–-]+)|([\s,;:—–-]+$)", "", t)
    t = t.strip()
    if t:
        t = t[0].upper() + t[1:]
        t = re.sub(r"([.!?]\s+)([a-z])", lambda m: m.group(1) + m.group(2).upper(), t)
    return t


# Hype inside a hashtag body (written without spaces, so _HYPE_MAP misses it): drop the tag.
_HYPE_TAG = re.compile(
    r"(no[-_]?mess|mess[-_]?free|foolproof|instant(?:ly)?|100|like[-_]?a[-_]?pro|"
    r"in[-_]?seconds|perfect|easy|hacks?|secret|effortless|flawless|magic)",
    re.I,
)


def _clean_hashtag_list(tags, required=None):
    """Drop hype hashtags, dedupe, and guarantee the required ones."""
    out, seen = [], set()
    for t in tags or []:
        t = str(t).strip()
        if not t:
            continue
        if not t.startswith("#"):
            t = "#" + t.lstrip("#")
        if _HYPE_TAG.search(t[1:]):
            continue
        low = t.lower()
        if low in seen:
            continue
        seen.add(low)
        out.append(t)
    for z in reversed(required or []):
        if z.lower() not in seen:
            out.insert(0, z)
            seen.add(z.lower())
    return out


# Cliche/robotic opener patterns (at the start of the hook). For a manager warning.
_CLICHE_OPENER = re.compile(
    r"^\s*(?:most people|a lot of people|people (?:think|believe|say)|everyone|everybody|"
    r"nobody|we all|did you know|ever wondered|here'?s how|in this video|stop (?:doing|using))\b",
    re.I,
)


def cliche_opener(text):
    """Does the hook start with a cliche pattern? (For a director/skill warning.)"""
    return bool(_CLICHE_OPENER.search(text or ""))


def sanitize_hype(data):
    """Strip banned hype from the scenario (title, description, scenes, outro, hashtags)."""
    # The word lists are English; in another language they would cut good words out.
    clean = _clean if not data.get("language") else lambda text: text
    data["title"] = clean(data.get("title"))
    data["description"] = clean(data.get("description"))
    data["title_hashtags"] = _clean_hashtag_list(data.get("title_hashtags"))
    data["hashtags"] = _clean_hashtag_list(data.get("hashtags"), required=["#shorts", "#howto"])
    for s in data.get("scenes", []):
        s["narration"] = clean(s.get("narration"))
    if data.get("outro"):
        data["outro"]["narration"] = clean(data["outro"].get("narration"))
    return data


# ---- AI-tell phrase catalog -------------------------------------------------
# where: "text" = title, description, thumbnail hook, every narration; "outro" = outro only;
# "hook" = first scene only. severity: block | warn.
SLOP_PHRASES = [
    {
        "id": "dive_in",
        "examples": "let's dive in, let's get started, without further ado",
        "where": "text",
        "severity": "block",
        "re": r"\blet'?s (?:dive|jump|get) (?:in|into|started)\b|\bwithout further ado\b",
        "why": "YouTube-template filler; a real host just starts",
    },
    {
        "id": "buzzwords",
        "examples": "game-changer, level up, next-level, elevate, unlock, delve, seamless, effortless, life-changing, mind-blowing, must-try, ultimate, revolutionize, supercharge",
        "where": "text",
        "severity": "block",
        "re": r"\b(?:game[- ]?changer|level up|next[- ]level|elevate|unlock|delve|seamless(?:ly)?|"
        r"effortless(?:ly)?|life[- ]chang\w*|mind[- ]blow\w*|must[- ](?:try|have|know)|ultimate|"
        r"revolutioni[sz]\w*|supercharge\w*)\b",
        "why": "marketing buzzwords LLMs overuse; say what actually happens instead",
    },
    {
        "id": "hype_adjectives",
        "examples": "amazing, incredible, stunning, insane, absolutely, literally, magical, flawless",
        "where": "text",
        "severity": "block",
        "re": r"\b(?:amazing|incredibl[ey]|stunning|insane(?:ly)?|absolutely|literally|"
        r"magical|flawless(?:ly)?)\b",
        "why": "empty superlatives; show the result, don't rate it",
    },
    {
        "id": "fake_intimacy",
        "examples": "trust me, here's the thing/kicker/secret, the best part?, you won't believe, the secret, nobody tells you",
        "where": "text",
        "severity": "block",
        "re": r"\btrust me\b|\bhere'?s the (?:thing|kicker|secret|deal)\b|\bthe best part\??\b|"
        r"\byou won'?t believe\b|\bthe (?:real )?secret\b|\bnobody tells you\b",
        "why": "manufactured suspense; classic AI/clickbait voice",
    },
    {
        "id": "wrap_up_cliche",
        "examples": "it's that simple, and that's it, voila, boom, just like that, there you have it, say goodbye to, say hello to",
        "where": "text",
        "severity": "block",
        "re": r"\bit'?s (?:that|this|really that) simple\b|\band that'?s it\b|\bvoil[aà]\b|\bboom\b|"
        r"\bjust like that\b|\bthere you have it\b|\bsay goodbye to\b|\bsay hello to\b",
        "why": "stock wrap-up lines that every generated script ends with",
    },
    {
        "id": "audience_filler",
        "examples": "whether you're..., look no further, in today's video, you've been doing it wrong",
        "where": "text",
        "severity": "block",
        "re": r"\bwhether you'?re\b|\blook no further\b|\bin today'?s (?:video|world|fast)\b|"
        r"\byou'?ve been doing it wrong\b|\bstop doing it wrong\b",
        "why": "generic audience framing instead of a concrete first line",
    },
    {
        "id": "begging_cta",
        "examples": "don't forget to, smash that like, hit the bell, ring the bell, comment below (outro)",
        "where": "outro",
        "severity": "block",
        "re": r"\bdon'?t forget to\b|\bsmash (?:that|the)\b|\bhit (?:that|the) (?:like|subscribe|bell)\b|"
        r"\bring the bell\b|\bcomment below\b",
        "why": "begging CTA; one plain, topic-themed line is enough",
    },
    {
        "id": "generic_thanks",
        "examples": "Thanks for watching... as the outro opener (warning)",
        "where": "outro",
        "severity": "warn",
        "re": r"^\s*thanks? (?:you )?for watching\b",
        "why": "the most generic outro opener; tie the outro to this video's topic",
    },
]
_PHRASE_RE = [(p, re.compile(p["re"], re.I)) for p in SLOP_PHRASES]

_EMOJI = re.compile("[\U0001f300-\U0001faff\u2600-\u27bf\U0001f000-\U0001f2ff]")
_CONTRACTION = re.compile(r"\b\w+'(?:s|re|ll|ve|d|t|m)\b", re.I)


def banned_phrases_text():
    """Human-readable list of the catalog for the writing rules (prompts.VOICE_RULES)."""
    return "\n".join(f"  - {p['examples']} ({p['why']})" for p in SLOP_PHRASES)


def _sentences(text):
    return [s.strip() for s in re.split(r"(?<=[.!?])\s+", text or "") if s.strip()]


def _texts(data):
    """(label, kind, text) for every viewer-facing text."""
    out = [
        ("title", "text", data.get("title") or ""),
        ("description", "text", data.get("description") or ""),
        ("thumbnail", "text", " ".join(data.get("thumbnail_hook") or [])),
    ]
    for i, s in enumerate(data.get("scenes") or [], 1):
        out.append((f"scene {i}", "hook" if i == 1 else "text", s.get("narration") or ""))
    if data.get("outro"):
        out.append(("outro", "outro", data["outro"].get("narration") or ""))
    return out


def slop_findings(data):
    """All AI-slop findings for a scenario: list of (severity, where, message)."""
    found = []
    texts = _texts(data)
    english = not data.get("language")
    for label, kind, text in texts:
        for p, rx in _PHRASE_RE if english else ():
            if p["where"] == "outro" and kind != "outro":
                continue
            if p["where"] == "hook" and kind != "hook":
                continue
            m = rx.search(text)
            if m:
                found.append((p["severity"], label, f'"{m.group(0).strip()}" - {p["why"]}'))
        if _EMOJI.search(text):
            found.append(("block", label, "emoji - reads as auto-generated"))
        if english and cliche_opener(text) and kind == "hook":
            found.append(
                (
                    "block",
                    label,
                    'cliche opener ("Most people...", "Did you know...") - '
                    "start with a concrete action, object or observation",
                )
            )
        if kind == "hook" and "?" in text:
            found.append(
                (
                    "warn",
                    label,
                    "rhetorical-question hook - a statement or a visible "
                    "problem usually lands better",
                )
            )

    narration = " ".join((s.get("narration") or "") for s in data.get("scenes") or [])
    sents = _sentences(narration)
    lengths = [len(s.split()) for s in sents]
    # staccato: 3+ very short sentences in a row ("Soak it. Flip it. Done.")
    # Turkish and Russian say in two words what takes four in English.
    short = 4 if english else 2
    run = best = 0
    for n in lengths:
        run = run + 1 if n <= short else 0
        best = max(best, run)
    if best >= 3:
        found.append(
            (
                "block",
                "narration",
                f"{best} very short sentences in a row - the "
                '"Do X. Do Y. Done." staccato is the #1 AI-narrator tell; merge some',
            )
        )
    if english and len(narration.split()) >= 40 and not _CONTRACTION.search(narration):
        found.append(
            (
                "warn",
                "narration",
                "no contractions anywhere (you'll, it's, don't) - sounds read, not spoken",
            )
        )
    if len(lengths) >= 6 and statistics.pstdev(lengths) < 2.0:
        found.append(
            (
                "warn",
                "narration",
                f"every sentence is about {round(statistics.mean(lengths))} "
                "words long - vary the rhythm",
            )
        )
    firsts = [(s.get("narration") or "").split()[:1] for s in data.get("scenes") or []]
    firsts = [f[0].lower().strip(",.") for f in firsts if f]
    for w in set(firsts):
        if firsts.count(w) >= 3:
            found.append(
                (
                    "warn",
                    "narration",
                    f'{firsts.count(w)} scenes start with "{w}" - vary the openings',
                )
            )
    allt = " ".join(t for _, _, t in texts)
    if allt.count("!") > 1:
        found.append(
            (
                "block",
                "text",
                f"{allt.count('!')} exclamation marks - calm, confident voice; at most one",
            )
        )
    if narration.count("—") + narration.count(" - ") > 2:
        found.append(("warn", "narration", "em-dash chains - a typical LLM rhythm; use full stops"))
    if len(data.get("hashtags") or []) > 6 or len(data.get("title_hashtags") or []) > 3:
        found.append(
            ("warn", "hashtags", "hashtag spam - at most 6 in the description, 3 in the title")
        )
    if re.search(r"\b[A-Z]{4,}\b", data.get("title") or ""):
        found.append(("warn", "title", "ALL-CAPS word in the title - clickbait look"))
    return found
