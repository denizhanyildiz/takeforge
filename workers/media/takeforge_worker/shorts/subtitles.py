"""Subtitles (mlx-whisper -> ASS). Word-timed, Poppins Bold, golden spoken-word highlight."""

import re

from .config import CFG, H, W
from .console import log


def ass_time(t):
    cs = int(round(t * 100))
    return f"{cs // 360000}:{cs // 6000 % 60:02d}:{cs // 100 % 60:02d}.{cs % 100:02d}"


def ass_color(hex_str, alpha="00"):
    # #RRGGBB -> ASS &HAABBGGRR
    h = hex_str.lstrip("#")
    return f"&H{alpha}{h[4:6]}{h[2:4]}{h[0:2]}".upper()


def make_subs(job):
    log("Extracting subtitles (Whisper)...")
    import mlx_whisper

    res = mlx_whisper.transcribe(
        str(job / "narration.wav"),
        path_or_hf_repo=CFG["whisper_model"],
        word_timestamps=True,
        language="en",
    )
    words = [
        (w["start"], w["end"], w["word"].strip())
        for seg in res.get("segments", [])
        for w in seg.get("words", [])
        if w["word"].strip()
    ]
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
    font = a.get("font", "Poppins")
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
        return re.sub(r"[.,!?;:]+$", "", s).upper()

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
