# Everything happens in the app — no terminal

Status: Accepted (2026-12-11)

## Context
The legacy shorts pipeline is driven by CLI commands (`shorts new/prepare/check/cast/brief/
add-clip/assemble`). The user's requirement for Takeforge: producing a video must never require
the terminal.

## Decision
Every pipeline step is a screen or a button with visible progress (docs/UX_SHORTS_FLOW.md).
For M1 the media worker imports the legacy `shorts` package and exposes its functions over
JSON-RPC (bridge); later milestones port the code but keep the screens. Setup and dependency
installation are an in-app wizard. Developer tooling (cargo, npm, pytest) may still use a shell;
end-user flows may not.

## Consequences
The first usable release arrives sooner (no rewrite before value). The worker must report
progress and cancellation for every long step, and every error needs a user-facing remedy.
