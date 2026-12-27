# Takeforge — Architecture v0.2

Status: **Approved** (2026-12-11). Changes go through an ADR in `docs/adr/`.
Scope: cross-platform desktop app (macOS Apple Silicon + Windows) that produces social-media
content, YouTube Shorts first, reusing the existing `~/Documents/shorts` pipeline and its rules.

---

## 1. Goals and non-goals

Takeforge is **AI-native**: every content step is a typed LLM or code step in a recipe, rules are
versioned data, and the repository itself is written to be worked on by AI agents (see §12).

Goals (in priority order)
1. **Correct content** — the shorts rules (accuracy, realism guards, casting gate, anti-hype) become
   built-in product knowledge, enforced by code wherever possible, not by long prompts.
2. **Few tokens per piece** — the LLM writes only what needs judgement; code expands the rest.
3. **Low CPU/RAM, fast UI** — native-ish shell, heavy work in on-demand workers, one heavy job at a time.
4. **Use what the user already has** — local models, their own API keys, a manual hand-off mode,
   and their own signed-in Claude Code / Codex CLI (see §4 and ADR-0008).
5. ~~**MCP** — users add MCP servers~~ — dropped 2026-12-24 (ADR-0013): models are used through the CLIs, which bring their own tools.
6. **No terminal, ever, for making a video** — every step is a screen or button with progress;
   setup is an in-app wizard (ADR-0006, [UX_SHORTS_FLOW.md](UX_SHORTS_FLOW.md)).

Non-goals (v1): hosting/SaaS, multi-user accounts, a built-in model downloader UI for every runtime,
automatic browser driving of Gemini/ChatGPT (rejected: token cost + provider terms).

---

## 2. Module map and languages

```
┌──────────────────────── Takeforge.app (one process, ~40–80 MB RAM) ────────────────────────┐
│  UI (WebView): React 19 + TS + PanelUI (ADR-0009), static build, no Node at runtime      │
│     Projects · Recipe runner · Scene editor · Casting sheet · Hand-off · MCP · Settings  │
│                         ▲  Tauri commands / events (typed, serde)                        │
│  Rust core (crates/)                                                                     │
│   core        job graph, scheduler (heavy-job lock), events, budgets                     │
│   providers   LlmProvider trait + adapters (Anthropic, OpenAI, Gemini, OpenAI-compatible)│
│   packs       prompt packs: rules, templates, JSON schemas, expanders (versioned)        │
│   store       SQLite (rusqlite): projects, runs, cache, token ledger; OS keychain secrets│
└───────────────────────────────┬──────────────────────────────────────────────────────────┘
                                │ JSON-RPC 2.0 over stdio (spawned on demand, exits when idle)
               ┌────────────────▼─────────────────┐       ┌──────────────────────────────┐
               │ Python media worker (workers/media)│       │ Local LLM runtime (external) │
               │ TTS (Kokoro), word-timed subtitles,│       │ Ollama / LM Studio /         │
               │ FFmpeg assembly, thumbnails,       │       │ llama-server / mlx_lm.server │
               │ = ported `shorts` package          │       │ OpenAI-compatible localhost  │
               └────────────────────────────────────┘       └──────────────────────────────┘
```

| Module | Language | Why |
|---|---|---|
| Shell + core | **Rust** (Tauri 2) | Small binary (~10–15 MB), system WebView (WebKit on Mac, WebView2 on Windows), low idle RAM vs Electron (~200 MB+). Native keychain, sidecar processes, updater, signed bundles. |
| UI | **React 19 + TS, Tailwind v4, PanelUI web** | One accessible component library for every screen (ADR-0009); screens lazy-loaded. |
| Provider adapters, caching | **Rust** | All network I/O in one async runtime (tokio + reqwest). No Python needed just to chat. |
| Media/ML workers | **Python 3.12** | Kokoro, existing `shorts` code. Only spawned when a media step runs. |
| Heavy native tools | FFmpeg binary | Downloaded on first run (see §8 licensing). |
| Prompt packs | Markdown + TOML + JSON Schema | Rules are data, diff-able in Git, versioned, testable. |

