"""Narration (Kokoro TTS). Loads from a local voices/<voice>.pt if present (offline).
Trims leading/trailing silence per scene; adds a fixed short inter-scene gap."""

import numpy as np
import soundfile as sf

from .config import CFG, SR, VOICES_DIR
from .console import log


def trim_silence(a, thresh=0.006, margin_s=0.05):
    # Trim near-silence at the start/end of a scene. Kokoro appends a long silence after
    # each sentence; without trimming there is ~1 s of dead air between scenes.
    idx = np.where(np.abs(a) > thresh)[0]
    if len(idx) == 0:
        return a
    m = int(margin_s * SR)
    return a[max(0, idx[0] - m) : min(len(a), idx[-1] + m + 1)]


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
    parts, durs = [], []
    for s in scenes:
        chunks = []
        for _, _, audio in pipe(
            s["narration"], voice=voice_arg, speed=CFG.get("speech_speed", 1.0)
        ):
            if audio is None:
                continue
            a = audio.detach().cpu().numpy() if hasattr(audio, "detach") else np.asarray(audio)
            chunks.append(a.astype(np.float32).reshape(-1))
        a = trim_silence(np.concatenate(chunks))  # trim leading/trailing silence
        a = np.concatenate([a, pad])  # fixed short inter-scene gap
        parts.append(a)
        durs.append(len(a) / SR)
    sf.write(job / "narration.wav", np.concatenate(parts), SR)
    return durs
