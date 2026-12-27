# Packs

Product knowledge as data (ADR-0004). One folder per content type.

| File | Purpose |
|---|---|
| `pack.toml` | manifest: id, version, which files to load |
| `rules/*.md` | static instructions; `[prompts]` in `pack.toml` lists which files make each prompt, in order (cacheable prefix) |
| `scenario.schema.json` | the whole scenario; counts and the call-to-action rule are `[scenario]` in `pack.toml` |
| `risk_guards.toml` | trigger → guard sentences appended by code |
| `slop.toml` | anti-slop rules: hype removal, banned AI-tell phrases, thresholds, messages |
| `casting.toml` | casting: categories (words, attributes to decide, `ask_always` for living beings), ignored words, the channel's default presenter hands |
| `expand.toml` | expanders: the channel's defaults (style, physics, hands, set, camera, framing, clip lengths) and every sentence code adds around a scene, plus the brief text |
| `looks.toml` | visual styles a video can have: name and the sentence that opens every clip prompt |
| `languages.toml`, `rules/language.md` | languages a video can be made in: voice length, subscribe words, on-screen words, and what the writer is told for a language other than English |
| `rules/repair.md` | what the writer is told when the accuracy check finds problems in its scenario |
| `review.schema.json`, `verify.schema.json` | the shape of the reviewer's patches and the accuracy verdict |
| `rules/ideas.md`, `ideas.schema.json` | topic ideas for the New video screen and their shape |
| `veo_lint.toml` | video-prompt realism lint: patterns, word limit, messages |

Changing a pack bumps its `version`. The loader also hashes every file into `Pack::cache_version()`, so a forgotten bump still never reuses a reply built from older rules.

`rules/voice.md` ends with the banned AI-tell list generated from `slop.toml`; a test fails when the two differ, so change `slop.toml` first and copy `Lint::banned_phrases_text()` into `voice.md`.