Platform-specific worker backends (same JSON-RPC interface):
- Subtitles: no speech recognition (TF-00156). The words are the script's and Kokoro reports when it
  speaks each one, on every system.
- TTS: Kokoro (PyTorch on Mac/MPS; `kokoro-onnx` on Windows to avoid a 2 GB torch install).
- Languages (TF-00183): a video that is not in English keeps the pack's language record in its
  `language.json`. The writer's rules, the lint, the outro, the labels and the font follow it, and
  Supertonic 3 (ONNX, on this computer) reads it. That voice reports no word times, so the times
  inside a sentence are shared out by word length.

---

**App language (TF-00184).** Texts are written in English in the code, also in Rust and Python. The
JSX runtime in `apps/desktop/src/i18n` looks each one up in `<language>.json` when it is drawn;
`translate="no"` leaves an element (and only that one) as it is, for text written by the user or a
model. `node scripts/i18n.mjs --missing <language>` prints what a new text still needs.

## 3. Core concepts

- **Project** — a channel/brand: style, voice, hands, set, music, language, publishing defaults
  (stored as `project.toml`; replaces the legacy shorts settings file and `visual_bible` defaults).
- **Recipe** — a typed step graph for one content type. v1 recipe `youtube-short-howto`:
  `topic → dup-check → draft → verify → review → casting → expand(brief) → [hand-off: video clips]
   → tts → fit/assemble → subtitles → mix → thumbnails → metadata → human review`.
- **Step kinds**: `llm` (model + pack template + output schema), `code` (deterministic Rust/Python),
  `human` (approval / casting / clip import).
- **Role routing** — each `llm` step names a *role* (`drafter`, `reviewer`, `verifier`), and the
  project maps roles to models: e.g. drafter = local Qwen3-8B, reviewer = Claude Sonnet (API key),
  or the reverse, or reviewer = "manual hand-off".

---

## 4. Providers — what is actually allowed (researched 2026-12-11)

Consumer chat subscriptions are **not** an API. Findings:

| Provider | Consumer plan in a 3rd-party app? | Allowed route for this app |
|---|---|---|
| Anthropic (Claude Pro/Max) | **No.** Agent SDK docs: unless previously approved, Anthropic does not allow third-party developers to offer claude.ai login or rate limits in their products, incl. agents built on the Agent SDK; use API keys. | **BYOK** Anthropic API key (Console) or Bedrock/Vertex. |
| Google (Gemini app / Google One) | **No.** Gemini CLI terms: accessing its backing services through third-party software (e.g. reusing CLI OAuth) is a violation, may lead to suspension. | **BYOK** Gemini API key from AI Studio (has a free tier — note: free-tier data may be used to improve Google products; paid tier does not). Vertex AI. |
| OpenAI (ChatGPT Plus) | **Not officially cleared** for third-party products. Codex "Sign in with ChatGPT" is for OpenAI's Codex clients; App Server integrations are asked to contact OpenAI. | **BYOK** OpenAI API key. Revisit only with written confirmation from OpenAI. |
| Local | n/a | Any OpenAI-compatible localhost server (Ollama, LM Studio, llama.cpp `llama-server`, `mlx_lm.server`). |

Therefore the app ships **four ways to use a model** (route 4 added by ADR-0008, 2026-12-12):
1. **Local** — free, private, default drafter.
2. **API key (BYOK)** — user pastes their own key; stored in the OS keychain; never leaves the machine
   except to that provider. Pay-per-use, but the token strategy (§6) keeps it to cents per Short.
3. **Manual hand-off ("Copy → paste back")** — for chat subscriptions and Veo/Flow. The app builds the
   exact prompt (with schema), the user pastes it into their own Claude/ChatGPT/Gemini chat, pastes
   the answer back; the app validates it against the schema and continues. 100% within terms,
   zero API cost. This is how today's Veo flow already works (one new chat per scene).

