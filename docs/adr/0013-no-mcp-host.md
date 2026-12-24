# No MCP host: models only through the LLM CLIs

Status: Accepted (2026-12-24) — decided by the user; replaces milestone M4 and ARCHITECTURE §5

## Context
M4 planned Takeforge as an MCP host: the user adds third-party MCP servers and any model (cloud
API or local) calls their tools, with permissions and a tool bridge. TF-00102 (rmcp sessions for
local servers) and TF-00103 (Settings → MCP servers) were built on 2026-12-24. The next steps
needed a multi-turn tool loop in every provider adapter and a change to the CLI rule (ADR-0008:
the user's CLI runs with no tools) so the user's own `claude` could see those servers.

The user has no API keys and works through their own CLI plans (claude, codex, agy), which bring
their own tools and MCP support.

## Decision
Takeforge does not host third-party MCP servers. The `mcp-host` crate, Settings → MCP servers and
the `rmcp` dependency are removed (TF-00108). The permission rules the CLI route already uses for
Takeforge's own tools (`Decision`, `PermissionPolicy`) move into the desktop app. Work continues
on making the three CLIs equal (TF-00109).

## Consequences
- Less code and no `rmcp`/process-wrap dependencies; nothing user-facing is lost (the MCP page
  was never wired into a run).
- Takeforge's own MCP server for the CLI route (the tool cards in the chat) is unaffected.
- Coming back means restoring TF-00102/00103 from Git history (#131, #132).
