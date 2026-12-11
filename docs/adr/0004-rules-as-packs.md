# Product knowledge as versioned packs

Status: Accepted (2026-12-11)

## Context
The shorts pipeline proved that rules (accuracy, realism guards, casting) work best when code enforces them and the LLM writes only compact JSON.

## Decision
Rules, schemas, guards and recipes live in packs/ as Markdown/YAML/JSON Schema. Rust expanders turn compact LLM output into full prompts.

## Consequences
Fewer tokens per piece, testable rules, reviewable diffs.
