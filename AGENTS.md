# AGENTS.md — guide for AI coding agents (and humans)

Read this first. It is the single source of truth for how to work in this repository.

## What Takeforge is
An AI-native desktop studio (Tauri 2 + Rust core, React + PanelUI UI, on-demand Python media worker) that
turns a topic into a finished short-form video. Architecture: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Map
| Path | Owns | Never |
|---|---|---|
| `apps/desktop/src-tauri` | Tauri shell: windows, IPC commands, process supervision | business logic (call crates) |
| `apps/desktop/src` | React UI on PanelUI (ADR-0009) | direct network calls to providers (go through Rust); custom components where a PanelUI one exists |
| `crates/core` | recipes, job graph, scheduler, budgets, events | provider-specific code |
| `crates/providers` | `LlmProvider` trait + adapters | storing secrets, UI concerns |
| `crates/mcp-host` | MCP client manager, tool bridge, permissions | executing tools without a permission decision |
| `crates/packs` | loading/validating prompt packs, deterministic expanders | hard-coding rules that belong in `packs/` |
| `crates/store` | SQLite, cache, token ledger, keychain | blocking the async runtime |
| `workers/media` | Python JSON-RPC worker: TTS, STT, FFmpeg assembly | staying alive when idle, network calls to LLMs |
| `packs/` | product knowledge as data (rules, schemas, guards, recipes) | code |

## Non-negotiables
1. **Accuracy first** for generated how-to content; rules live in `packs/` and are enforced by code.
2. **Provider terms:** API keys (BYOK), local OpenAI-compatible servers, the manual hand-off, or —
   in personal builds only — the user's own unmodified, signed-in `claude`/`codex`/`agy` CLI (ADR-0008).
   The CLI route works as in bycoda: Takeforge starts the user's own `claude`/`codex`/`agy`, sign-in is the
   CLI's own, and Takeforge asks it whether it is signed in and, for the usage screen, to print its own
   `/usage` meters (label, percent, reset time are kept; ADR-0012) — never its credentials or any other
   output. See ARCHITECTURE §4.
3. **Performance:** follow [docs/PERFORMANCE.md](docs/PERFORMANCE.md). Never keep memory or a process
   you are not using.
4. **Licensing:** every dependency, model, font, voice or binary must allow commercial use; record it
   in `THIRD_PARTY.md` in the same PR.
5. **No terminal for end users:** every user-facing step is a screen/button with progress and an
   actionable error (ADR-0006). Never tell a user to run a command.
6. **Secrets** go to the OS keychain via `crates/store`, never to files, logs or Git.

## Workflow
- Branches are `TF-NNNNN` (next free number), cut from `release` and squash-merged back into it;
  `release` and `main` are the only long-lived branches (ADR-0010). You are either the **developer
  agent** (implement → PR+merge into `release` → hand over) or the **tester agent** (test `release`
  → record the pass, or file a `[release]` bug that the developer fixes on a new TF branch).
  Run autonomously; ask the user only for credentials, paid services, destructive actions outside
  the repo, history rewrites or publishing to `main`. Details: [docs/GIT_WORKFLOW.md](docs/GIT_WORKFLOW.md).
- Conventional Commits, small and single-purpose.
- Before pushing, these must pass:

```bash
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
npm --prefix apps/desktop run check && npm --prefix apps/desktop run build   # tsc + vite
cd workers/media && python -m pytest -q && ruff check .
```

## UI design
- Every screen is built from **PanelUI web** components (`src/components/panelui/`, added with
  `npx shadcn@latest add @panelui/<name>`). Read `.claude/skills/panelui-web/` and the component's own
  file before using it; colours are roles (`primary`, `success`, `warning`, `info`, `destructive`).
- New screens are prototyped and approved by the user before they are coded (ADR-0008).

## Code quality
- Every module starts with a doc comment: purpose, ownership, invariants.
- Public items are documented; comments explain *why*, not *what*.
- Errors are typed (`thiserror` in Rust, explicit exceptions in Python); no `unwrap()` outside tests.
- New behaviour comes with a test. Significant decisions get an ADR in `docs/adr/`.
- Code, comments, docs and commit messages are in English.

## Autopilot run

A scheduled job may start a fresh agent session in this repository with no memory of earlier
runs. Such a run is the coordinator: it continues the TF flow from what is on disk and on GitHub.

1. **Lock.** If `.autopilot.lock` exists and its timestamp is younger than 4 hours, another run is
   active: stop. Otherwise write the current ISO timestamp and your session id into it (the file is
   git-ignored). Delete it when the run ends, including on failure.
2. **Read state:** [docs/PROGRESS.md](docs/PROGRESS.md) (last entries), [docs/BACKLOG.md](docs/BACKLOG.md),
   `git status`, `git fetch`, open PRs (`gh pr list`), remote branches (`git ls-remote --heads origin`),
   open `[release]` issues (`gh issue list --label bug`).
3. **Finish before starting.** Resolve in this order: an open `[release]` bug (fix on a new TF
   branch, then hand back to the tester) → an item merged into `release` but not yet tested (run
   the tester) → an open TF branch/PR → only then the next backlog item.
   Never work on a branch another run or session is working on.
4. **Roles stay separate.** The developer implements and merges into `release`. A *different* agent
   tests `release` and records the pass or files the bug: a separate tester session when one can be
   started, otherwise a tester subagent with a fresh context. The developer never signs off its own
   change.
5. **Record.** Append a line to PROGRESS.md for every state change, and update BACKLOG.md's next free
   TF number, in the same PR as the change (or a small `docs` TF item).
6. **Stop and ask the user only** for credentials, anything paid, destructive actions outside the
   repository, history rewrites, or publishing to `main`. Otherwise never ask.
7. **Usage limits.** If the run nears its limit, stop at a clean point (pushed branch or merged PR),
   write the state to PROGRESS.md, and remove the lock.
