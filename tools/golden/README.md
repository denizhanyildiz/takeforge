# Golden fixtures (ADR-0011 §7)

Parity fixtures are produced by running the **legacy** `shorts` package, never by hand.

```bash
TAKEFORGE_LEGACY=~/Documents/shorts python3 tools/golden/golden_lint.py     # lint.json
python3 tools/golden/golden_casting.py                                      # casting.json
python3 tools/golden/golden_expand.py                                       # expand.json
```

Fixtures land in `crates/packs/tests/golden/`; each carries `_legacy_hash`, a SHA-256 over the
legacy sources and `settings.json` (the legacy folder is not a git repository). The legacy
folder is only read. If a Rust test and a fixture disagree, one side has a bug: fix the Rust, or
regenerate the fixture with a note in the PR when the legacy was wrong.

`gen_pack_*.py` write the pack data files (`slop.toml`, `veo_lint.toml`, `risk_guards.toml`,
`casting.toml`, `expand.toml`) from the legacy constants. They were used once for the port; the
pack files are now the source of truth, so run them only to check that nothing drifted
(`git diff` must stay empty), never to overwrite deliberate pack edits.
The legacy rule texts in `packs/youtube-short-howto/rules/*.md` and `crates/packs/tests/golden/*.txt`
are written by `gen_pack_rules.py` (same rule: check that `git diff` stays empty).