4. **CLI session** — Takeforge starts the user's own unmodified `claude`
   (Claude Code), `codex` or `agy` (Antigravity) CLI in its documented non-interactive mode and renders the conversation
   in its UI; the user signs in through the CLI's own login. Takeforge never touches the CLI's
   credentials. Behind the `personal-cli` Cargo feature, on in public releases too (ADR-0014). Guardrails
   and the research behind it: ADR-0008.

**Not shipped:** reading, copying or proxying subscription tokens, cookie/session reuse, offering
claude.ai login to other users, the Gemini CLI (its terms forbid third-party use), or browser
automation of chat sites. Anthropic *linked billing* (OAuth for Console API orgs) is the candidate
route if Takeforge is ever distributed.

Claude Code turns are also given Takeforge's own tools: the CLI starts
`takeforge-desktop --mcp-bridge`, which carries bytes to a server that lives in the app for that
turn (loopback, one-time token). Every change is asked for in the app; cast approval every time.

### Adapter interface (Rust)
```rust
#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn id(&self) -> &str;
    fn caps(&self) -> Caps;                       // tools, json_schema, vision, prompt_cache, max_ctx
    async fn complete(&self, req: ChatRequest) -> Result<ChatResponse>;
    async fn stream(&self, req: ChatRequest, tx: Sender<Delta>) -> Result<Usage>;
    fn count_tokens(&self, req: &ChatRequest) -> Option<u32>; // local estimate; provider API if cheap
}
```
One neutral `ChatRequest` (system blocks with `cacheable` flag, messages, tools, `response_schema`)
→ each adapter maps it to its wire format (Anthropic Messages + `cache_control`, OpenAI
Responses/Chat Completions, Gemini `generateContent`, OpenAI-compatible for local). Manual hand-off is
just another adapter whose `complete()` waits for a human paste.

---

## 5. MCP host design — removed (ADR-0013); kept below as the record of the dropped plan

- The app is the **MCP host**; one `rmcp` client per configured server.
- Transports: **stdio** (spawn local command) and **streamable HTTP** (remote; OAuth 2.1 per MCP spec
  where the server requires it).
- Config import/export compatible with the common `mcpServers` JSON shape (Claude Desktop / Cursor),
  so users can paste existing configs.
- **Lazy lifecycle**: servers start on first use in a run, stop after idle timeout → no idle RAM.
- **Tool bridge**: MCP tool JSON Schemas → each provider's tool format. For local models:
  native tool calling where the model supports it (Qwen3, Llama 3.x, Gemma 3 via Ollama/LM Studio);
  otherwise a JSON-schema-constrained "tool router" turn (grammar/`format` output).
- **Token-lean tool exposure**: a step declares which servers/tools it may use; only those schemas
  are sent (tool schemas can cost thousands of tokens). Optional two-stage "tool search": send names
  + one-line descriptions, expand the chosen tool's full schema only.
- **Output trimming**: tool results are truncated/summarised by code (size cap, JSON field picking)
  before going back to the model.
- **Permissions**: per server and per tool: `ask` (default) / `allow` / `deny`; every call logged in
  the run timeline; secrets for servers in the keychain; stdio servers run with a clean env.

---

## 6. Token-saving strategy (the core product advantage)

1. **Code expands, LLM decides.** The model outputs a compact scene JSON
   (`narration, objects, start, action, end, camera?`). Rust expanders add everything deterministic:
   clip header, hands line, set/light, framing, RISK_GUARDS mitigations, physics guard, casting
   lines, style, "no text/no speech/9:16". (Exactly how `brief.py` already works — keep it in code.)
   Estimated saving vs. having the LLM write full prompts: ~70–80 % of output tokens.
2. **Static-first prompt layout + provider caching.** Pack rules (SCENARIO_GUIDE, ACCURACY_RULES…)
   are a fixed, versioned prefix marked cacheable → Anthropic prompt caching, OpenAI automatic prefix
   caching, Gemini implicit caching. Variable content (topic, project) last.
3. **Schema-constrained output** (JSON Schema / structured outputs / local grammar) → no format
   retries, no prose.
