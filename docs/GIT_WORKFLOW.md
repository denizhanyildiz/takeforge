# Git workflow

## Long-lived branches

Protection rules are a convention that agents follow; GitHub enforces them only once the repo
is on GitHub Pro (see *Branch protection* below).


| Branch | Meaning | Who merges into it | Protection |
|---|---|---|---|
| `main` | Record of published versions only. Every commit is a tagged release (`vX.Y.Z`). | release manager, from `release` | no direct push, no force push, no deletion |
| `release` | **Production.** What users run. Work branches are cut from here. | tester agent, from `sandbox` after sign-off | PR required, no deletion |
| `sandbox` | **Tester environment.** The tester agent tests here. | developer agent, from `dev` (promotion PR) | PR required, no deletion |
| `dev` | **Development integration.** The developer agent tests here. | developer agent, `TF-` PRs | PR required, no deletion |

## Flow

```
release ──► TF-NNNNN ──PR (squash)──► dev ──PR (merge)──► sandbox ──PR (merge)──► release ──(on request)──► main + tag
            developer agent: implements, opens + merges both PRs     tester agent: tests, opens + merges
```

### Branch names
- Every work branch is **`TF-NNNNN`**: sequential, zero-padded to 5 digits, starting at `TF-00001`,
  never reused (fixes and hotfixes get a new number too).
- Next number = highest `TF-` number among all PR head branches and remote branches, plus one:
  `gh pr list --state all --limit 1000 --json headRefName -q '.[].headRefName'`.
- The branch name carries no description; the PR title does:
  `TF-00002 feat(worker): bridge to the legacy shorts pipeline`.

### Roles (autonomous — no questions to the user)
1. **Developer agent**
   - Cuts `TF-NNNNN` from `release`, implements, runs the full check suite (AGENTS.md), pushes.
   - Opens the PR into `dev` and **merges it itself** (squash, branch deleted).
   - Tests the integrated `dev` (full suite on a fresh checkout of `dev`). If green, opens the
     promotion PR `dev → sandbox` and **merges it itself** (merge commit). If red, fixes on a new
     `TF-` branch before promoting.
2. **Tester agent** — a *different* agent instance with a fresh context; never the developer.
   - Tests what is on `sandbox` in a clean worktree: full suite, the PR test plans, and a review of
     `git diff release..sandbox` against AGENTS.md (performance, licensing, provider terms, no-terminal).
   - **Pass:** opens `sandbox → release` with a sign-off in the PR body and merges it (merge commit).
   - **Fail:** files a GitHub issue (label `bug`, title prefix `[sandbox]`) with reproduction steps;
     the developer fixes it on a new `TF-` branch through `dev → sandbox` again. Nothing failing
     ever reaches `release`.
3. **Release → main + tag** happens only when the user asks for a published version.

### Fixes
There is no separate hotfix path: a fix is a new `TF-` branch from `release` and goes through
`dev → sandbox → release` like any other change, so it is tested twice.

### Merge commands (the long-lived branches must never be deleted)
- Work PR into `dev`: `gh pr merge <url> --squash --delete-branch` (deletes only the `TF-` branch).
- Promotion PRs (`dev → sandbox`, `sandbox → release`): `gh pr merge <url> --merge` — **never**
  `--delete-branch`, because the head branch is long-lived.
- The repository setting *Automatically delete head branches* stays **off**: with it on, merging a
  promotion PR deletes `dev` or `sandbox` (this happened once, on 2026-12-11, and was restored).
- After every promotion, check `git ls-remote --heads origin` still lists `dev`, `sandbox`,
  `release` and `main`.

### When agents stop and ask the user
Only for things the user must do or decide: credentials/sign-in, anything paid, destructive or
irreversible actions outside the repository, force-pushes or history rewrites, and publishing to
`main`. PRs, merges and promotions between `dev`, `sandbox` and `release` never need a question.

## Commits
[Conventional Commits](https://www.conventionalcommits.org/): `type(scope): summary` in the
imperative, ≤ 72 chars, body explains *why*. Add a `Refs: TF-NNNNN` trailer. Scopes = crate/package names (`core`, `providers`,
`mcp-host`, `packs`, `store`, `desktop`, `worker`, `ci`, `docs`). Small, single-purpose commits.

## Branch protection
`scripts/protect-branches.sh` applies the rules above with the GitHub API.
Note: GitHub enforces branch protection on **private** repos only on paid plans (GitHub Pro / Team).
GitHub Pro is free for students via the GitHub Student Developer Pack. On GitHub Free the script
reports this and the rules stay a team convention until the plan allows enforcement.
