"""The language of a video (TF-00183).

**Owns:** reading ``language.json`` (the pack's record, written by the app when the video is not in
English) and what depends on it: the font, upper case, and the Supertonic 3 voice with its word
times.
**Invariant:** no file, or a damaged one, means English: everything is as it was before languages.
Supertonic runs on this computer (onnxruntime); its model (about 400 MB) is fetched the first time.
"""

import json
import re
import shutil
from pathlib import Path

from .config import FONTS, SR

LANGUAGE_FILE = "language.json"
OWN_FONTS = Path(__file__).resolve().parents[1] / "fonts"
#: Letters one word costs more for the short stop before the next one; after a comma it is longer.
WORD_GAP, PART_GAP = 1, 5


class VoiceError(RuntimeError):
    """The voice of this language cannot be used; the message says what to do."""


def job_language(job):
    """The language record of the video in ``job``; {} for English."""
    try:
        record = json.loads((job / LANGUAGE_FILE).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    usable = isinstance(record, dict) and all(isinstance(v, str) for v in record.values())
    return record if usable and record.get("id") else {}


def narrator(voice):
    """The Supertonic voice for the chosen Kokoro one: a woman or a man, as its name says."""
    return "M1" if voice[1:2] == "m" else "F1"


def upper(text, lang):
    """Upper case as the language writes it: Turkish keeps the dot of its i."""
    if lang.get("id") == "tr":
        text = text.replace("i", "İ")
    return text.upper()


def font_name(lang, usual):
    """The font family for the language's letters, put next to the engine's own when missing."""
    name = lang.get("font")
    if not name:
        return usual
    target = FONTS / f"{name}-Bold.ttf"
    if not target.is_file():
        shutil.copyfile(OWN_FONTS / target.name, target)
    return name


def timed_words(sentence, length):
    """[start_s, end_s, word] inside one spoken sentence, shared out by the letters of each word.
    shortcut: the voice gives no word times, so a word can be off by a few tenths of a second;
    use an aligner if the highlight is seen to lag."""
    words = [w for w in sentence.split() if any(c.isalnum() for c in w)]
    cost = [len(w) + (PART_GAP if w[-1] in ",;:—" else WORD_GAP) for w in words]
    step, at, out = length / max(sum(cost), 1), 0.0, []
    for word, c in zip(words, cost, strict=True):
        out.append([at, at + c * step, word])
        at += c * step
    return out


def resample(a, rate):
    """``a`` at the video's sample rate (cut in the frequency domain, so nothing folds back)."""
    import numpy as np

    n = round(len(a) * SR / rate)
    return np.fft.irfft(np.fft.rfft(a)[: n // 2 + 1], n).astype(np.float32) * (n / len(a))


def supertonic(lang, voice, speed):
    """A function that reads a text aloud: text -> [(audio at SR, its timed words), ...]."""
    try:
        import numpy as np
        from supertonic import TTS
    except ImportError as exc:
        raise VoiceError(
            f"The {lang['name']} voice is not installed yet. Open Settings → Video engine and press "
            "Update under Media tools, then try again."
        ) from exc
    try:
        tts = TTS(auto_download=True)
        style = tts.get_voice_style(voice_name=voice)
    except (RuntimeError, OSError, ValueError) as exc:
        raise VoiceError(
            f"The {lang['name']} voice could not be loaded. It is fetched from the internet the "
            "first time (about 400 MB): check the connection and the free disk space, then try "
            "again."
        ) from exc

    def read(text):
        out = []
        for sentence in re.split(r"(?<=[.!?…])\s+", text.strip()):
            if not any(c.isalnum() for c in sentence):
                continue
            try:
                wav, _ = tts.synthesize(
                    sentence, voice_style=style, lang=lang["id"], speed=1.05 * speed
                )
            except ValueError as exc:
                raise VoiceError(
                    f"The voice cannot read this line: “{sentence}”. Take out unusual signs in "
                    "the script, then try again."
                ) from exc
            audio = resample(np.asarray(wav, dtype=np.float32).reshape(-1), tts.sample_rate)
            out.append((audio, sentence))
        return out

    return read
