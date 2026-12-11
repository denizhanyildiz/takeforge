# On-demand Python media worker

Status: Accepted (2026-12-11)

## Context
TTS (Kokoro), STT (Whisper) and the existing shorts assembly code are Python. Keeping Python resident would waste ~300 MB+.

## Decision
Media work runs in a Python worker spawned per job over JSON-RPC 2.0 on stdio; it exits after an idle timeout. The Python runtime is fetched on first media use, not bundled.

## Consequences
Reuses proven code; zero RAM when idle. Cost: first media run downloads the runtime.
