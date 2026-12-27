<div align="center">

<img src="apps/desktop/brand/logo.svg" width="88" alt="Takeforge logo">

# Takeforge

**Turn a topic into a finished YouTube Short, in one desktop app.**

[![Latest release](https://img.shields.io/github/v/release/denizhanyildiz/takeforge?color=FB803C&label=release)](https://github.com/denizhanyildiz/takeforge/releases/latest)

[**Download**](https://github.com/denizhanyildiz/takeforge/releases/latest) ·
[Install guide](docs/INSTALL.md) ·
[Architecture](docs/ARCHITECTURE.md)

<img src="docs/images/studio.png" width="900" alt="The Takeforge studio: recent videos on the left, the conversation in the middle, and the narration timeline with its scenes on the right">

</div>

## How it works

| Step | What happens |
|---|---|
| **1. Topic** | Type a topic or pick a suggested one. Takeforge warns you if you already made that video. |
| **2. Scenario** | A model of your choice writes the script and the scenes. You can edit everything. |
| **3. Review** | The script is checked for filler wording and for scenes that video models get wrong. |
| **4. Cast** | You approve how the people, hands and objects look before any clip is made. |
| **5. Voice** | The narration is recorded on your own computer. |
| **6. Clips** | Make each scene in Gemini from a ready prompt, or add your own video files. |
| **7. Video** | Takeforge cuts the clips, adds subtitles and music, and prepares the thumbnails and upload text. |

You upload the video yourself: Takeforge never signs in to YouTube for you.

## Download

| Computer | File on the [latest release](https://github.com/denizhanyildiz/takeforge/releases/latest) |
|---|---|
| Mac with Apple Silicon (M1 or later) | `Takeforge_<version>_aarch64.dmg` |
| Windows (64-bit) | `Takeforge_<version>_x64-setup.exe` |

- **First start:** macOS or Windows warns once, because the app has no paid code signing. The [install guide](docs/INSTALL.md) shows what to press.
- **Media tools:** the app installs them for you (about 1 GB). You never need a terminal.
- **Updates:** later versions arrive in **Settings → Updates**.
- **Intel Macs:** the app opens, but it cannot make videos there.

## Choose your model

- **Your own plan:** Claude Code, Codex or Gemini (Antigravity), signed in on your computer.
- **An API key:** Anthropic, OpenAI or Gemini. Keys are kept in your system's keychain.
- **A local model:** Ollama, LM Studio or another OpenAI-compatible server.
- **By hand:** copy the prompt into any chat and paste the answer back.

## For developers

Built with Tauri 2 and Rust, React 19 with PanelUI, and a Python media worker that runs only when it is needed.

<details>
<summary><b>Set up and run</b></summary>

You need Rust (stable), Node.js 22.12 or later and Python 3.12. On Windows, also install the
[Tauri prerequisites](https://tauri.app/start/prerequisites/).

```bash
# The app, with hot reload
npm --prefix apps/desktop ci
npm run dev
```

```bash
# The media worker's tests
cd workers/media
python3.12 -m venv .venv
.venv/bin/pip install -e ".[dev]"
.venv/bin/pytest -q
```

On Windows, use `.venv\Scripts\` instead of `.venv/bin/`.

</details>

<details>
<summary><b>Repository layout</b></summary>

| Path | What it holds |
|---|---|
| `apps/desktop/` | Tauri shell (`src-tauri/`) and React UI (`src/`) |
| `crates/` | Rust core, model providers, prompt packs and storage |
| `workers/media/` | Python worker: voice, subtitles and FFmpeg |
| `packs/` | Writing rules, schemas and checks, kept as data |
| `docs/` | Design, workflow and decision records |

</details>

**Read more:** [Contributing](CONTRIBUTING.md) · [Agent guide](AGENTS.md) · [Git workflow](docs/GIT_WORKFLOW.md) · [Performance](docs/PERFORMANCE.md) · [Backlog](docs/BACKLOG.md) · [Progress](docs/PROGRESS.md)

## License

The app is free to use, also for commercial work, and your videos are yours. You may not sell or
redistribute it, or use its code in other products: the source is here to read, not open source.

Copyright © 2026 Denizhan Yildiz. The full terms are in [LICENSE](LICENSE); parts made by others keep
[their own licenses](THIRD_PARTY.md).
