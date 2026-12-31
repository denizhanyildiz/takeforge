# Backlog

**Next free TF number: TF-00219** (TF-00015–00023 and TF-00030 are assigned below; TF-00024–00029, TF-00031–00042 used; TF-00043–00044 assigned below for fixes/records)
(Check before use: `gh pr list --state all --limit 1000 --json headRefName -q '.[].headRefName' | grep -o 'TF-[0-9]*' | sort | tail -1` — take the highest +1 if it is higher than the line above, and update this line in your PR.)

**Resume here (2026-12-31):** M1, M2, M3, M5 (free parts) and M6 are done; M4 was removed (ADR-0013). v0.1.5 (TF-00175–00177: the crash while clips play, and scenarios the accuracy check refused) is published on the user's OK and `main` points at it. v0.1.6 (TF-00178–00185) is published and `main` points at it. v0.1.7 (TF-00186–00189) is published on the user's OK and `main` points at it. v0.1.8 (TF-00190–00191) is published on the user's OK and `main` points at it. v0.1.9 (TF-00192–00193) is published on the user's OK and `main` points at it. v0.1.10 (TF-00194–00212) stayed a draft; v0.1.11 (the same and TF-00213, the fixes of a full test) is published on the user's OK and `main` points at it. The user asked to stop there; TF-00204 (the Dashboard) and TF-00206 (libraries of pictures and GIFs) were asked for on 2026-12-31 and are in v0.1.12 (TF-00217), published on the user's request, and `main` points at it; the user tried the in-app update from 0.1.9 to 0.1.11 and it worked. Open, needs the user: Google sign-in and a clip download in the Gemini window; live runs of the Codex CLI route (not installed here). TF-00093 (local video models): user undecided; TF-00074 (live API-key checks) is parked. Known limit: narration stops the worker when the media tools' path is too long for espeak (about 160 characters for `espeak-ng-data`; on a Mac a home folder path of about 40 characters or more).

Ordered; take the first item whose status in [PROGRESS.md](PROGRESS.md) is not *released*. One TF number per item.
Steps refer to [UX_SHORTS_FLOW.md](UX_SHORTS_FLOW.md); product shape and model routes to [ADR-0008](adr/0008-chat-first-studio-and-cli-sessions.md).

## Studio — chat-first redesign (ADR-0008, planned 2026-12-12) — comes first

Every UI item: prototype approved by the user first, built from PanelUI web components (ADR-0009).

| TF | Goal | Done when |
|---|---|---|
| TF-00012 | ADR-0008: chat-first studio, four model routes (personal CLI sessions), re-plan. | Docs merged; released. |
| TF-00013 | UI on React + PanelUI (ADR-0009): Svelte screens ported 1:1 to React 19 + Tailwind v4 + PanelUI web components, ember theme tokens, dark by default, NavRail shell, logo mark, PanelUI skill vendored in `.claude/skills/panelui-web/`, AGENTS.md UI rules. | All screens work as before on PanelUI; check + build green; released. |
| TF-00014 | Studio shell + library: three-area window (library / conversation / stage), library grid of all jobs with thumbnail, status, date and a built-in player for finished videos; Settings → Pipeline moved to *Advanced* with auto-detection of the legacy folder and venv. | No developer path visible on first run; past videos play in the app; released. |
| TF-00015 | CLI session route (Cargo feature `personal-cli`), the bycoda-style conversation: detect `claude` / `codex`, install and sign-in buttons (provider's own login), run headless with streamed output into the conversation, cancel, resume; **model picker in the composer, switchable mid-conversation** (Opus / Sonnet / Haiku, Codex models; shortcut Cmd+Shift+.); messages typed while the model is busy are queued; Cmd+Enter sends; past conversations listed and reopened per video; guardrail tests (no credential file access, token env vars scrubbed). | A conversation with Claude Code runs inside Takeforge with no terminal, and the model can be changed between two messages; feature off → route absent; released. In review (TF-00015); install/sign-in and the Codex path not yet exercised live. |
| TF-00042 | Gemini in the conversation through the user's own Antigravity CLI (`agy`): sign-in, account model list, streaming, resume, every acting tool denied. | A Gemini answer streams into the conversation; in review (TF-00042), no live answer yet (the account's quota was used up). |
| TF-00030 | Composer tools: select text in the message box → right-click → *Fix spelling* / *Make clearer*, done by a small fast model chosen in Settings (Claude Haiku via the CLI route, or a local Ollama / LM Studio model), shown as a diff and applied only on accept; `/` commands (`/new-video`, `/check`, …) and saved prompt templates. | Spelling fixed in place before sending, with the change visible first; `/` menu works; released. Spelling / clearer with a diff released-pending (TF-00047); `/` menu and templates in review (TF-00048). |
| TF-00016 | Takeforge MCP server (stdio) exposing the worker methods as agent tools (new job, save scenario, check, cast, prepare, add clip, assemble) behind the existing validators; wired into CLI sessions; per-tool permission prompts as in bycoda: read-only tools run without asking, other tools ask once and the answer covers that tool for the rest of the conversation; casting approval asks every time. | The agent creates a job and saves a validated scenario from the chat; the casting gate cannot be skipped; released. In review (TF-00016), Claude Code only. |
| TF-00043 | The app's tools for Codex and Gemini (Antigravity) conversations, which only talk today. | Each can create and check a video with the same permission questions; verified live. In review (TF-00043): Gemini verified live, Codex not yet run. |
| TF-00044 | The model can ask a question with 2–4 choices shown as buttons in the conversation (`ask_user`); typing answers too. | Picking a button continues the answer; in review (TF-00044), Claude Code only. |
| TF-00017 | Conversation cards: topic check, scenario, quality report and cast form re-built as cards in the conversation / stage panels (replacing the wizard screens). | A Short reaches *cast approved* purely through chat and cards; released. |

