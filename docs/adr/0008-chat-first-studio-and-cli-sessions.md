# Chat-first studio and personal CLI sessions

Status: Accepted (2026-12-12) — amends ADR-0003 and AGENTS.md non-negotiable 2; refines ADR-0006

## Context
The M1 screens turned Takeforge into a wizard of plain forms, and Settings showed developer plumbing
(legacy pipeline folder, Python path). That is not the product the user asked for. The user's
vision: a desktop studio where they **talk to an AI** about the video, the way one talks to Claude in
a chat, and the app does the work; a **library** of every video made so far; and the AI should come
from the subscriptions the user already pays for (Claude, ChatGPT), or from local models only.

Provider research (2026-12-12, primary sources):
- Anthropic, Claude Code *Legal and compliance*: claude.ai login is meant for ordinary use of Claude
  Code and Anthropic's own apps; third-party developers may not offer claude.ai login in their
  products or collect, store or intermediate claude.ai credentials or tokens; the binary must not
  be modified; nothing prevents an **end user from signing in to the unmodified Claude Code binary
  with their own subscription**. Plan limits assume ordinary, individual use. Open point: the docs
  call `claude -p` the Agent SDK CLI and tell developers building products to use API keys; a
  personal, non-distributed app is not addressed explicitly.
- OpenAI, Codex docs: `codex exec` is documented for scripts and pipelines and reuses the saved
  sign-in (ChatGPT login allowed, marked advanced; API keys recommended for CI); `~/.codex/auth.json`
  must be treated like a password. No rule against a local front end was found.
- Google, Gemini CLI terms: using its backing services through third-party software is a violation.
- Anthropic *linked billing* (beta): a "Connect Claude" OAuth button for **Console (API)**
  organisations, billed per API use; subscriptions cannot be linked. Needs an OAuth app, review and
  probably a small server; a candidate route if Takeforge is ever distributed.

## Decision

### 1. Product shape: a chat-first studio
One window, three areas:
- **Library** (left): every video made, with thumbnail, status and date; opening one plays it or
  continues it.
- **Conversation** (centre): the user talks to the agent. Scenario, cast form, quality report,
  narration, clip cards and the final video arrive as **cards in the conversation** that the user
  approves or edits in place.
- **Stage** (right): the live state of the current video — scenes, clips, preview player.

The pipeline steps of UX_SHORTS_FLOW.md stay (same rules, same worker methods) but become **tools
the agent calls** and cards it shows, not separate wizard screens. Takeforge exposes those tools to
the agent as an MCP server over stdio. Every tool that changes a job still goes through the
validators and gates in `packs/` and the worker; the agent cannot skip the casting gate.

Developer plumbing is never shown in the main UI: the legacy pipeline location is auto-detected
and lives under an *Advanced* section until M3 removes the bridge.

### 2. Model routes (four)
1. **Local** — any OpenAI-compatible localhost server (Ollama, LM Studio, …), auto-detected.
2. **API key (BYOK)** — Anthropic, OpenAI, Gemini; key in the OS keychain.
3. **Manual hand-off** — copy prompt → paste answer back.
4. **CLI session (personal builds only)** — Takeforge runs the user's own, **unmodified**,
   officially installed `claude` (Claude Code) or `codex` CLI through its documented
   non-interactive interface (`claude -p` with stream-JSON, `codex exec` with JSON output) and shows
   the conversation in its own UI. The user never sees a terminal.

Guardrails for route 4 (enforced in code review, tested where possible):
- The binary is never modified, patched or bundled; Takeforge only starts it as a child process.
- Sign-in happens **only** through the CLI's own login flow (started from a Takeforge button,
  completed in the provider's browser page). Takeforge never reads, copies, stores, logs or forwards
  the CLI's credentials (keychain items, `~/.claude*`, `~/.codex/auth.json`) and never sets token
  environment variables for it.
- Off by default; enabled in Settings with a plain note that it uses the user's own plan and is for
  personal use.
- Compiled only into personal builds (a Cargo feature, default on for local builds, **off for any
  build given to other people**). Before Takeforge is distributed, route 4 is removed from that
  build or replaced by API keys / linked billing.
- Gemini CLI is not supported (its terms forbid it); Gemini is available through route 2.
- Re-check the providers' terms before each `main` release; if they forbid this use, route 4 is
  removed.

### 3. Design is a discipline, not an afterthought
UI work follows a written design system (tokens, components, motion) and is produced or reviewed by
a dedicated UI-designer agent defined in the repository. Every new screen is prototyped and approved
by the user before it is coded.

### Amendment 2026-12-14 (TF-00042): Gemini through the Antigravity CLI
The user asked for Gemini in the conversation. Google's Antigravity terms (§6) and FAQ, read on
this date, permit running the **unmodified** `agy` in headless mode and behind a third-party UI;
they forbid using its sign-in inside other software, modifying the runtime, using it as a raw
model proxy, and sharing entitlements. Route 4 therefore also covers `agy`, under the same
guardrails, with every acting tool denied by session settings. The Gemini CLI stays excluded.
Google may use interactions to improve its products unless the user turns that off.

### Amendment 2026-12-14 (TF-00016): the app's tools
Claude Code turns get the Takeforge MCP server and nothing else (`--tools ""`,
`--strict-mcp-config`). Because `--safe-mode` would also disable MCP, such turns use
`--setting-sources=` and `--disable-slash-commands` with auto memory off, so the user's hooks,
rules and skills stay out. The CLI's own permission prompt is bypassed for these tools only
(`--allowedTools mcp__takeforge`); Takeforge asks the user itself, inside the app.

### Amendment 2026-12-16 (TF-00043): the app's tools for Codex and Gemini
Antigravity reads the Takeforge MCP server from a plugin folder written into Takeforge's own
working folder (no file of the user's is changed). Session settings allow that server's tools only;
commands, file reads and writes and web reads stay denied, so the tool arguments are written into
the instructions. Codex gets the server through per-turn `-c` overrides, with its own approval set
to `approve` for this server because a headless run cannot answer it; Takeforge asks the user
itself. Unlike Claude Code, neither CLI is told to ignore the user's own settings, so servers or
allow rules the user set up there still apply.

## Consequences
- Matches the user's vision: conversation-driven, subscription-backed, local-only possible.
- MCP moves from M4 to the front (Takeforge as an MCP **server** for the agent first; hosting
  third-party MCP servers stays later).
- The wizard screens of M1 are re-skinned into cards; the worker and Rust commands are reused.
- Route 4 relies on the providers' current wording and on the build never being distributed; it is
  a deliberate, documented risk owned by the user.
- The no-terminal rule (ADR-0006) still holds: installing and signing in to a CLI are buttons with
  progress and actionable errors.
