# Progress log

Append-only. Newest entry at the bottom. One entry per state change of a TF item
(started, in dev, in sandbox, released, failed). Times are local (Europe/Istanbul, +03).

Format: `YYYY-MM-DD HH:MM | TF-NNNNN | status | PRs | note / next`

## Log

- 2026-12-11 | M0 scaffold | released | tag v0.0.1 | Tauri/Rust/Svelte skeleton, worker, CI.
- 2026-12-11 | (pre-TF) | released | #1 | No-terminal Shorts flow made a product rule (ADR-0006).
- 2026-12-11 | TF-00001 | released | #2 → #3 → #4 | Agent-driven TF branch flow (ADR-0007).
- 2026-12-11 | TF-00002 | released | #5 → #6 → #8 | Worker bridge to the legacy shorts pipeline.
- 2026-12-11 | TF-00003 | released | #7 → #10 → #12 | Workflow doc fixes; incident: auto-delete removed dev/sandbox once (restored, setting off).
- 2026-12-11 | TF-00004 | released | #9 → #10 → #12 | Settings → Pipeline screen + Rust worker supervisor.
- 2026-12-11 | TF-00005 | released | #11 → #14 → #15 | Repo moved to ~/Documents/myApplications/takeforge; doc path fixed.
- 2026-12-11 | TF-00006 | released | #13 → #14 → #15 | Videos (jobs) list home screen.
- 2026-12-11 | TF-00007 | released | #16 → #17 → #18 | Topic + Scenario hand-off screens.
- 2026-12-11 23:50 | TF-00008 | in development | — | Quality report + cast approval screens; developer session "TF-00006 dev" working on branch TF-00008.
- 2026-12-11 23:50 | TF-00009 | in dev | (this PR) | BACKLOG, PROGRESS and the autopilot section in AGENTS.md; rides to sandbox with TF-00008's promotion.
- 2026-12-11 23:50 | TF-00010 | planned | — | Hardening from tester notes (list in BACKLOG.md). Next after TF-00008.
- 2026-12-12 07:40 | TF-00008 | in dev | (this PR) | Quality report + cast approval screens (shorts.save_cast); next: test dev, promote with TF-00009.