4. **Local-first drafting, cloud critique as a patch.** Local model drafts; the cloud reviewer
   receives the draft + verified-steps and returns only a JSON list of issues/patches, not a rewrite.
   Reviewer is skipped when local lint passes and the project's "review policy" allows.
5. **Deterministic lint before any LLM review** (hype words, CTA outside outro, missing end state,
   risky prompt triggers, casting gaps) — the existing `lint_veo_prompt`, `sanitize_hype`, casting
   checks run as code for free.
6. **No chat-history replay.** Each step gets only its inputs (stateless calls), never the whole
   conversation.
7. **Response cache** keyed by hash(model, pack version, inputs) in SQLite → resuming a stopped
   run costs 0; a finished or refused run forgets its replies, so writing again is new (ADR-0011).
8. **Budgets & ledger.** Per-step `max_tokens`, per-run budget, live token/cost meter per provider.
9. **Duplicate topic check by code** (fuzzy match over the topic log) before any LLM call.

---

## 7. Local LLMs on a 16 GB M2 Pro (and typical Windows PCs)

- Don't embed a runtime in v1: **detect** Ollama (`:11434`) / LM Studio (`:1234`) / custom URL; list
  models via their OpenAI-compatible `/v1/models`. Later option: bundled `llama-server` sidecar.
- Realistic on 16 GB unified memory (4-bit quants, leave ~5 GB for OS + app + workers):
  Qwen3 8B (good drafter, tool calling), Gemma 3 12B, Qwen3 14B (tight), Llama 3.1 8B.
  30B+ dense models: no. Qwen3-30B-A3B MoE: only very low quants, not recommended alongside TTS.
- Scheduler holds a **heavy-job lock**: LLM inference, TTS and (later) local video never run
  concurrently; ask Ollama to unload (`keep_alive: 0`) before media steps.

## 7b. Video generation
- v1: **Hand-off to Flow/Gemini (Veo)** screen — per-scene prompt cards with copy buttons, a
  "new chat for every scene" reminder, drag-and-drop import (= today's `shorts ekle`, incl. splitting
  merged extensions at hard cuts).
- Later, experimental: local **Wan 2.2 TI2V-5B** (Apache-2.0) through ComfyUI or Draw Things API.
  On 16 GB expect several minutes or more per few-second 720p clip; a worker plugin, not core.

---

## 8. Packaging, updates, licensing

- **Tauri bundler**: macOS `.dmg`/`.app` (aarch64; x64 optional), Windows NSIS `.exe` + `.msi` (x64,
  ARM64 later). GitHub Actions matrix build on tag.
- **Python worker**: not baked into the installer (keeps it ~15 MB). On first media use, the app
  downloads a pinned `python-build-standalone` + `uv`, then `uv sync` a locked worker env into the app
  data dir. Model weights (Kokoro) fetched from Hugging Face on demand with checksum.
- **FFmpeg**: fetched on first use from a pinned **LGPL** build that includes libass (libass is ISC),
  so subtitles burn in without GPL distribution obligations. Checksum-verified.
- **Signing**: macOS needs an Apple Developer ID ($99/yr) for notarization to avoid Gatekeeper
  warnings; Windows code signing optional (SmartScreen warns otherwise). Dev builds work unsigned.
  Only needed when distributing to others.
- **Auto-update**: `tauri-plugin-updater` with signed update manifests from GitHub Releases (Settings → Updates; ADR-0014).
- **Licences**: every bundled/fetched component must allow commercial use; a `THIRD_PARTY.md` and a
  licence check in CI. Veo/Gemini output terms remain the user's responsibility (UI reminder).

---

## 9. Repository layout (monorepo, Git from day one)

