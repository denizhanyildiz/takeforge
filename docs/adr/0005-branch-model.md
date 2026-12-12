# Branch model release/sandbox/dev with protected main

Status: Superseded by ADR-0010 (2026-12-12): `dev` and `sandbox` removed

## Context
The team needs separate developer, tester and production environments.

## Decision
Work branches from release, PR into dev; promote dev→sandbox→release; main records tagged releases. Details in docs/GIT_WORKFLOW.md.

## Consequences
Production-based branches stay clean; promotion PRs give an audit trail.
