# Progress log

Append-only. Newest entry at the bottom. One entry per state change of a TF item
(started, in review, merged (waiting for the tester), released, failed; `in dev`/`in sandbox` before ADR-0010). Times are local (Europe/Istanbul, +03).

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
- 2026-12-12 07:40 | TF-00008 | in dev | #20 | Quality report + cast approval screens (shorts.save_cast); next: test dev, promote with TF-00009.
- 2026-12-12 08:30 | TF-00008 | released | #20 → #21 → #22 | Tester (fresh subagent) passed all checks incl. legacy integration; notes 3–4 fixed in TF-00010, 1–2 queued in BACKLOG.
- 2026-12-12 08:30 | TF-00009 | released | #19 → #21 → #22 | Docs only.
- 2026-12-12 09:00 | TF-00010 | in dev | (this PR) | Hardening list 1–9 + TF-00008 notes 3–4; next: test dev, promote to sandbox, tester → release. Then TF-00011.
- 2026-12-12 12:00 | TF-00012 | in dev | (this PR) | ADR-0008 chat-first studio + personal CLI sessions; backlog re-planned (Studio TF-00013–00017 before the rest of M1). Next: design prototype for user approval, then TF-00013.
- 2026-12-12 15:30 | TF-00013 | in dev | (this PR) | UI moved to React 19 + Tailwind v4 + PanelUI web (ADR-0009); screens ported 1:1; next: test dev, promote with TF-00012 to sandbox, tester → release.
- 2026-12-12 16:00 | TF-00024 | in dev | (this PR) | Docs: next free TF number was wrong (TF-00018 is assigned); now TF-00025. Note: local builds need Node 22 (.nvmrc) — Node 20 skips rolldown's native binding.
- 2026-12-12 16:30 | TF-00025 | in dev | (this PR) | User chose logo A (Damga); final mark in `apps/desktop/brand/`, app icon set regenerated with `tauri icon`.
- 2026-12-12 17:30 | TF-00012 | released | #26 → #29 → #33 | Docs only.
- 2026-12-12 17:30 | TF-00013 | released | #27 → #29 → #33 | Tester (fresh subagent) passed full suite, diff review, Vite smoke + mocked-IPC walk, tauri dev launch; notes 3–7 queued in BACKLOG.
- 2026-12-12 17:30 | TF-00024 | released | #28 → #29 → #33 | Docs only.
- 2026-12-12 17:30 | TF-00025 | released | #30 → #31 → #33 | Icon set verified.
- 2026-12-12 17:30 | TF-00026 | in dev | (this PR) | Docs: release record + tester notes; next free TF-00027.
- 2026-12-12 17:30 | TF-00027 | in dev | (this PR) | CI: macOS jobs were cancelled (macos-14 runner unsupported) → macos-latest, and macOS now runs only for PRs/pushes to release or main (or a manual run) to save Actions minutes; added workflow_dispatch. ci.yml had produced no run before 2026-12-12 ~07:00 UTC; Actions works now (probe verified).
- 2026-12-12 21:30 | TF-00014 | in dev | (this PR) | Studio shell (conversation + stage with progress), library grid with covers and built-in player, Settings → Video engine with details hidden; tester notes 3/6/7 fixed. Prototype approved by the user.
- 2026-12-12 22:30 | TF-00026 | released | #34 → #36 → #39 | Docs only.
- 2026-12-12 22:30 | TF-00027 | released | #35 → #36 → #39 | First run with macOS jobs (macos-latest) on the release PR: Rust and Python worker green on macOS and Windows.
- 2026-12-12 22:30 | TF-00014 | released | #37 → #38 → #39 | Tester (fresh subagent) passed: full suite, diff review, JSON-RPC writing walk on a temp pipeline copy (create → scenario → check → cast; step inference scenario → quality → narration), mocked-IPC UI walk incl. player and the full write flow. tauri dev skipped (pipeline.json not isolatable). Notes 9–14 queued in BACKLOG.
- 2026-12-12 22:30 | TF-00028 | in dev | (this PR) | Docs: release record + tester notes; next free TF-00029.
- 2026-12-12 23:30 | TF-00029 | in review | (this PR) | Git flow shortened (ADR-0010): only `release` and `main`; TF PRs go straight into release, one tester pass after the merge. `dev`/`sandbox` deleted after this merge. Roadmap: TF-00015 gains model switching and bycoda ideas, new TF-00030 composer tools, TF-00016 bycoda permission model.
- 2026-12-13 01:30 | TF-00011 | in review | (this PR) | Voice stage: narration + brief from the app with progress, cancel, waveform timeline and per-scene playback; tester notes 1–2 (cast form) fixed. M1 prototype (Voice, Clips, Video) approved by the user.
- 2026-12-13 02:00 | TF-00011 | released | #42 | Tester (fresh subagent) passed on bd9dd1e: full suite, diff review, real pipeline on job copies (prepare 15 s, gates refuse unapproved cast, no Finder, edge cases), cancel kill/restart, `~/Documents/shorts` unchanged (804 entries compared). Notes 16–22.
- 2026-12-13 02:45 | TF-00031 | in review | (this PR) | Tester notes 16–22 of TF-00011: plain errors for damaged timing/truncated WAV, cancel targets only long jobs, failures survive leaving the screen, stale by words, confirm before re-recording over clips.
- 2026-12-13 03:15 | TF-00031 | failed | #43 | Tester (fresh subagent) on 6a8696a: suite green, notes 16–22 verified, but issue #44 (stale right after recording an uncleaned scenario). Notes 23–28.
- 2026-12-13 03:40 | TF-00032 | in review | (this PR) | Fixes #44 and notes 23, 26–28 (25 queued for TF-00019/20, 24 accepted).
- 2026-12-12 17:06 | TF-00032 | released | #45 | Tester (fresh subagent) passed on afffdcd: full suite (Rust 28, desktop tsc+vite, Python worker 57 incl. legacy), diff review, #44 and notes 23, 26–28 verified.
- 2026-12-12 17:06 | TF-00033 | released | (this PR) | Docs: record TF-00032 release; next free TF-00034.
- 2026-12-12 17:11 | TF-00018 | in review | (this PR) | Clip cards stage (shorts.clips, open_gemini, Clips UI with copy fallback and new-chat reminder); worker clip_segments/add_clip prep for TF-00019.
- 2026-12-14 18:40 | TF-00018 | failed | #47 | Tester (fresh subagent) on de34c35: suite green, real pipeline (8 cards, prompts = BRIEF.md 8/8, 8-shot split, imports), but issue #48 (non-video import loses the scene's clip). Notes 35–40.
- 2026-12-14 18:55 | TF-00034 | in review | (this PR) | Fixes #48 and notes 35–38 (39 accepted, 40 for TF-00019).
- 2026-12-14 19:30 | TF-00034 | failed | #49 | Tester (fresh subagent) on 5e1c785: #48 fixed (FFmpeg failures restore the clip, 5 cases), notes 35–38 verified, but issue #50 (put-back deletes the clip when the legacy step refused untouched). Notes 41–43.
- 2026-12-14 19:50 | TF-00035 | in review | (this PR) | Fixes #50 and notes 41–42 (43 for TF-00019).
- 2026-12-14 20:30 | TF-00035 | released | #51 | Tester (fresh subagent) passed on d55e779: suite green, #50 and #48 cases on the real pipeline (inode-level checks), restore edge cases, notes 41–42. Notes 44–49. TF-00018's Clips stage is released with it.
- 2026-12-14 21:10 | TF-00019 | in review | (this PR) | Clip import: drag & drop / Choose file, shot picker for merged Gemini videos, short-clip warning; notes 25, 40, 43, 47–49.
- 2026-12-14 22:00 | TF-00019 | failed | #52 | Tester (fresh subagent) on a9dac92: suite green, real pipeline imports fine, UI reviewed, but issue #53 (Cancel left FFmpeg running; clip replaced anyway). Notes 50–55.
- 2026-12-14 22:40 | TF-00036 | in review | (this PR) | Fixes #53 (kill the worker's process tree; import journal restores a killed import) and notes 50–52, 54–55.
- 2026-12-15 00:10 | TF-00036 | failed | #54 | Tester (fresh subagent) on 0528730: #53 fixed through the real Rust Worker (no FFmpeg left, exact restore up to 1700 ms), but issue #55 (Cancel in the last ~40 ms reported 'as it was' while the import stayed). Notes 56–61.
- 2026-12-15 00:45 | TF-00037 | in review | (this PR) | Fixes #55 (journal removed last; UI re-checks the scene after Cancel) and notes 56–61.
- 2026-12-15 01:30 | TF-00037 | released | #56 | Tester (fresh subagent) passed on eafa469: 124 cancels through the real Rust Worker across the end of an import — every Cancelled run restored byte-identical, every Ok kept; notes 56–61. Notes 62–66. TF-00019 (clip import) is released with TF-00036/37.
- 2026-12-15 02:30 | TF-00020 | in review | (this PR) | Video stage: step-by-step build in the worker (real pipeline on a knife copy: 8 scenes in 23 s, 1080x1920 h264+aac, 36.4 s), Cancel keeps the previous video, built-in player and thumbnails.
- 2026-12-14 21:00 | TF-00020 | released | #57 | Tester (fresh subagent) passed on f886033: build byte-identical to the legacy assemble (video_raw, subtitles, upload text); kills at every step through the real Rust Worker restored the previous video; notes 67–73.
- 2026-12-14 21:10 | TF-00021 | in review | (this PR) | Upload panel on the Video stage (copy title/description/hashtags, thumbnails, Open YouTube Studio, mark as published with an optional YouTube link; library badge); fixes notes 67, 70, 71, 72.
- 2026-12-14 22:00 | TF-00021 | merged, untested | #58 | Upload panel merged on release (9b0648b) with local checks and CI green; no tester run. Decision by the user: independent tester agents are paused (token cost) until development reaches a milestone; they start the testing phase. Items TF-00021 (and fixes for notes 67/70/71/72) wait for it.
- 2026-12-14 23:00 | TF-00039 | in review | (this PR) | Fixes tester notes 62, 63 (mitigated), 65, 66, 68, 69, 73; 64 stays accepted. Not tested by a tester agent (paused by the user's decision).
- 2026-12-14 23:30 | TF-00023 | partly accepted | (this PR) | The user opened the app (`tauri dev`, engine folder set in Settings), opened a copy of the milk-frothing job in the library, played the video on the Video stage and said it worked ("hepsini yaptım, videoyu gördüm, tamam"). Not yet walked in the app: scenario paste, cast, voice, clip drag-drop, since Gemini made 2 of the 4 plug clips (files in ~/Documents/takeforge-m1-kabul/). No problems reported.
- 2026-12-15 00:10 | TF-00041 | in review | (this PR) | AGENTS.md rule 2 rewritten to describe the CLI route as bycoda does it (own CLI, own sign-in, status only) instead of a blanket ban sentence. Checked in ~/Documents/bycoda (read only): `host/providers/provider-auth.ts` runs `claude auth status --json` / `codex login status` and returns only signedIn/signedOut/unknown.
- 2026-12-14 22:20 | TF-00015 | in review | (this PR) | Conversation column talks to the user's own Claude Code / Codex (chat only, no tools): switch-on, install/sign-in buttons, streaming, Stop, queue, model menu, history per video. Prototype approved by the user (boards Chat / ChatStates). Checked with a real Claude (two turns, resume); UI checked by headless screenshots with a mocked backend. Not exercised: sign-in, installers, Codex (not installed here), the real app window. No tester agent (paused).
- 2026-12-14 23:00 | TF-00042 | in review | (this PR) | Gemini via Antigravity CLI added to the conversation. Verified live: sign-in status, model list, deny rules refuse command and file write. Not verified: a successful answer and resume (quota exhausted, resets in ~25 h); the parser follows the official headless docs.
- 2026-12-14 23:50 | TF-00016 | in review | (this PR) | Takeforge MCP server: the CLI starts `takeforge-desktop --mcp-bridge`, which pipes to a per-turn loopback server in the app (one-time token). 14 tools over the existing commands; read-only free, changes asked once per conversation, cast approval every time. Claude Code only (Codex, Gemini: TF-00043). Verified: real Claude listed and called tools through the built bridge (fake tool results); card checked with a mocked backend. Not exercised in the real window against the real pipeline. Also: `npm run dev` at the repository root. No tester agent (paused).
- 2026-12-15 00:10 | TF-00044 | in review | (this PR) | `ask_user`: a question card with choice buttons; a typed message answers it too. Claude Code only. User asked for it after Haiku listed choices as text. No tester agent (paused).
- 2026-12-16 | TF-00017 | in review | (this PR) | Conversation cards (user chose: card in the chat, detail on the stage): each step the model takes (create, scenario, check, cast, narration, clip, build) is a card with an Open button that shows that step on the stage. Sketch approved by the user in chat. Checks green; not exercised in the real window. No tester agent (paused).
- 2026-12-16 | TF-00017 | merged, untested | #67 | Conversation cards merged on release (3aa5aac), CI green; no tester run.
- 2026-12-16 | TF-00022 | in review | (this PR) | Local model route: Ollama / LM Studio found on 127.0.0.1 (11434, 1234), their models in the picker, answers with the app's tools (same permission questions as Claude Code), no streaming. Hand-written localhost HTTP, no new dependency. Unit-tested (HTTP parsing, tool calls, tool format). Not verified live: no local server on this computer. No tester agent (paused).
- 2026-12-16 | TF-00022 | merged, untested | #68 | Local model route merged on release (c5b25f3), CI green; not tried against a real local server; no tester run.
- 2026-12-16 | TF-00030 | in review (first slice) | (this PR) | Writing helper: select text in the message box → right-click → Fix spelling / Make clearer; the change shows as a word diff and applies only on Accept. Small model chosen in Settings (Claude Haiku via Claude Code, or a local model). Slice chosen by the user; `/` commands and saved templates are still open. Checked live: real Claude Haiku fixes a Turkish sentence with the same flags; UI not exercised in the real window. No tester agent (paused).
- 2026-12-16 | TF-00030 | merged, untested | #69 | Writing helper merged on release (8cd7e5e), CI green; no tester run.
- 2026-12-16 | TF-00030 | in review (rest) | (this PR) | `/` menu in the message box (built-in commands /new-video /scenario /check /cast /voice /build, and saved templates; they only fill the box), templates saved from the right-click menu or added/deleted in Settings. Checks green (tsc, build); not exercised in the real window, no UI test runner in the repo. No tester agent (paused).
- 2026-12-16 | TF-00030 | merged, untested | #70 | `/` menu and templates merged on release (4db3bc5), CI green; no tester run.
- 2026-12-16 | TF-00043 | in review | (this PR) | App tools for Gemini (plugin folder in Takeforge's own workspace; only the app's tools allowed, commands / reads / writes / web denied; 3600 s tool timeout) and Codex (per-turn `-c` overrides). Gemini verified live: real `agy` created and checked a video through the built bridge (stand-in tool results; the real window and permission cards not exercised). Codex: NOT run (not installed here), settings taken from its docs. No tester agent (paused).

