"""Narration (Kokoro TTS; Supertonic 3 for a video that is not in English, see language.py). Loads from a local voices/<voice>.pt if present (offline).
Trims leading/trailing silence per scene; adds a fixed short inter-scene gap. Also keeps when each
word is spoken (words.json), which Kokoro knows exactly: the subtitles are made from it."""

import json

import numpy as np
import soundfile as sf

from .config import CFG, SR, VOICES_DIR
from .console import log
from .language import VoiceError, narrator, supertonic, timed_words
from .subtitles import WORDS_FILE, spoken_words

SENTENCE_GAP_S = (
    0.25  # the stop between two sentences of a scene (Supertonic reads them one by one)
)


def trim_silence(a, thresh=0.006, margin_s=0.05):
    # Trim near-silence at the start/end of a scene. Kokoro appends a long silence after
    # each sentence; without trimming there is ~1 s of dead air between scenes.
    # Returns the audio and how many samples were cut from its start.
    idx = np.where(np.abs(a) > thresh)[0]
    if len(idx) == 0:
        return a, 0
    m = int(margin_s * SR)
    first = max(0, idx[0] - m)
    return a[first : min(len(a), idx[-1] + m + 1)], first


def _kokoro(voice):
    """A function that reads a text aloud: text -> [(audio, its timed words), ...]."""
    from kokoro import KPipeline

    # Language code inferred from the voice: bm_/bf_ = British ('b'), others American ('a')
    lang = "b" if voice.startswith(("bm_", "bf_")) else "a"
    # Use a local copy if present (voices/<voice>.pt) -> no internet needed
    local = VOICES_DIR / f"{voice}.pt"
    voice_arg = str(local) if local.exists() else voice
    pipe = KPipeline(lang_code=lang, repo_id="hexgrad/Kokoro-82M")

    def read(text):
        for result in pipe(text, voice=voice_arg, speed=CFG.get("speech_speed", 1.0)):
            audio = result.audio
            if audio is None:
                continue
            a = audio.detach().cpu().numpy() if hasattr(audio, "detach") else np.asarray(audio)
            yield a.astype(np.float32).reshape(-1), spoken_words(result.tokens)

    return read


def _foreign(lang, voice):
    """The same for another language: the narrator is a woman or a man like the chosen voice."""
    speak = supertonic(lang, narrator(voice), CFG.get("speech_speed", 1.0))

    def read(text):
        for audio, sentence in speak(text):
            a, _ = trim_silence(audio)
            yield (
                np.concatenate([a, np.zeros(int(SR * SENTENCE_GAP_S), dtype=np.float32)]),
                timed_words(sentence, len(a) / SR),
            )

    return read


def make_voice(scenes, job, lang=None):
    log("Generating narration...")
    read = _foreign(lang, CFG["voice"]) if lang else _kokoro(CFG["voice"])
    pad = np.zeros(int(SR * CFG.get("scene_gap_s", 0.25)), dtype=np.float32)
    parts, durs, words = [], [], []
    for i, s in enumerate(scenes, 1):
        chunks, spoken = [], []
        for a, timed in read(s["narration"]):
            at = sum(map(len, chunks)) / SR
            spoken += [[st + at, en + at, w] for st, en, w in timed]
            chunks.append(a)
        if not chunks:
            raise VoiceError(
                f"Scene {i} has no words to read aloud. Write its line on the Scenario step, then "
                "try again."
            )
        a, cut = trim_silence(np.concatenate(chunks))  # trim leading/trailing silence
        scene_at, length = sum(durs), len(a) / SR
        for st, en, w in spoken:
            st, en = (scene_at + min(max(t - cut / SR, 0.0), length) for t in (st, en))
            words.append([round(st, 3), round(en, 3), w])
        a = np.concatenate([a, pad])  # fixed short inter-scene gap
        parts.append(a)
        durs.append(len(a) / SR)
    sf.write(job / "narration.wav", np.concatenate(parts), SR)
    (job / WORDS_FILE).write_text(json.dumps(words, ensure_ascii=False), encoding="utf-8")
    return durs
