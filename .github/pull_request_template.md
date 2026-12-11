## What & why
<!-- One paragraph. Link the issue. -->

## Target branch
- [ ] Work branch → `dev`
- [ ] Promotion `dev` → `sandbox` / `sandbox` → `release` / `release` → `main`
- [ ] Hotfix → `release`

## Checklist
- [ ] Branched from `release` (work branches) and follows Conventional Commits
- [ ] Tests added/updated; CI green
- [ ] No new resident memory or background process (docs/PERFORMANCE.md); numbers below if a hot path changed
- [ ] New third-party component recorded in THIRD_PARTY.md (commercial use allowed)
- [ ] Docs/ADR updated if behaviour or a decision changed

## Tester sign-off (promotions to `release` only)
<!-- Who tested which sandbox build, and the result. -->
