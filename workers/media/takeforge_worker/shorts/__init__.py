"""The Shorts media pipeline, moved into Takeforge from the legacy ``shorts`` checkout (M3,
TF-00096).

**Owns:** voice (Kokoro), subtitles (from the narration's own word times), clip fitting, outro, mux, thumbnails and the job
files, as the legacy pipeline did; the bridge (``shorts_bridge``) is its only caller.
**Never:** reads its code from the legacy folder: that folder now only supplies data (settings,
fonts, music, voices, output) through ``TAKEFORGE_SHORTS_ROOT`` and, until the setup wizard,
the Python environment with the media libraries.
"""
