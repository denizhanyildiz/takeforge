## What & why
<!-- One paragraph. Link the issue. -->

## Target branch
- [ ] Work branch → `dev`
- [ ] Promotion `dev` → `sandbox` / `sandbox` → `release` / `release` → `main` (merge without deleting the head branch)

## Checklist
- [ ] `TF-NNNNN` branch cut from `release`; PR title starts with the TF number and follows Conventional Commits
- [ ] Tests added/updated; CI green
- [ ] No new resident memory or background process (docs/PERFORMANCE.md); numbers below if a hot path changed
- [ ] New third-party component recorded in THIRD_PARTY.md (commercial use allowed)
- [ ] Docs/ADR updated if behaviour or a decision changed

## Test plan
<!-- Exact commands/steps the tester agent runs on sandbox. -->

## Tester sign-off (sandbox → release only)
<!-- Tester agent: commit tested, commands run, results. -->
