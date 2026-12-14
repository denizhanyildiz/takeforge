# Takeforge

AI-native desktop studio for producing short-form social video — YouTube Shorts first.
macOS (Apple Silicon) and Windows. Tauri 2 + Rust core, React + PanelUI UI, on-demand Python media worker.

> Status: **M0 — scaffold.** Design: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) ·
> Agents & contributors: [AGENTS.md](AGENTS.md) · Branches: [docs/GIT_WORKFLOW.md](docs/GIT_WORKFLOW.md) ·
> Performance rules: [docs/PERFORMANCE.md](docs/PERFORMANCE.md) ·
> Shorts flow (no terminal): [docs/UX_SHORTS_FLOW.md](docs/UX_SHORTS_FLOW.md) ·
> Backlog: [docs/BACKLOG.md](docs/BACKLOG.md) · Progress: [docs/PROGRESS.md](docs/PROGRESS.md)

## Prerequisites
| Tool | Version | Install |
|---|---|---|
| Rust | stable (see `rust-toolchain.toml`) | https://rustup.rs |
| Node.js | ≥ 22.12 (see `.nvmrc`) | `nvm install` |
| Python | 3.12 | python.org or Homebrew |
| Windows only | WebView2 + MSVC build tools | see Tauri prerequisites |

## Develop
```bash
npm --prefix apps/desktop ci
npm run dev                                   # opens the app with hot reload
```
```bash
cd workers/media && python3.12 -m venv .venv && .venv/bin/pip install -e ".[dev]" && .venv/bin/pytest -q
```

## Layout
```
apps/desktop/     Tauri shell (src-tauri/) + React UI (src/, PanelUI components)
crates/           core · providers · mcp-host · packs · store
workers/media/    Python JSON-RPC worker (TTS, STT, FFmpeg)
packs/            product knowledge as data (rules, schemas, risk guards)
docs/             architecture, workflow, performance, ADRs
```