## M1 — a full Short inside the app (bridge to the legacy pipeline) — **complete 2026-12-18**

All items below are developed and merged on `release`. What is left is the testing phase (independent tester agents, paused until now) and, when the user asks, a release to `main`.

From TF-00018 on, "screen" means a card or stage panel of the studio (ADR-0008).

| TF | Goal | Done when |
|---|---|---|
| TF-00011 | Voice stage — make the narration and brief from the app (`shorts.prepare`, replayed step by step so no Finder window opens; gates reported in plain words), progress by part and elapsed time, cancel (worker killed), timeline with scenes over the waveform, per-scene playback, stale warning when the script changed afterwards (`shorts.narration`). | Prepare runs from the app with visible progress and cancel (terminate worker); audio plays; released. |
| TF-00018 | Clip cards — per-scene full Veo prompt with Copy, target length, filename, persistent "NEW Gemini chat per scene" hint, optional open-in-browser link (never automated). | All cards render from `veo_brief.json`; copy works in the app window; released. |
| TF-00019 | Clip import — drag & drop onto scene cards (or Choose file), auto-split of merged Gemini videos with a frame per shot to pick from (`shorts.clip_segments` / `shorts.add_clip`); warns when a clip is shorter than its narration. | Clips import without a terminal; missing scenes highlighted; released (TF-00019 + fixes TF-00036/37). |
| TF-00020 | Build & preview — Video stage: build `video.mp4` in the worker step by step (fit per scene, join, Whisper subtitles, mix, thumbnails, upload text) with real progress, Cancel that keeps the previous video, built-in player and thumbnails; the library opens finished jobs here. | Final `video.mp4` plays in the app; released (TF-00020). |
| TF-00021 | Upload text — title, description, hashtags with Copy buttons, both thumbnails, Open YouTube Studio, mark as published (optional YouTube link, `published.json`; the topic log is written by the build). | Upload text copyable; published flag written; in review (TF-00021). |
| TF-00022 | Local model route in the conversation: OpenAI-compatible localhost provider (Ollama / LM Studio), auto-detected, with tool calling against the Takeforge MCP tools. | A scenario can be written by a local model from the chat and saved through the same validation; released. In review (TF-00046): not yet tried against a real Ollama / LM Studio. |
| TF-00023 | M1 acceptance: produce one real Short end to end inside the app by conversation (user makes the clips in Gemini); record findings. | A Short exists that was made without a terminal; issues filed for anything that blocked. Done 2026-12-18 with findings (TF-00049): a full espresso Short was made in the app; open findings are in issue #72. The clips were shots of one Gemini montage, not one clip per scene. |

### TF-00010 hardening list (tester notes, non-blocking at the time)
1. `PipelineSettings.svelte` `chooseFolder()` does not catch a failed dialog → show the error.
2. `settings.rs` save: fsync the temp file before rename.
3. `commands.rs` save settings: update worker spec and stored settings under one critical section.
4. `worker.rs` resend-once: never resend non-idempotent methods (`shorts.new_job`, `shorts.save_*`, `shorts.add_clip`, `shorts.prepare`, `shorts.assemble`) even when no output arrived; return a retryable error instead.
5. `jobs.rs`: apply `MAX_JOBS` after skipping unreadable scenarios; accept truthy `casting_confirmed` like the legacy code; mirror the legacy "every cast item described" rule for the Narration step.
6. Worker: a corrupt `scenario.json` must give a plain message (no Python class prefix).
7. Topic screen: show "Checking…" only after the debounce pause, as documented.
8. Scenario save: warn (not block) when the pasted scenario's subject differs from the job topic.
9. `docs/GIT_WORKFLOW.md`: remove the double blank line.

All nine done in TF-00010 (item 5's "every cast item described" half closed with a reason: the app
keeps the invariant — `save_scenario` clears the approval, `save_cast` sets it only when nothing is
undescribed — and `prepare` re-checks the full legacy gate; a Rust copy of the lexicon would drift).
TF-00010 also fixed TF-00008 tester notes 3 (temp file left on a failed write) and 4 (non-string
cast answer).

### Tester notes 1–2 (cast form) — resolved in TF-00011
1. ~~A `visual_bible["hands"]` override showed two hands cards~~ — one card, showing the override.
2. ~~A bible key spelled `Setting` was saved as a second `setting` key~~ — the existing key is kept.

### Notes from the TF-00018 tester (35–40)
35. ~~Damaged scenario shapes or non-number lengths crashed the clip cards~~ — plain message;
    unusable lengths are left out (TF-00034).
36. ~~Scene/shot `true`, `2.7`, `1e999`, `0` were read loosely~~ — whole numbers of 1 or more only
    (TF-00034). TF-00019's UI sends integers.
37. ~~Each "Open Gemini" left a finished opener process until the app quit~~ — reaped (TF-00034).
38. ~~`clip_segments` made `.import/` before the narration existed, and failed if it was a file~~
    — refused / replaced (TF-00034).
39. The light Rust commands `clips` and `open_gemini` have no Rust tests (they only forward a
    call / open a fixed URL); covered by the worker tests and the tester's walk. Accepted.
