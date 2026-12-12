# Backlog

**Next free TF number: TF-00012** (TF-00011 in progress)
(Check before use: `gh pr list --state all --limit 1000 --json headRefName -q '.[].headRefName' | grep -o 'TF-[0-9]*' | sort | tail -1` — take the highest +1 if it is higher than the line above, and update this line in your PR.)

Ordered; take the first item whose status in [PROGRESS.md](PROGRESS.md) is not *released*. One TF number per item.
Screens refer to [UX_SHORTS_FLOW.md](UX_SHORTS_FLOW.md).

## M1 — a full Short inside the app (bridge to the legacy pipeline)

| TF | Goal | Done when |
|---|---|---|
| TF-00008 | Screens 3–4: quality report + cast approval form (`shorts.check`, `shorts.cast`, new `shorts.save_cast`). | Cast can be approved in the app; Quality shows *Ready*; tests incl. legacy integration on temp jobs; released. |
| TF-00010 | Hardening from tester notes (see list below). | Every note fixed or consciously closed with a reason in the PR; released. |
| TF-00011 | Screen 5: narration & brief — Prepare button with progress events, per-scene audio playback, brief built (`shorts.prepare`, `shorts.brief`). | Prepare runs from the app with visible progress and cancel (terminate worker); audio plays; released. |
| TF-00012 | Screen 6: clip cards — per-scene full Veo prompt with Copy, target length, filename, persistent "NEW Gemini chat per scene" hint, optional open-in-browser link (never automated). | All cards render from `veo_brief.json`; copy works in the app window; released. |
| TF-00013 | Screen 7: clip import — drag & drop onto scene cards, auto-split of merged Gemini videos with a thumbnail strip of the kept segment (`shorts.add_clip`). | Clips import without a terminal; missing scenes highlighted; released. |
| TF-00014 | Screen 8: assemble & preview — progress per stage, built-in player (`shorts.assemble`). | Final `video.mp4` plays in the app; released. |
| TF-00015 | Screen 9: upload text — title, description, hashtags, both thumbnails, copy buttons, mark as published (topic log). | Upload text copyable; published flag written; released. |
| TF-00016 | Local model writer: OpenAI-compatible localhost provider (Ollama / LM Studio) as an alternative to the manual hand-off on the Scenario screen; schema-constrained output. | A scenario can be written by a local model and saved through the same validation; released. |
| TF-00017 | M1 acceptance: produce one real Short end to end inside the app (user makes the clips in Gemini); record findings. | A Short exists that was made without a terminal; issues filed for anything that blocked. |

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

### Open tester notes (fix with the next worker change, e.g. TF-00011)
1. `shorts_bridge.py` cast form: a scenario with a `visual_bible["hands"]` override shows two hands
   cards that both write `bible["hands"]` (the later one wins).
2. `shorts_bridge.py` cast form: a bible key spelled `Setting` is returned as `setting`, so saving
   adds a second `setting` key.
3. `Topic.svelte` (~l.42): the short-input branch does not bump `seq`; an in-flight reply for
   "abcd" can land after deleting back to "abc" (shows "Looks new…"; Create stays disabled).
4. `shorts_bridge.py` `topic_mismatch`: character similarity — a Turkish job topic always warns,
   paraphrases warn, "make coffee" vs "make tea" does not. Warn-only; consider word/keyword overlap.
5. `worker.rs`: new side-effect methods outside `shorts.save_*` must be added to `NON_IDEMPOTENT`
   by hand — keep that in mind for `shorts.prepare`-style additions.

## M2 — native text pipeline
Provider adapters (Anthropic, OpenAI, Gemini with user API keys), OS keychain, rules ported into `packs/`, Rust expanders, response cache, token ledger — replacing the bridge for scenario/brief/check. Split into TF items when M1 is released.

## M3 and later
See [ARCHITECTURE.md §10](ARCHITECTURE.md): media port + first-run setup wizard (M3), MCP host (M4), Windows parity + signed installers (M5), extras (M6).
