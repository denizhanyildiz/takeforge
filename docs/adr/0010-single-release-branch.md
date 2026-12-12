# Single release branch, one tester pass

Status: Accepted (2026-12-12) — supersedes the branch chain of ADR-0005 and the promotion steps of ADR-0007

## Context
Every change went `TF → dev → sandbox → release`: three PRs, a developer test of `dev` and a tester
test of `sandbox`, i.e. the same code was tested twice before it reached the product. For one user
and agent-driven development this was slower than it was safer. The user asked for a shorter flow.

## Decision
Only `release` (the product) and `main` (published versions) are long-lived. Work branches are cut
from `release` and squash-merged back into it after the full local suite and CI pass. A separate
tester agent (fresh context, never the developer) then tests `release`. Pass → the next backlog item
starts. Fail → a `[release]` bug; the developer fixes it on a new TF branch and hands back to the
tester; nothing new starts while such a bug is open. `dev` and `sandbox` were deleted.

## Consequences
One PR and one independent test per change. A bad change can sit on `release` until the tester
catches it; this is accepted because releases to users go through `main`, which is only updated on
the user's request after a tester pass. macOS CI runs only towards `main` and on manual runs; the
agents' full local suite runs on a Mac for every PR.
