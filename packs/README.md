# Packs

Product knowledge as data (ADR-0004). One folder per content type.

| File | Purpose |
|---|---|
| `pack.toml` | manifest: id, version, which files to load |
| `rules/*.md` | static instructions; `[prompts]` in `pack.toml` lists which files make each prompt, in order (cacheable prefix) |
| `scenario.schema.json` | the whole scenario; counts and the call-to-action rule are `[scenario]` in `pack.toml` |
| `scene.schema.json` | the compact JSON the model must return |
| `risk_guards.toml` | trigger → guard sentences appended by code |

Changing a pack bumps its `version`. The loader also hashes every file into `Pack::cache_version()`, so a forgotten bump still never reuses a reply built from older rules.

`rules/voice.md` lists the banned AI-tell phrases as text copied from the legacy `slop.py` catalog; TF-00061 moves that catalog to code and must regenerate this list.
