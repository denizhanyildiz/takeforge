# Git workflow

Single integration branch since 2026-12-12 (ADR-0010, replacing the dev → sandbox → release chain of
ADR-0005/0007, which took three PRs and two test rounds per change).

## Long-lived branches

Protection rules are a convention that agents follow; GitHub enforces them only once the repo
is on GitHub Pro (see *Branch protection* below).

| Branch | Meaning | Who merges into it | Protection |
|---|---|---|---|
| `main` | Record of published versions only. Every commit is a tagged release (`vX.Y.Z`). | release manager, from `release`, only when the user asks | no direct push, no force push, no deletion |
| `release` | **The product.** Every finished change lands here; work branches are cut from here. | developer agent, `TF-` PRs | PR required, no deletion |

There are no `dev` or `sandbox` branches any more.

## Flow

```
release ──► TF-NNNNN ──PR (squash)──► release ──► tester agent tests release
            developer agent                          pass → next backlog item
                                                     fail → [release] bug → new TF fix → tester again
release ──(only on the user's request)──► main + tag
```

### Branch names
- Every work branch is **`TF-NNNNN`**: sequential, zero-padded to 5 digits, starting at `TF-00001`,
  never reused (fixes get a new number too).
- Next number = highest `TF-` number among all PR head branches and remote branches, plus one:
  `gh pr list --state all --limit 1000 --json headRefName -q '.[].headRefName'`.
- The branch name carries no description; the PR title does:
  `TF-00002 feat(worker): bridge to the legacy shorts pipeline`.

### Roles (autonomous — no questions to the user)
1. **Developer agent**
   - Cuts `TF-NNNNN` from `release`, implements, runs the full check suite (AGENTS.md), pushes.
   - Opens the PR into `release`, waits for CI, and **merges it itself**
     (`gh pr merge <url> --squash --delete-branch`).
   - Then hands over to the tester and starts nothing new until the tester has answered.
2. **Tester agent** — one *different* agent instance with a fresh context; never the developer.
   - Tests `release` at the merged commit in a clean worktree: full suite, the PR's test plan, and a
     review of the PR's diff against AGENTS.md (performance, licensing, provider terms, no-terminal).
   - **Pass:** records it in PROGRESS.md (status *released*, commit tested, what was run) and
     development continues with the next backlog item.
   - **Fail:** files a GitHub issue (label `bug`, title prefix `[release]`) with reproduction steps.
     The developer fixes it on a new `TF-` branch into `release` and hands back to the tester.
     No new backlog item starts while a `[release]` bug is open.
3. **Release → main + tag** happens only when the user asks for a published version.

### Merge commands
- Work PR into `release`: `gh pr merge <url> --squash --delete-branch` (deletes only the `TF-` branch).
- After every merge, check `git ls-remote --heads origin` still lists `release` and `main`.

### When agents stop and ask the user
Only for things the user must do or decide: credentials/sign-in, anything paid, destructive or
irreversible actions outside the repository, force-pushes or history rewrites, and publishing to
`main`. PRs and merges into `release` never need a question.

## Commits
[Conventional Commits](https://www.conventionalcommits.org/): `type(scope): summary` in the
imperative, ≤ 72 chars, body explains *why*. Add a `Refs: TF-NNNNN` trailer. Scopes = crate/package names (`core`, `providers`,
`mcp-host`, `packs`, `store`, `desktop`, `worker`, `ci`, `docs`). Small, single-purpose commits.

## Branch protection
`scripts/protect-branches.sh` applies the rules above with the GitHub API.
Note: GitHub enforces branch protection on **private** repos only on paid plans (GitHub Pro / Team).
GitHub Pro is free for students via the GitHub Student Developer Pack. On GitHub Free the script
reports this and the rules stay a team convention until the plan allows enforcement.
