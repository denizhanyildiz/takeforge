#!/usr/bin/env bash
# Apply the branch rules from docs/GIT_WORKFLOW.md to the GitHub repo with a repository ruleset.
# Usage: scripts/protect-branches.sh OWNER/REPO
# Requires: gh (authenticated). Private repos need GitHub Pro/Team for rules to be enforced.
set -euo pipefail

repo="${1:?usage: $0 OWNER/REPO}"

read -r -d '' ruleset <<'JSON' || true
{
  "name": "protected-flow-branches",
  "target": "branch",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["refs/heads/main", "refs/heads/release", "refs/heads/sandbox", "refs/heads/dev"], "exclude": [] } },
  "rules": [
    { "type": "deletion" },
    { "type": "non_fast_forward" },
    { "type": "pull_request", "parameters": {
        "required_approving_review_count": 0,
        "dismiss_stale_reviews_on_push": true,
        "require_code_owner_review": false,
        "require_last_push_approval": false,
        "required_review_thread_resolution": true } },
    { "type": "required_status_checks", "parameters": {
        "strict_required_status_checks_policy": false,
        "required_status_checks": [
          { "context": "UI (check + build)" },
          { "context": "Rust (macos-14)" },
          { "context": "Rust (windows-latest)" },
          { "context": "Python worker (macos-14)" },
          { "context": "Python worker (windows-latest)" } ] } }
  ]
}
JSON

if echo "$ruleset" | gh api -X POST "repos/$repo/rulesets" --input - >/dev/null 2>err.log; then
  echo "Ruleset applied to main, release, sandbox, dev."
else
  echo "Could not apply the ruleset:" >&2; cat err.log >&2
  echo "If this is a private repo on GitHub Free, enforcement needs GitHub Pro (free for students)." >&2
  rm -f err.log; exit 1
fi
rm -f err.log
