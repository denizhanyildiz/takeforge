# Clip prompts are built in one place: the media worker

Status: Accepted (2026-12-29); amends ADR-0004 and ADR-0011 (Rust expanders)

## Context
The code that turns a compact scene into the full clip prompt existed twice: in the worker
(`shorts/brief.py`, `shorts/realism.py`), which the app uses, and as a Rust port
(`packs::expand`, `packs::guards` with `expand.toml` and `risk_guards.toml`, TF-00060/00063), which
nothing called. Changes such as visual styles (TF-00182) and prompts that fit any place (TF-00188)
went into the worker, so the two had already grown apart, while the Rust tests still passed.

## Decision
The Rust port, its two pack files and their fixtures are removed (TF-00198). The worker builds clip
prompts and the brief, next to the narration lengths they depend on. The rules for the *writer* stay
in the pack. With them go other parts nothing called: the `manual` provider (copy and paste is a
screen, not a provider), streaming in the API adapters, and the legacy command-line steps.

## Consequences
- One place to change a clip prompt.
- The sentences the worker adds are in Python, not in the pack. A second content type that needs
  other sentences has to move them to the pack first.
- Streaming for an API-key route comes back from Git history if a screen needs it.
