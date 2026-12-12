# Provider access only through allowed routes

Status: Accepted (2026-12-11) — amended by ADR-0008 (fourth route: personal CLI sessions)

## Context
Consumer chat plans (Claude Pro/Max, ChatGPT Plus, Gemini/Google One) are not licensed for use inside third-party apps; Anthropic and Google say so explicitly.

## Decision
Support three routes only

## Consequences
 user-supplied API keys (BYOK), local OpenAI-compatible servers, and a manual copy/paste hand-off adapter. No login/cookie/CLI-token reuse.:Fully within provider terms; the hand-off adapter keeps subscription users at zero API cost.
