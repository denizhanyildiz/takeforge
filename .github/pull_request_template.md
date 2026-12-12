## What & why
<!-- One paragraph. Link the issue. -->

## Target branch
- [ ] Work branch → `release` (squash, delete the TF branch)
- [ ] `release` → `main` (only on the user's request; merge without deleting `release`)

## Checklist
- [ ] `TF-NNNNN` branch cut from `release`; PR title starts with the TF number and follows Conventional Commits
- [ ] Tests added/updated; CI green
- [ ] No new resident memory or background process (docs/PERFORMANCE.md); numbers below if a hot path changed
- [ ] New third-party component recorded in THIRD_PARTY.md (commercial use allowed)
- [ ] Docs/ADR updated if behaviour or a decision changed

## Test plan
<!-- Exact commands/steps the tester agent runs on release after the merge. -->
