# Native text pipeline (M2) — data shapes, cache, ledger, parity, cut-over

Status: Accepted (2026-12-18) — design for TF-00053 … TF-00069; supersedes nothing

## Context
M1 runs the text half of a Short (topic check, scenario, review, casting, briefs) through the legacy
Python `shorts` package behind the media worker, and a long chat with the user's own CLI. M2
([ARCHITECTURE §6, §10](../ARCHITECTURE.md)) moves it into Rust: rules in `packs/`, deterministic
expanders in code, stateless provider calls, a cache and a token ledger, so a Short costs cents.
This ADR fixes the shapes everything else builds on, so the adapter, pack and engine items can run
in parallel without redesign.

## Decision

### 1. Data shapes (crate `core`, serde, versioned)
- **Project** (`project.toml`, one per channel, in the user's videos folder): `language`, `voice`,
  `hands`, `set`, `review_policy` (`always | when-lint-fails | never`), `roles`
  (`drafter`, `reviewer`, `verifier` → `{ provider, model }`), `budget` (tokens per run, optional
  cost cap per run), `prices` (TF-00148: one `{ provider, model, input, output }` per paid model,
  in millionths of a US dollar per million tokens, entered by the user in Settings → Models; the
  cost cap counts only priced calls, and an unpriced model's cost stays unknown, never guessed).
  Missing file = defaults (local drafter, no reviewer, hand-off verifier).
- **Role**: a name the step engine asks for; routing maps it to a provider + model. Steps never name
  a provider.
- **Step**: `{ id, role, pack_version, input_schema, output_schema, max_output_tokens, prompt_builder }`.
  Text steps in order: `topic_check` (code only) → `draft` → `lint` (code only) → `review`
  (skipped by policy) → `verify` → `casting` (code, asks the user) → `brief` (code only). Only
  `draft`, `review`, `verify` call a model. When `verify` finds problems, the drafter gets them once
  (`repair`) and the result is checked again (`verify_again`); still wrong = the run fails (TF-00175).
- **Run**: `{ run_id, project, topic, status, steps[] }` where each step records input hash, output,
  usage, cache hit, error. A failed run resumes at the first step without a stored output.

### 2. Cache key
`sha256(provider_family ‖ model ‖ pack_id ‖ pack_version ‖ step_id ‖ canonical_json(inputs) ‖
canonical_json(output_schema) ‖ max_output_tokens)`. Canonical JSON = sorted keys, no whitespace.
The pack version is a hash of the pack's files, so any rule change invalidates exactly the entries it
affects. Failed or schema-invalid replies are never cached. Hand-off replies are cached (they cost the
user effort). The cache serves resuming a stopped run: a run that ended with a scenario or with a failed
accuracy check removes its entries, so writing again always asks the models again (TF-00175).

### 3. SQLite (crate `store`, one file in the app data folder)
Tables: `schema_version`, `cache(key PK, step_id, model, response, tokens_in, tokens_out,
created_at, last_used_at, bytes)`, `ledger(id, run_id, step_id, provider, model, input_tokens,
cached_input_tokens, output_tokens, cost_micro_usd, cache_hit, at)`, `runs(run_id PK, project,
topic, status, started_at, finished_at)`, `run_steps(run_id, step_id, input_hash, output, status,
error)`. Forward-only numbered migrations applied at open inside a transaction; a database from a
newer app is refused with a plain message, never altered. Access goes through one wrapper that runs
rusqlite on `spawn_blocking`; no connection stays open while idle beyond one handle.
Caps (PERFORMANCE rule 4): cache ≤ 50 MB and entries older than 90 days are evicted least-recently-used
at open and after writes; the ledger is kept (small) and pruned after 24 months.
Cost is stored as integer micro-USD computed from a price table shipped as data in `packs/`; unknown
models record tokens only (cost shown as "—", never guessed).

### 4. Secrets
API keys only in the OS keychain through `SecretStore`, named `provider/<id>`. The UI can set, test
and remove a key and never reads it back; logs and errors never contain it (adapters take it as a
`SecretString` that has no `Debug` output). Test = one tiny authenticated request.

### 5. Providers
One contract suite (a shared test module with a local fake HTTP server) runs against every adapter:
plain text, tool call, schema-valid JSON, streaming, usage incl. cached tokens, typed errors (auth,
rate limit with retry-after, context too long, network, bad schema). Adapters: OpenAI-compatible
(OpenAI + local servers), Anthropic (`cache_control` on the cacheable system prefix), Gemini
(implicit caching), manual hand-off. One shared HTTP client (rustls, no default features beyond
need); installer budget < 20 MB is checked in TF-00055. Retries: only on rate limit / 5xx, at most 2,
honouring retry-after; never on auth or schema errors.

### 6. Budgets
The cached/budgeted layer wraps any `LlmProvider`: cache lookup → budget check → call → ledger row →
cache write. A step's `max_output_tokens` is a hard cap; the per-run budget (existing `TokenBudget`)
is charged after each call and stops the run with a plain message naming the step and the numbers.
A cache hit charges 0. A monthly cap is *not* in M2 (see open questions).

### 7. Parity fixtures
Golden files are generated once from the legacy repo (`~/Documents/shorts`) by a script kept in
`tools/golden/` (read-only on the legacy repo; it records the legacy commit hash in each fixture's
header). Fixtures live in `crates/packs/tests/golden/<area>/` and hold input + expected output for:
scenario prompt, lint findings, hype sanitising, Veo prompt lint, casting list/status/questions,
brief/Veo prompt, duplicate-topic check. A Rust test per area compares byte for byte. A difference is
a bug on one side: if the legacy is wrong, the fixture is regenerated with a note in the PR and the
legacy bug is listed in PROGRESS; otherwise the Rust code is fixed. No fixture is edited by hand.

### 8. Cut-over and rollback
- Until TF-00066 the Python text methods stay and remain the default. The native pipeline is built
  behind a setting **Settings → Models → "Text pipeline: Native / Legacy"** (default Legacy), so each
  item can be tried in the real app without losing the working M1 flow.
- TF-00066 flips the default to Native, points the Tauri text commands and the Takeforge MCP tools at
  it (same tool names and argument shapes, so the CLI conversation and the stage do not change), and
  runs the parity suite in CI. Only after that run is green on `release` and the user has made one
  Short on Native, a follow-up commit removes the legacy text methods and their imports from the
  worker. Rollback before that commit = flip the setting; after it = revert the commit (one commit,
  by design).
- Media methods (voice, clips, build) are untouched until M3.

### 9. Security and privacy
Only the inputs a step needs go to a provider (stateless calls, ARCHITECTURE §6.6). The free-tier
Gemini data note is shown beside the key field. The CLI route and MCP tools keep their existing
permission questions; the native pipeline adds no new way to run a tool without a decision.

## Open questions (answer when convenient; defaults apply until then)
1. **Default cloud reviewer.** Default proposed: Anthropic Claude Haiku-class model, reviewer role
   only, policy `when-lint-fails`; the user may choose another in Settings → Models.
2. **Monthly cap.** Default: none in M2 (per-run budget only). A cap can be added in TF-00068 if wanted.

## Consequences
Items TF-00053…00069 can start from these shapes. The parity-first rule makes the port slow but
safe; the Legacy/Native switch costs one setting and some duplicated code until TF-00066. The
cache is only as good as the pack-version hash: a pack edit that does not change the hash would
serve stale answers, so the hash covers every file in the pack directory.