40. `clip_segments` runs FFmpeg (one frame per shot, a few seconds): TF-00019 decides whether it
    takes the heavy-job permit. **TF-00019.**
- Issue #48 (a file FFmpeg refuses cost the scene its clip) — fixed in TF-00034: non-videos are
  refused before anything moves; if FFmpeg still fails, the half-written clip is removed and the
  previous clip moved back from `old_clips/`.

### Notes from the TF-00020 tester (67–73)
67. Kill between writing `.assembling.json` and setting the old video aside, or between the
    last two unlinks, lost a video. Fixed in TF-00021 (the marker says whether a video was
    moved; on success the marker goes before the previous file).
68. After a stopped rebuild, `thumbnail_*.png`, `subtitles.ass`, `youtube.txt` come from the  → Fixed in TF-00039.
    stopped build, not from the restored video. Accepted (rebuilding fixes it).
69. A failure at thumbnails/upload text discards a finished video. Accepted (safe).  → Fixed in TF-00039.
70. A missing `narration.wav` started the build. Fixed in TF-00021 ("Make the narration first").
71. The library lagged after a failed or cancelled build. Fixed in TF-00021.
72. Errors other than RuntimeError/OSError/ImportError/ValueError skipped the plain message.
    Fixed in TF-00021 (KeyError, TypeError, AttributeError too).
73. A reworded script with the same scene count is not refused by the build. Accepted (the  → Fixed in TF-00039.
    Clips stage's stale flag covers it).

### Notes from the TF-00037 tester (62–66)
62. A hand-made folder named `.importing.json` makes imports fail with the "cannot write" remedy,  → Fixed in TF-00039.
    which points the wrong way. Accepted (only by hand).
63. The "finished before Cancel" notice skips the short-clip warning. Accepted.  → Mitigated in TF-00039 (the notice says to drop the file again if it was cut off).
64. The after-Cancel re-check compares with the card loaded before the import; a clip changed
    outside the app meanwhile could read as "finished". Accepted.
65. The note-57 fallback ignores an `old_clips` entry overwritten within the same second (legacy  → Fixed in TF-00039.
    naming). Accepted.
66. Damaged-journal and kill-between-unlinks cases are verified by the tester, not by unit tests.  → Fixed in TF-00039 (tests added).
    Accepted (covered by `test_a_damaged_journal_never_blocks_the_stage` for the journal part).

### Notes from the TF-00036 tester (56–61)
56. ~~A folder named `.importing.json` blocked the stage~~ — ignored (TF-00037).
57. ~~A journal whose safety copy was deleted skipped the restore~~ — the clip moved to
    `old_clips/` is taken back (TF-00037).
58. ~~A damaged journal left `.keep-*` one call longer~~ — removed at once (TF-00037).
59. ~~Assemble could use a half-written clip of a killed import~~ — it recovers first (TF-00037).
60. ~~Misplaced comment in `spawn()`~~ (TF-00037).
61. A Cancel between the worker's reply and Rust reading it reports Cancelled for a finished
    import (microseconds). Covered in TF-00037: after Cancel the stage re-reads the scene and
    says "The import finished before Cancel" when the clip changed.
- Issue #55 (Cancel in the last ~40 ms of an import said "as it was" but the import stayed) —
  fixed in TF-00037: the journal and safety copy are removed as the import's very last step
  (its reply is built with `_clips`, which does not recover), and the UI checks the scene after
  Cancel.

### Notes from the TF-00019 tester (50–55)
50. ~~Leaving the stage during an import lost its notice, or the shot picker~~ — kept and shown on
    return (TF-00036).
51. ~~A multi-file drop while busy showed a wrong message~~ — the busy message stays (TF-00036).
52. ~~A drop outside any card said nothing~~ — asks to drop it onto a scene card (TF-00036).
53. Cancelling the shot picker leaves preview frames in the hidden `.import/` folder until the
    next import. Accepted.
54. ~~A failure message relied on effect ordering~~ — reloading no longer clears errors (TF-00036).
55. ~~The notice for a replaced clip left out its length~~ — included (TF-00036).
- Issue #53 (Cancel during an import left FFmpeg running; the clip could still be replaced) —
  fixed in TF-00036: the worker runs in its own process group (Unix) and Cancel kills the whole
  tree (`kill -KILL -pgid`; Windows `taskkill /T /F`); an import writes `.importing.json`, and
  the next call puts a killed import's scene back exactly as it was. This also resolves note 15
  (FFmpeg children on cancel) for TF-00020's assembly.

### Notes from the TF-00035 tester (44–49)
44. A symlinked clip comes back as a regular file after a failed import (same bytes). Accepted.
45. A dangling symlink at a scene without a clip is removed by a failed import. Accepted.
46. The legacy rename overwrites an old clip named for the same second. Accepted (needs two
    imports of one scene within a second).
47. ~~A 4300+ digit number gave a raw error~~ — refused plainly (TF-00019).
48. ~~A folder where the safety copy cannot be made gave a raw OSError~~ — plain message (TF-00019).
49. ~~A failed import left an empty `old_clips/`~~ — removed (TF-00019). The shot picker only
    offers shots that exist, so "no such shot" is no longer reachable from the app.
- Notes 25, 40, 43 done in TF-00019: `clip_segments` and `add_clip` take the heavy-job permit,
  call `begin_long_job` and can be cancelled; the import returns the clip's length and the UI
  warns when it is shorter than the narration.

### Notes from the TF-00034 tester (41–43)
41. ~~`"²"` gave a raw error and `"٣"` was read as 3~~ — ASCII digits only (TF-00035).
42. ~~An old clip already named for the same second could stop the put-back~~ — the import keeps
    its own hard-linked copy of the scene's clip and restores from it (TF-00035).
43. A truncated clip whose container states a longer length imports as a short clip (legacy
    behaviour). **TF-00019:** compare the imported length with the card's target and warn.
- Issue #50 (the put-back of TF-00034 deleted the scene's clip when the legacy step refused
  before touching anything, or a clip of another scene when the brief named it) — fixed in
  TF-00035: the clip path follows the legacy naming rule, and a failed import restores exactly
  what was there (or removes only a clip that did not exist before).
