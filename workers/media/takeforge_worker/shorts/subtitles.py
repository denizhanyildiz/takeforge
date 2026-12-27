"""Subtitles (script words + Kokoro's own timing -> ASS). Word-timed, Poppins Bold, golden
spoken-word highlight. No speech recognition: the words are the script's, so they are spelled as
written, and it works the same on every system."""

import json
import math
import re

from .config import CFG, H, W
from .console import log
from .language import font_name, job_language, upper

WORDS_FILE = "words.json"  # [[start_s, end_s, word], ...] over the whole narration.wav
SRT_FILE = "captions.srt"


def spoken_words(tokens):
    """Kokoro's tokens joined into the script's words, as [start_s, end_s, word].

    A word runs to the next space ("rule" + ":" is one), and is timed by its spoken parts: a "$"
    has no time of its own. What is not read aloud (a lone dash) is left out; a "+" is read."""
    words, text, times = [], "", []
    for t in [*(tokens or []), None]:
        if t is not None:
            text += t.text
            read = any(c.isalpha() for c in t.phonemes or "")
            if read and t.start_ts is not None and t.end_ts is not None:
                times += [t.start_ts, t.end_ts]
        if t is None or t.whitespace:
            if times:
                words.append([times[0], times[-1], text])
            text, times = "", []
    return words


def ass_time(t):
    cs = int(round(t * 100))
    return f"{cs // 360000}:{cs // 6000 % 60:02d}:{cs // 100 % 60:02d}.{cs % 100:02d}"


def ass_color(hex_str, alpha="00"):
    # #RRGGBB -> ASS &HAABBGGRR
    h = hex_str.lstrip("#")
    return f"&H{alpha}{h[4:6]}{h[2:4]}{h[0:2]}".upper()


def recorded_words(job):
    """The words Kokoro timed while it read them (tts.py), or [] when there is no usable record."""
    try:
        rows = json.loads((job / WORDS_FILE).read_text(encoding="utf-8"))
        words = [(float(st), float(en), str(w)) for st, en, w in rows if str(w).strip()]
    except (OSError, ValueError, TypeError, OverflowError):
        return []
    times = [t for st, en, _ in words for t in (st, en)]
    usable = all(math.isfinite(t) and t >= 0 for t in times) and times == sorted(times)
    return words if usable else []


def estimated_words(lines, durations):
    """Word times for a narration recorded before words.json existed: each scene's length shared
    out by word length. Close, not exact; making the narration again gives the exact times."""
    out, at = [], 0.0
    for line, length in zip(lines, durations, strict=True):
        words = line.split()
        spoken = max(length - CFG.get("scene_gap_s", 0.25), 0.1)
        step = spoken / max(sum(len(w) + 1 for w in words), 1)
        t = at
        for w in words:
            end = t + (len(w) + 1) * step
            out.append((t, end, w))
            t = end
        at += length
    return out


def srt(words):
    """The words as a SubRip file for YouTube's own captions: one cue per sentence part, at most
    42 characters, which players show on one line."""

    def at(t):
        ms = round(t * 1000)
        return f"{ms // 3600000:02d}:{ms // 60000 % 60:02d}:{ms // 1000 % 60:02d},{ms % 1000:03d}"

    cues, cur = [], []
    for w in words:
        if cur and len(" ".join(x[2] for x in [*cur, w])) > 42:
            cues.append(cur)
            cur = []
        cur.append(w)
        if re.search(r"[.!?]$", w[2]):
            cues.append(cur)
            cur = []
    if cur:
        cues.append(cur)
    return "".join(
        f"{i}\n{at(c[0][0])} --> {at(c[-1][1])}\n{' '.join(x[2] for x in c)}\n\n"
        for i, c in enumerate(cues, 1)
    )


def make_subs(job, lines, durations):
    """Write subtitles.ass (burned into the video) and captions.srt (to upload with it) for the
    narration: ``lines`` and ``durations`` are its scenes in order."""
    log("Making the subtitles...")
    words = recorded_words(job) or estimated_words(lines, durations)
    (job / SRT_FILE).write_text(srt(words), encoding="utf-8")
    n = CFG.get("subtitle_words", 3)
    chunks, cur = [], []
    for w in words:
        cur.append(w)
        if len(cur) >= n or re.search(r"[.,!?;:]$", w[2]):
            chunks.append(cur)
            cur = []
    if cur:
        chunks.append(cur)

    a = CFG.get("subtitles", {})
    lang = job_language(job)
    font = font_name(lang, a.get("font", "Poppins"))
    fill = ass_color(a.get("fill_color", "#FFF8F0"))  # PrimaryColour (normal word)
    outline_c = ass_color(a.get("outline_color", "#3E2723"))  # OutlineColour
    accent = ass_color(a.get("highlight_color", "#E85D04"))  # the word being spoken
    style = (
        f"Style: Default,{font},{a.get('size', 84)},{fill},&H000000FF,{outline_c},&H64000000,"
        f"-1,0,0,0,100,100,0,0,1,{a.get('outline', 6)},{a.get('shadow', 1)},"
        f"{a.get('alignment', 2)},80,80,{a.get('margin_v', 650)},1"
    )
    highlight = a.get("highlight_on", True)

    lines = [
        "[Script Info]",
        "ScriptType: v4.00+",
        f"PlayResX: {W}",
        f"PlayResY: {H}",
        "WrapStyle: 0",
        "ScaledBorderAndShadow: yes",
        "",
        "[V4+ Styles]",
        "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, "
        "Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, "
        "MarginL, MarginR, MarginV, Encoding",
        style,
        "",
        "[Events]",
        "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text",
    ]

    def clean(s):
        # Braces and backslashes are ASS commands, never text.
        return upper(re.sub(r"[.,!?;:]+$", "", re.sub(r"[{}\\]", "", s)), lang)

    pop = r"{\fscx85\fscy85\t(0,90,\fscx100\fscy100)}"
    for i, c in enumerate(chunks):
        st, en = c[0][0], c[-1][1]
        if i + 1 < len(chunks) and chunks[i + 1][0][0] - en < 0.4:
            en = chunks[i + 1][0][0]
        if highlight and len(c) > 1:
            # One line per word: the word being spoken in the accent colour, the rest in fill
            for j, w in enumerate(c):
                seg_st = w[0]
                seg_en = c[j + 1][0] if j + 1 < len(c) else en
                if seg_en <= seg_st:
                    seg_en = seg_st + 0.05
                parts = [
                    (f"{{\\c{accent}&}}{clean(x[2])}{{\\c{fill}&}}" if k == j else clean(x[2]))
                    for k, x in enumerate(c)
                ]
                prefix = pop if j == 0 else ""
                lines.append(
                    f"Dialogue: 0,{ass_time(seg_st)},{ass_time(seg_en)},Default,,0,0,0,,{prefix}{' '.join(parts)}"
                )
        else:
            text = clean(" ".join(x[2] for x in c))
            lines.append(f"Dialogue: 0,{ass_time(st)},{ass_time(en)},Default,,0,0,0,,{pop}{text}")
    (job / "subtitles.ass").write_text("\n".join(lines) + "\n", encoding="utf-8")
