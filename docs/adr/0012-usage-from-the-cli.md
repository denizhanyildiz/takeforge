# Usage readout from the user's own CLI

Status: Accepted (2026-12-19) — decided by the user; amends AGENTS.md non-negotiable 2 and the
"status only" wording of ADR-0008

## Context
Settings → Connected models (TF-00071) should show how much of their subscription the user has
used. Provider APIs do not expose that to a third-party app, but the user's own CLIs print it:
`claude -p "/usage" --output-format json` (session and weekly percent used, reset time) and
`agy -p "/usage"` (weekly limit remaining, reset time). Both were tried on 2026-12-19: no model
turn runs (Claude reports 0 turns, 0 tokens), so the call is free and quick. Until now Takeforge
asked a CLI only whether it was signed in and discarded the rest of its output (ADR-0008).

## Decision
Takeforge may run a CLI's own usage readout, in the same way it already starts the CLI for a
conversation (the user's own, unmodified, signed-in binary; no credentials read, stored or passed;
token variables scrubbed). From the output it keeps exactly three things per meter — a label, a
percent used and a reset time — and drops everything else (per-project breakdowns, tips, account
or workspace text). It runs only when the user opens the screen or presses Refresh, never on a
timer, and its result is not written to disk.

A tool without a known headless usage readout (Codex today) shows "usage not available here"
instead of a guess. If a CLI changes its output so no meter parses, the screen shows no meters
rather than wrong ones (parsers ignore lines that do not match, and are tested on real output).

## Consequences
- AGENTS.md rule 2 is reworded: status *and* the usage meters, still never credentials or other
  output.
- The parsers depend on the CLIs' human-readable text, which they may change; the tests pin the
  formats seen on 2026-12-19 and a change shows up as an empty meter list, not as an error.
- Still personal-build only (the route is behind the `personal-cli` feature, ADR-0008).
- Takeforge never shows plan names or prices: it does not read them.