- A worker killed during an import (Cancel) may leave `.keep-NN.mp4` in the job folder; the
  scene's previous clip is then in `old_clips/`. The next import of that scene removes it.

### Notes from TF-00011 and its tester (16–22 resolved in TF-00031)
16. ~~Damaged values in timing.json gave a raw Python error~~ — plain "make it again" message.
17. ~~A WAV cut off after its header passed as full length~~ — refused as unreadable.
18. ~~Cancel could stop a light call, or miss a long job queued behind one~~ — only long jobs are
    cancelled; a cancel waits for a queued long job and is forgotten when the next one starts.
19. While a long job runs, other worker calls (Review/Cast checks) wait for the single worker.
    Accepted for M1 (one Python process by design, PERFORMANCE.md); the list is read in Rust.
20. ~~A failure was lost when the Voice screen was left during the run~~ — shown on return, once.
21. ~~"The script changed" after only re-saving the cast~~ — compares the recorded words
    (`narration_lines.json`); older recordings fall back to file times.
22. ~~Make again with clips gave no warning~~ — asks first, saying the clip lengths may change.
23. ~~NaN, Infinity, negative, dict or string durations passed~~ — only finite positive numbers (TF-00032).
24. The truncation check tolerates 2% and samples only the frames it reads. Accepted: a small
    cut at the end is caught by the player's error message.
25. Every new long-job command (`add_clip`, `assemble`) must call `Worker::begin_long_job` after
    taking the heavy-job permit, or a leftover cancel stops it. **TF-00019 / TF-00020.**
26. ~~A pending cancel was checked only after the request was sent~~ — checked before (TF-00032).
27. ~~Any new run cleared another job's unseen failure; read during render~~ — per job and kind,
    read in an effect (TF-00032).
28. ~~A run killed before the word record was written left an older record~~ — removed before
    recording (TF-00032).
- Issue #44 (stale right after recording a scenario that is not yet in cleaned form) — fixed in
  TF-00032: `narration` compares the cleaned words, like `prepare` records them.
15. ~~Cancel kills the Python worker only. Narration has no child processes, but assembly runs
    FFmpeg: TF-00020 must stop its children too (process group / job object) before it offers Cancel.~~
    Resolved in TF-00036 (the whole process tree is killed).

### Tester notes from the TF-00012/13/24/25 release — resolved in TF-00014
3. Done: `Quality.tsx` re-check keeps only the newest reply and ignores replies after unmount
   (StrictMode still double-calls in dev only).
4. Measured (debug build, after playing a video): shell 83 MB + WebKit content 107 MB + GPU 74 MB +
   network 12 MB; Python worker 32 MB while warm. A release-build idle figure is still to record.
