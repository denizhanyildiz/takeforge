# Branch model release/sandbox/dev with protected main

Status: Accepted (2026-12-11)

## Context
The team needs separate developer, tester and production environments.

## Decision
Work branches from release, PR into dev; promote dev→sandbox→release; main records tagged releases. Details in docs/GIT_WORKFLOW.md.

## Consequences
Production-based branches stay clean; promotion PRs give an audit trail.
