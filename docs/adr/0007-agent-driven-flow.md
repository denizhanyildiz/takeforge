# Agent-driven branch flow with TF numbers

Status: Accepted (2026-12-11) — extends ADR-0005; promotion steps superseded by ADR-0010 (2026-12-12). TF numbers, autonomy and the independent tester still apply.

## Context
Development is done by AI agents. The user wants the dev → sandbox → release flow to run in the
background without being asked about every PR, and wants branch names that are short and ordered.

## Decision
Work branches are `TF-NNNNN` (sequential from `TF-00001`). The developer agent opens and merges
its own PR into `dev`, tests `dev`, and promotes `dev → sandbox`. A separate tester agent (fresh
context) tests `sandbox` and promotes `sandbox → release`, or files a bug. Agents ask the user only
for credentials, paid services, destructive actions outside the repo, history rewrites, or
publishing to `main`. Details in docs/GIT_WORKFLOW.md.

## Consequences
Fast, auditable flow (every step is a PR). Quality depends on the tester being independent of the
developer, so the tester never reuses the developer's context or working tree. Without GitHub Pro
the rules are not enforced by GitHub; agents enforce them by following this ADR.