```
takeforge/
├─ apps/desktop/            Tauri app
│  ├─ src-tauri/            Rust: main.rs, commands, sidecar mgmt (Cargo workspace member)
│  └─ src/                  React 19 + TS + PanelUI (Vite)
├─ crates/
│  ├─ core/                 job graph, scheduler, events, budgets
│  ├─ providers/            LlmProvider + adapters (anthropic, openai, gemini, openai_compat, manual)
│  ├─ packs/                pack loader, template render, schema validation, expanders
│  └─ store/                SQLite migrations, cache, ledger, keychain
├─ workers/media/           Python 3.12 (uv): JSON-RPC server; tts/stt/assemble (ported from shorts)
├─ packs/youtube-short-howto/  rules.md, scenario.schema.json, risk_guards.toml, casting.toml, recipe.toml
├─ docs/                    ARCHITECTURE.md (this file), ADRs (docs/adr/NNNN-*.md)
├─ .github/workflows/       ci.yml (fmt, clippy, test, ruff, pytest), release.yml (tauri build matrix)
├─ .gitignore  .editorconfig  LICENSE  README.md  THIRD_PARTY.md
```

The existing `~/Documents/shorts` stays untouched and keeps working. Porting is copy-and-adapt into
`workers/media` + `packs/`, step by step.

---

## 10. Milestones

Re-planned 2026-12-12 by ADR-0008: the chat-first **Studio** milestone (design system, three-area
window, library, conversation with tool cards, CLI sessions, Takeforge MCP server) comes before the
rest of M1. M1's worker methods are reused as agent tools. Ordered items live in
[BACKLOG.md](BACKLOG.md).

- **M0 — Scaffold:** done (v0.0.1).
- **M1 — Shorts flow in the app (bridge):** the nine screens in [UX_SHORTS_FLOW.md](UX_SHORTS_FLOW.md)
  wrapping the legacy `shorts` package through the media worker; manual hand-off + one local
  OpenAI-compatible provider for scenario writing; Settings → Video engine health check; jobs list.
  Done = a full Short made end to end without opening a terminal. **Done 2026-12-18** (TF-00023,
  TF-00050); the testing phase with independent tester agents follows.
- **M2 — Native text pipeline:** provider adapters (Anthropic, OpenAI, Gemini BYOK), keychain,
  rules ported into `packs/`, Rust expanders, response cache, token ledger. Replaces the bridge
  for scenario/brief/check.
- **M3 — Media port:** TTS, fit/assemble, subtitles, mix, thumbnails, clip import moved into
  `workers/media`; first-run setup wizard downloads runtime pieces; no dependency on the legacy repo.
- **M4 — MCP host: removed (2026-12-24, TF-00108).** The user chose to work only through the LLM CLIs (claude, codex, agy), which bring their own tools; Takeforge does not host third-party MCP servers. See ADR-0013.
- **M5 — Windows parity + packaging:** the same media backends as macOS, signed installers, updater.
- **M6 — Extras:** more recipes (Reels/TikTok, carousel), local video (Wan 2.2) plugin.

## 11. Decisions (2026-12-11)
1. Name: **Takeforge** (no same-name GitHub repo or product found by web search; run an official
   trademark search before a public launch).
2. Repo: `~/Documents/myApplications/takeforge` (moved there 2026-12-11), **private** GitHub repo.
3. Stack: as in §2 (Tauri 2 + Rust core, React 19 + PanelUI UI since ADR-0009, on-demand Python worker).
4. App licence: proprietary; official releases are free to use, also commercially (LICENSE, TF-00174).
5. Branch model: see [GIT_WORKFLOW.md](GIT_WORKFLOW.md).

## 12. AI-native development
- `AGENTS.md` at the root is the single source of truth for any coding agent (Claude Code, Codex,
  Cursor…); `CLAUDE.md` only imports it.
- Every crate/package starts with a module doc that says *what it owns* and *what it must never do*.
- Decisions are ADRs (`docs/adr/NNNN-*.md`), so an agent can learn *why* without chat history.
- Product knowledge (rules, guards, schemas) lives in `packs/` as data with tests, never inside
  prompts scattered through code.

## 13. Performance budget
Hard rules in [PERFORMANCE.md](PERFORMANCE.md). Summary: idle app < 100 MB RSS, nothing heavy is
resident unless a step is running, one heavy job at a time, every child process has an idle timeout.
