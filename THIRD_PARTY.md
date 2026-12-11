# Third-party components

Every component must allow commercial use. Add a row in the same PR that introduces it.

| Component | Used for | Licence | Shipped how |
|---|---|---|---|
| Tauri 2 | desktop shell | MIT / Apache-2.0 | compiled in |
| tauri-plugin-dialog, @tauri-apps/plugin-dialog | native folder/file pickers | MIT / Apache-2.0 | compiled in |
| Svelte 5, Vite | UI | MIT | compiled in |
| serde, tokio, thiserror, async-trait | Rust core | MIT / Apache-2.0 | compiled in |
| Kokoro-82M (planned, M2) | TTS | Apache-2.0 | fetched on first use |
| Whisper large-v3-turbo (planned, M2) | STT | MIT | fetched on first use |
| FFmpeg LGPL build + libass (planned, M2) | media assembly | LGPL-2.1 / ISC | fetched on first use |
