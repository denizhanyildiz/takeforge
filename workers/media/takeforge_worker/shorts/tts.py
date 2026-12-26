"""Narration (Kokoro TTS). Loads from a local voices/<voice>.pt if present (offline).
Trims leading/trailing silence per scene; adds a fixed short inter-scene gap. Also keeps when each
word is spoken (words.json), which Kokoro knows exactly: the subtitles are made from it."""

import json

import numpy as np
import soundfile as sf

from .config import CFG, SR, VOICES_DIR
from .console import log
from .subtitles import WORDS_FILE, spoken_words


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


def make_voice(scenes, job):
    log("Generating narration (Kokoro)...")
    from kokoro import KPipeline

    voice = CFG["voice"]
    # Language code inferred from the voice: bm_/bf_ = British ('b'), others American ('a')
    lang = "b" if voice.startswith(("bm_", "bf_")) else "a"
    # Use a local copy if present (voices/<voice>.pt) -> no internet needed
    local = VOICES_DIR / f"{voice}.pt"
    voice_arg = str(local) if local.exists() else voice
    pipe = KPipeline(lang_code=lang, repo_id="hexgrad/Kokoro-82M")
    pad = np.zeros(int(SR * CFG.get("scene_gap_s", 0.25)), dtype=np.float32)
    parts, durs, words = [], [], []
    for s in scenes:
        chunks, spoken = [], []
        for result in pipe(s["narration"], voice=voice_arg, speed=CFG.get("speech_speed", 1.0)):
            audio = result.audio
            if audio is None:
                continue
            a = audio.detach().cpu().numpy() if hasattr(audio, "detach") else np.asarray(audio)
            at = sum(map(len, chunks)) / SR
            spoken += [[st + at, en + at, w] for st, en, w in spoken_words(result.tokens)]
            chunks.append(a.astype(np.float32).reshape(-1))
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
