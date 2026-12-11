# Git workflow

## Long-lived branches

| Branch | Meaning | Who merges into it | Protected |
|---|---|---|---|
| `main` | Record of published versions only. Every commit is a tagged release (`vX.Y.Z`). | release manager, from `release` | yes — no direct push, no force push, no deletion |
| `release` | **Production.** What users run. Work branches are cut from here. | from `sandbox` after tester sign-off; hotfixes | yes — PR + passing CI required |
| `sandbox` | **Tester environment.** Builds from here go to testers. | from `dev` (promotion PR) | yes — PR + passing CI required |
| `dev` | **Development integration.** Developer tests run here. | work-branch PRs | yes — PR + passing CI required |

## Flow

```
release ──► feat/<slug> ──PR (squash)──► dev ──PR (merge)──► sandbox ──PR (merge)──► release ──PR──► main + tag
   ▲                                                                                     │
   └───────────────────────────── hotfix/<slug> (from release, PR into release) ─────────┘
                                   then back-merge release → sandbox → dev
```

1. **Start work from `release`:** `git switch release && git pull && git switch -c feat/<slug>`.
   Starting from production keeps every work branch free of unreleased, untested code.
2. **One branch per piece of work.** Prefixes: `feat/`, `fix/`, `perf/`, `refactor/`, `docs/`,
   `test/`, `chore/`, `ci/`, `hotfix/`. Slugs are kebab-case: `feat/provider-anthropic`.
3. **PR into `dev`**, squash-merged. CI (fmt, lint, tests, build) must pass. Delete the branch after merge.
4. **Promote `dev` → `sandbox`** with a PR titled `promote: dev → sandbox (YYYY-MM-DD)`; testers
   test the sandbox build.
5. **Promote `sandbox` → `release`** after tester sign-off (checklist in the PR).
6. **Publish:** PR `release` → `main`, then tag `vX.Y.Z` on `main`; the release workflow builds the
   signed installers from that tag.
7. **Hotfix:** branch from `release`, PR into `release`, then back-merge `release` into `sandbox` and `dev`.

## Commits
[Conventional Commits](https://www.conventionalcommits.org/): `type(scope): summary` in the
imperative, ≤ 72 chars, body explains *why*. Scopes = crate/package names (`core`, `providers`,
`mcp-host`, `packs`, `store`, `desktop`, `worker`, `ci`, `docs`). Small, single-purpose commits.

## Branch protection
`scripts/protect-branches.sh` applies the rules above with the GitHub API.
Note: GitHub enforces branch protection on **private** repos only on paid plans (GitHub Pro / Team).
GitHub Pro is free for students via the GitHub Student Developer Pack. On GitHub Free the script
reports this and the rules stay a team convention until the plan allows enforcement.