5. Partly done: real-pipeline walk in the bundled app covered Library, player, Review and Cast
   (read-only). Tester (TF-00014 release) walked create → save scenario → approve cast on a temp
   pipeline copy, both through the worker RPC and in the UI with mocked IPC; still not done in the
   real window (`tauri dev` reads the user's pipeline.json).
6. Done: the Scenario prompt is selected from an effect after its box renders.
7. Done: `list_jobs` sorts newest first (covered by `lists_newest_first_and_skips_non_jobs`).

### Open notes from TF-00014
8. Done (TF-00141): On a Finder launch macOS asks for access to the Documents folder; until it is answered the
   library spins, and if it is denied the library looks empty. Show a clear "Allow access" message.
   The spinner now says to answer the question; a refusal shows a message with Open Privacy settings.

### Tester notes from the TF-00014 release (non-blocking)
9. `commands::allow_output` only adds to the asset scope: after the engine folder changes in
   Settings, the old `output/` stays readable until restart; its error is also dropped (`let _`).
   Use `forbid_directory` on the old root (or rebuild the scope) and log the failure.
   Closed without change (TF-00141): Tauri's asset scope has no way to undo a forbid, so switching
   back to the old folder would hide its pictures until a restart: worse than the old folder (the
   user's own, read-only) staying readable until then.
10. `reveal` on Windows passes a canonicalised `\\?\C:\...` path to `explorer /select,`, which may
    not select the file. Strip the verbatim prefix (e.g. `dunce`) and test on Windows. The button
    says "Show in Finder" on every OS.
    Done (TF-00141): `reveal` strips the prefix (no new dependency); the button is named for the OS.
11. Check that the Tauri asset scope refuses a symlink inside `output/` that points outside it
    (`reveal_target` already does; the asset protocol was not tested with a real webview).
    Closed by reading Tauri 2.13 (TF-00143): `fs::Scope::is_allowed`, which the asset protocol
    calls for every request, resolves links (`try_resolve_symlink_and_canonicalize`) before it
    matches, so such a link resolves outside `output/` and is refused. Not tried in a webview.
12. The stage's `Steps` triggers are focusable buttons that do nothing; at ~1000 px wide the labels
    "Scenario" and "Review" run together. Make them non-interactive or navigate.
    Done earlier: the triggers navigate to reached steps (Studio.tsx `onValueChange`).
13. `Message` pulls in `citations` and `thinking-orbs` (~2.2k lines) for one placeholder bubble; most
    of the Studio chunk's 40 kB gzip. Fine while lazy; revisit with TF-00015.
14. `shorts.new_job` allows the same unproduced topic twice in a row (the duplicate check only
    knows produced topics). Warn about open jobs with the same topic.

Ideas from bycoda (MIT) deliberately **not** taken: a host process that keeps running when the window
closes (PERFORMANCE.md: no idle processes), theme generator, Jira, SSH, social-media tools. Later,
with M2: quota and context-fill indicator (PanelUI `usage`) and a usage budget.

## M2 — native text pipeline (split 2026-12-18, TF-00051; TF-00070 added first at the user's request)

Goal ([ARCHITECTURE §10](ARCHITECTURE.md)): the text half of the flow (topic check, scenario, review, casting, clip briefs) runs in Rust over the provider adapters, with the rules in `packs/`, so a Short costs cents instead of a long chat, and the Python bridge keeps only the media steps (voice, clips, build) until M3. The CLI route and the Takeforge MCP tools stay and use the same native pipeline.

Rules for every M2 item:
- **Parity first.** A ported rule is tested against the legacy Python on the same fixtures (golden files made once from `~/Documents/shorts`); a difference is a bug on one side and is settled before the item is released.
- **No second source of truth.** A rule moved into `packs/` or Rust is removed from the bridge's path in TF-00066, not before; until then the bridge stays as the fallback.
- **Licensing and size.** Every new crate goes into `THIRD_PARTY.md` in the same PR; the installer budget (< 20 MB) is checked when the HTTP client lands (TF-00055).
- Every UI item is prototyped and approved by the user first.

| TF | Goal | Done when |
|---|---|---|
| TF-00070 | Library: delete a video — card menu with Delete, a confirm dialog (name, size, "Also remove its topic from the topic log" switch, on by default), the folder goes to the Trash / Recycle Bin, the video's saved conversations go with it; refused while a long job runs or outside the videos folder. Asked for by the user 2026-12-18, so it comes first. | A video can be deleted from the Library and restored from the Trash; the topic can be made again when the switch was on; released. |
| TF-00071 | `desktop`: Settings → Connected models — one overview of every way a model can be reached today: API keys (saved or not), the user's own Claude Code / Codex / Gemini sign-in (status only — Takeforge never reads plan, quota or credentials, ADR-0008), local servers found with their models, and the manual route; per provider a status badge, the models available and what each is used for (roles from TF-00065 when they exist). Asked for by the user 2026-12-19; plan names and quota are shown only where a provider's own API or CLI status gives them, never guessed. Prototype first. | The screen lists every route with a correct status, refreshes on request (never on a timer), and shows no secret; prototype approved; released. |
| TF-00052 | ADR-0011: M2 design — project / role / step data shapes, cache key, ledger tables, how parity fixtures are made, how the cut-over and rollback work. | ADR merged; released. |
| TF-00053 | `store`: SQLite behind an async-safe wrapper (`spawn_blocking`), migrations, tables for cache, ledger and runs; size and age caps on the cache. | Open, write and migrate on a fresh and an old database; caps enforced; released. |
| TF-00054 | `store`: OS keychain implementation of `SecretStore`; Settings → API keys (paste, test, remove; a key is never shown again, logged or written to a file). | A key survives a restart, is gone after Remove, and appears nowhere on disk; released. |
| TF-00055 | `providers`: HTTP client (rustls, minimal features) and the OpenAI-compatible adapter behind `LlmProvider` — serves OpenAI with a key and the local servers (`local.rs` becomes this adapter); streaming, tools, JSON-schema output, typed errors. | A request to a local server and to OpenAI (key) returns text, tool calls and schema-valid JSON; binary size noted; released. |
| TF-00056 | `providers`: Anthropic adapter (Messages API, `cache_control` on the static prefix, structured output, usage with cache reads). | Same contract tests as TF-00055 pass; cached input tokens are counted; released. |
| TF-00057 | `providers`: Gemini adapter (`generateContent`, response schema, implicit caching; the free-tier data note shown where the key is set). | Same contract tests pass; released. |
| TF-00058 | `providers`: manual hand-off adapter — `complete()` waits for the user's paste (the existing Copy / Paste flow, any step), validated against the step's schema. | A step runs through hand-off and rejects a reply that does not fit the schema; released. |
| TF-00059 | `core`: cached, budgeted provider layer — response cache keyed by hash(model, pack version, inputs), ledger rows per call, per-step `max_tokens`, per-run budget that stops the run. | A repeated step costs 0 tokens; exceeding a budget stops with a plain message; released. |
| TF-00074 | `providers` / `desktop`: close the M2 open checks — first live OpenAI, Anthropic and Gemini calls (needs the user's keys); confirm Gemini `responseJsonSchema` and `x-goog-api-key` header auth; wire the API-key Test button to `list_models`; exercise the Settings screens in the real app window. | Each check recorded as passed or filed as a `[release]` bug; released. |
| TF-00060 | `packs`: rules, scenario schema and prompt builder ported (`prompts.py`, `models.py`) into `packs/youtube-short-howto` and the loader, with versioning that invalidates the cache. | The built prompt equals the legacy `scenario_prompt` on the golden fixtures; a pack change bumps the version; released. |
| TF-00061 | `packs`: deterministic lint ported to Rust — AI-slop findings, hype sanitising, Veo realism and prompt lint (`slop.py`, `realism.py`, `script.lint_veo_prompt`). | Findings equal the legacy ones on the golden fixtures; released. |
| TF-00062 | `packs`: casting ported — entities, cast list, status, questions (`casting.py`) and the channel's hands default. | Cast list and status equal the legacy ones; a person or animal is never decided silently (test); released. |
| TF-00063 | `packs`: expanders — clip headers, hands, cast, setting, camera lines, full Veo prompt and the brief (`brief.py`), and the duplicate-topic check (`topics.py`). | Briefs equal the legacy ones byte for byte on the golden fixtures; released. |
| TF-00064 | `core`: `project.toml` (the channel: language, voice, hands, set, review policy) and role routing (drafter, reviewer, verifier → provider and model); the step engine for the text steps topic → check → draft → verify → review → casting → brief. | A run of the text steps with a fake provider produces a valid scenario and brief; a failed step can be resumed; released. |
| TF-00065 | `desktop`: Settings → Models — provider keys, the model for each role, review policy, "Test" per provider; channel settings. | Roles can be set, tested and changed without a restart; released. |
| TF-00066 | `desktop`: cut-over — the text commands and the Takeforge MCP tools use the native pipeline; the worker keeps only media methods; legacy text methods are removed once the parity run is green. | The conversation, the stage and the tools all work on the native pipeline; the worker no longer imports the legacy text modules; released. |
| TF-00076 | `providers` + `desktop`: the user's own signed-in `claude` / `codex` / `agy` CLI as a role provider for the text engine (personal builds only, ADR-0008): an `LlmProvider` that starts the CLI for one step, asks for the JSON reply, reads it, and never touches its credentials; listed under Settings → Models next to the API routes. Asked for by the user 2026-12-21: the app is meant to run on personal accounts, not API keys, so this is the main route; TF-00067 and TF-00069 depend on it. | A drafter, reviewer or verifier can be set to a CLI route, tested, and used for a full text run without any API key; released. |
| TF-00067 | `desktop`: "Write the scenario" on the Scenario stage with the drafter role (streaming, reviewer patches shown as a diff, accept or drop); the paste flow stays as the hand-off route. | A scenario is drafted, linted, reviewed and saved from one button with a local or cloud model; released. |
| TF-00068 | `desktop`: usage meter and budgets — tokens and cost per run and per provider from the ledger, budget settings, a run's history. | The meter matches the ledger; a budget set in the UI stops a run; released. |
| TF-00069 | M2 acceptance: make one real Short whose scenario is drafted by a local model and reviewed by a cloud model; record tokens and cost against the target (cents per Short) and file findings. | A Short exists; the cost is measured and written down; issues filed for anything that blocked. |
| TF-00085 | `desktop`: Gemini inside Takeforge — "Open Gemini" opens gemini.google.com in an app window (the user signs in once; the session is kept), "Generate" copies the scene's prompt, and a download from that window is imported onto the right scene card (no drag and drop). The user drives the page; Takeforge never types into or clicks Gemini's page (its terms; it breaks on every UI change). Asked for by the user 2026-12-23 (no Chrome). Prototype first. | Every clip of a Short can be made and imported without leaving Takeforge; prototype approved; released. |
| TF-00086 | `packs`: Veo prompts in the Gemini app — the app ignores "exactly N seconds" and returns its own fixed length (10 s seen 2026-12-23); assembly keeps the start and cuts the rest, so the prompt should ask for the main action within the first N seconds and a calm hold after it. Golden fixtures change on purpose (record why). | Clips made with the new prompts keep their key action after assembly in one real Short; released. |
| TF-00093 | `desktop` + `workers/media`: local video models — make a scene's clip with a video model running on this computer (e.g. Wan, LTX-Video, HunyuanVideo through ComfyUI), chosen as a video model next to the web services. Asked for by the user 2026-12-23 as a later feature. Licences checked per model (THIRD_PARTY). Prototype first. | A clip made by a local model lands on its scene with progress and a plain error; released. |
| TF-00094 | `desktop`: a scene made by Claude as code — the user's own `claude` CLI writes an animation (motion graphics, text, diagrams) that is rendered to a 9:16 clip on this computer. Asked for by the user 2026-12-23. Prototype first. | A Claude-made scene can replace a camera clip in a real Short; released. |

Order and dependencies: 70 first (independent of the rest); then 52 → 53 → 54 (storage first); 55 → 56, 57, 58 (adapters share one contract suite); 59 needs 53 and 55; 60 → 61 → 62 → 63 (packs, each with its parity fixtures, can run next to the adapters); 64 needs 59 and 63; 65 needs 54 and 64; 66 needs 64 and the parity runs of 60–63; 67 needs 66; 68 needs 59; 69 last. Two items that can be skipped without blocking the rest if time is short: TF-00057 (Gemini) and TF-00068 (the usage UI beyond a simple meter).

Open questions for the user are listed with the ADR (TF-00052): which cloud model is the default reviewer, and whether a monthly cap is wanted besides the per-run budget.

## M5 — Windows parity + packaging (free parts, started 2026-12-24)
| TF | Scope | Acceptance |
|---|---|---|
| TF-00116 | `desktop`: Install media tools downloads a pinned standalone Python when none is found. | Real download verified; released. |
| TF-00118 | `desktop`: Install media tools downloads a pinned FFmpeg (with libass) when none is usable; the worker finds tools even when the app is opened from Finder. | Real download verified; released. |
| TF-00119 | `desktop`: worker and pack as app resources; unsigned .dmg build; docs/INSTALL.md first-run steps. | Built and opened. |
| TF-00123 | `ci`: repo is public, so Linux, macOS and Windows run on every PR. | Windows green. |
| TF-00125 | `desktop`: updater (Settings → Updates) from GitHub Releases; tag-driven release workflow with draft releases; public builds keep the CLI route (ADR-0014). | Signed bundle verified locally. |
| done | First published releases v0.1.0 and v0.1.1 (TF-00129, TF-00133); paid signing declined by the user (ad-hoc signing, TF-00130). | — |

## CLI parity
| TF | Scope | Acceptance |
|---|---|---|
| TF-00109 | `desktop`: every place that uses the user's own CLI takes the one chosen (claude, codex or agy), starting with "Make with Claude" scenes. | Each CLI makes a scene with one message; released. |

## M6 — Extras (started 2026-12-24, done 2026-12-24)
| TF | Scope | Acceptance |
|---|---|---|
| TF-00112 | `worker` + `desktop`: TikTok and Instagram Reels captions on the Upload panel. | Captions within limits from a real job; released. |
| TF-00114 | `worker` + `desktop`: carousel — the scenario's steps drawn as 4:5 image slides in the job folder, shown on the Upload panel. | Slides from a real job; released. |
| dropped | Local video (Wan 2.2): dropped from M6 by the user on 2026-12-24 (needs a large download and a strong GPU). | — |

## M3 and later

### M4 — MCP host (planned 2026-12-24) — **removed 2026-12-24 (ADR-0013, TF-00108)**: the user works only through the LLM CLIs; TF-00104–00106 are dropped, TF-00102/00103 were reverted
| TF | Scope | Acceptance |
|---|---|---|
| TF-00102 | `mcp-host`: rmcp sessions for local (stdio) servers — lazy start, tools, permission-gated calls, idle stop. | Tests against a real stdio server pass; released. |
| TF-00103 | `desktop`: Settings → MCP — add a server, paste an `mcpServers` JSON, test the connection (tool list), per-server/per-tool Ask/Allow/Deny. | A pasted config shows its servers and tools; released. |
| TF-00104 | `desktop` + `core`: run-time permission prompt ("Run this tool?") and every call in the run timeline. | An Ask tool waits for the user's answer; released. |
| TF-00105 | `mcp-host` + `providers`: tool bridge — MCP schemas to each provider's tools (native tool calls, or a JSON "tool router" turn for local models), only the step's declared tools, results trimmed by code. | A cloud and a local model call the same tool; released. |
| TF-00106 | A real step uses a tool (e.g. the fact check reads a search server). M4 acceptance. | One Short's step used an MCP tool with permission; released. |
| later | HTTP (streamable) servers with OAuth; needs reqwest 0.13 across the workspace. | |

### M3 — media port (planned 2026-12-24; prototype decisions are mine per the user's rule)
| TF | Scope | Acceptance |
|---|---|---|
| TF-00096 | `workers/media`: move the legacy pipeline code into the worker; the folder only gives data. | A Short builds with no code read from the legacy folder; released. |
| TF-00097 | `desktop` + `workers/media`: first-run setup — Takeforge makes its own Python environment and installs the media libraries with progress (screen, no terminal), voices and Whisper fetched on first use. Prototype first. | A fresh Mac with no legacy folder gets a working worker from a button; released. |
| TF-00098 | `desktop`: Takeforge's own data folder (settings, fonts, music, output) with an import of the legacy folder's data. | The app runs with the legacy folder removed; released. |
### The user's feature list (2026-12-27; order agreed with the user)
| TF | Scope | Acceptance |
|---|---|---|
| TF-00180 | `desktop`: the topic stays visible after the Topic step, the conversation can be made wider or narrower, the writer's model is chosen next to "Write the scenario". | Tester passes; merged. |
| TF-00181 | `providers` + `desktop`: the version of a model is selectable (Claude plan, Antigravity's own list), also for the animations made in Clips. Only versions that really work are listed; the version on Gemini's web page is chosen there. | Tester passes; merged. |
| TF-00182 | `packs` + `desktop` + `workers`: the visual style of a video is picked from example pictures (14 styles) and opens every clip prompt. Nine pictures follow in TF-00186. | Tester passes; merged. |
| TF-00183 | `packs` + `desktop` + `workers`: the language of a video is selectable (English, Turkish, Spanish, French, Russian): script, voice, subtitles, thumbnail, outro and YouTube text. | Tester passes; merged. |
| TF-00184 | `desktop`: the app in Turkish, Spanish, French and Russian besides English; it follows the computer's language until one is chosen in Settings. | Tester passes; merged. |
| TF-00186 | `desktop`: the nine missing example pictures of the visual styles. | All 14 cards have a picture. |
| TF-00187 | `desktop` + `workers` + `packs`: the user's CLI draws the scene itself (one animated SVG painted into a clip), instead of text, bars and boxes; "Try again" sends the earlier drawing and what should change. | Tester passes; merged. |
| TF-00188 | `workers` + `packs`: the fixed clip prompt texts fit any place: no kitchen, food, knife or handheld camera in a factory video. | Tester passes; merged. |
| TF-00190 | `desktop`: one button draws all scenes without a clip, one after the other, also while the Clips screen is closed; the previews are kept together or one by one. | Tester passes; merged. |
| TF-00191 | `chore`: version 0.1.8 for a draft release. | CI green; the draft's files checked. |
| TF-00192 | `worker`: the small lines on both thumbnails can be read on a dark picture; the video's sound is 48 kHz and stays under the peak limit. | Tester passes; merged. |
| TF-00193 | `chore`: version 0.1.9 for a draft release. | CI green; the draft's files checked. |

### The user's list of 2026-12-29 (order agreed with the user)
| TF | Scope | Acceptance |
|---|---|---|
| TF-00194 | `ci`: every GitHub Action is pinned to a commit, because the release job holds the updater's signing key. | CI green with the pinned actions. |
| TF-00195 | `desktop`: a damaged `scenario.json` is repaired from the previous copy with a button; the video no longer disappears from the library. | Tester passes; merged. |
| TF-00196 | `core` + `desktop`: writing a scenario that was stopped, failed or cut off by closing the app goes on where it was. | Tester passes; merged. |
| TF-00197 | `desktop`: the downloads folder of the video window (`gemini-downloads`) is cleaned. | Tester passes; merged. |
| TF-00198 | `packs` + `providers` + `workers`: the prompt code that exists twice and code nothing calls are removed. | Every prompt stays the same; tester passes; merged. |
| TF-00199 | `desktop`: tests of the screens, run by `npm run check`. | They run in CI; merged. |
| TF-00200 | `store` + `desktop`: tokens used per video, split by the steps 1–7 and by the job done (writing, checking, clip drawings, chat, translation). Calls that are not in the ledger yet (ideas, clip drawings, chat, text fixes) are recorded. | Each step shows its tokens; the sum matches the ledger; tester passes; merged. |
| TF-00201 | `desktop`: the AI in the chat can work on every step of the open video: script, style, cast, voice, clips, video, upload texts. Changes keep asking for permission. | One change per step made from the chat; tester passes; merged. |
| TF-00202 | `desktop` + `packs`: everything sent to an AI is English, whatever the language of the app or the video. A Translate button in the chat turns the draft into correct English; a message sent without it is translated on sending and the original can be looked at. The small model of Settings translates (Claude Haiku unless changed). Answers come in the app's language. (User's decisions, 2026-12-29.) | Tester passes; merged. |
| TF-00203 | `desktop` + `store` + `packs`: channels. A channel says what it is for, who watches and how it speaks; videos belong to a channel, the library shows one channel, and every writing prompt is given the channel, so a how-to and a science channel make different videos of one topic. Existing videos move to the first channel; their files stay where they are. (User's decision, 2026-12-29.) | The same topic gives a clearly different script in two channels; tester passes; merged. |
| TF-00204 | `desktop` + `store`: the Dashboard: the tokens the videos of a channel and its libraries used, by step: totals, a flow from the libraries (or videos) to the steps, the last 30 days, a table of every video. (User's wish, 2026-12-31.) | The numbers match the ledger; a library shows only its own videos; tester passes; merged. |
| TF-00205 | `desktop`: the menu on the left shows every channel with its libraries; a channel can have several, videos move between them, a new video goes into the open one. (User's wish, 2026-12-29.) | A library shows only its own videos as cards; deleting one loses no video; tester passes; merged. |
| TF-00206 | Libraries for pictures or GIFs, each with its own steps: Idea, Drawing (Animation), Save. The user's own CLI draws them; ADR-0018. (User's wish, 2026-12-31.) | A picture and a GIF made in the app's window and saved; a library of videos works as before; tester passes; merged. |
| TF-00207 | The cast screen in the app's language: questions, names and looks; what the user types is always put into good English, with a Translate button at each box. (User's wish, 2026-12-30.) | A look left as it was keeps its English; untranslated words are saved only when the user says so; tester passes; merged. |
| TF-00208 | `desktop`: a search box in Settings, in the app's language; the matching settings show on the right. (User's wish, 2026-12-30.) | Typing a word shows the settings that have it, from every page, ready to use; tester passes; merged. |
| TF-00209 | What the tester found in TF-00194–00199: "Start over" gave the same draft, a scenario of the wrong shape or one that cannot be opened was not shown as damaged, and small ones. | Tests for each; tester passes; merged. |
| TF-00210 | Version 0.1.10 (TF-00194–00212), as a draft. | The user publishes it. |
| TF-00211 | What the tester found in TF-00200–00209: Turkish taken for English, a damaged list of channels hiding the videos, Stop in the chat reaching other work, and others. | Tests for each; tester passes; merged. |
| TF-00212 | What the tester found in TF-00211: damaged channels are repaired with a button and never silently, and small ones. | Tests for each; tester passes; merged. |
| TF-00213 | What a full test of the app in its real window found, from a new channel to a finished video (user's wish, 2026-12-30). | Tests for each; a video made from start to end; tester passes; merged. |
| TF-00214 | Version 0.1.11 (TF-00194–00213), as a draft in place of 0.1.10. | The user publishes it. |
| TF-00215 | Record that v0.1.11 is published. | Merged. |
| TF-00216 | Record that TF-00206 is merged. | Merged. |
| TF-00217 | Version 0.1.12 (TF-00204, TF-00206), published on the user's request of 2026-12-31. | Update signatures checked; published; `main` at the tag. |
| TF-00218 | Record that v0.1.12 is published. | Merged. |

See [ARCHITECTURE.md §10](ARCHITECTURE.md): media port + first-run setup wizard (M3), MCP host for third-party servers (M4), Windows parity + signed installers (M5), extras (M6).

