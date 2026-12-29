"""Muxing: video_raw + narration (+ background music, ducking) -> subtitled, -14 LUFS video.mp4."""

from .config import CFG, ENC, FONTS, ROOT, SR
from .console import log
from .ffmpeg_utils import dur, ffmpeg, filter_path


def mux(job):
    """Write video.mp4. False when the subtitles could not be burned in (the video has none)."""
    log("Muxing video (FFmpeg)...")
    # loudnorm works at 192 kHz; without the resample the AAC track would be 96 kHz and overshoot the peak.
    norm = f"loudnorm=I={CFG.get('target_lufs', -14)}:TP=-1.5:LRA=11,aresample=48000"
    sub = f"ass=subtitles.ass:fontsdir={filter_path(FONTS)}"
    music = CFG.get("music_file")
    music_path = (ROOT / music) if music else None

    if music_path and music_path.exists():
        vol = CFG.get("music_level", 0.16)
        fo = max(0.0, dur(job / "narration.wav") - 1.2)
        # Music under the speech (ducking: sidechaincompress), then both normalized to -14 LUFS.
        # The voice is used twice (ducking key + mix) -> split it in two with asplit.
        achain = (
            f"[1:a]aformat=sample_rates={SR}:channel_layouts=mono,asplit=2[voc1][voc2];"
            f"[2:a]aformat=sample_rates={SR}:channel_layouts=mono,volume={vol},"
            f"afade=t=in:st=0:d=0.6,afade=t=out:st={fo:.2f}:d=1.2[mus];"
            f"[mus][voc1]sidechaincompress=threshold=0.03:ratio=8:attack=5:release=250[duck];"
            f"[voc2][duck]amix=inputs=2:duration=first:normalize=0[mx];"
            f"[mx]{norm}[aout]"
        )

        def run(vfilter):
            fc = f"[0:v]{vfilter}[v];{achain}" if vfilter else achain
            ffmpeg(
                [
                    "-i",
                    "video_raw.mp4",
                    "-i",
                    "narration.wav",
                    "-stream_loop",
                    "-1",  # a short piece repeats; the voice ends the mix
                    "-i",
                    str(music_path),
                    "-filter_complex",
                    fc,
                    "-map",
                    "[v]" if vfilter else "0:v",
                    "-map",
                    "[aout]",
                    *ENC,
                    "-c:a",
                    "aac",
                    "-b:a",
                    "192k",
                    "-shortest",
                    "video.mp4",
                ],
                cwd=job,
            )
    else:
        af = ["-af", norm]

        def run(vfilter):
            vf = ["-vf", vfilter] if vfilter else []
            ffmpeg(
                [
                    "-i",
                    "video_raw.mp4",
                    "-i",
                    "narration.wav",
                    *vf,
                    *ENC,
                    "-c:a",
                    "aac",
                    "-b:a",
                    "192k",
                    *af,
                    "-shortest",
                    "video.mp4",
                ],
                cwd=job,
            )

    try:
        run(sub)
    except RuntimeError as e:
        log("Could not burn in subtitles; continuing without them.")
        print(str(e)[:400])
        run(None)
        return False
    return True
