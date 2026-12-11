# Packs

Product knowledge as data (ADR-0004). One folder per content type.

| File | Purpose |
|---|---|
| `pack.toml` | manifest: id, version, which files to load |
| `rules/*.md` | static instructions; sent as a cacheable prefix |
| `scene.schema.json` | the compact JSON the model must return |
| `risk_guards.toml` | trigger → guard sentences appended by code |

Changing a pack bumps its `version`, which invalidates cached responses that used it.
