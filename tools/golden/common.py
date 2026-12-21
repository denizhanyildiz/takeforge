"""Shared set-up for the golden-fixture generators (ADR-0011 §7).

Reads the legacy `shorts` package at $TAKEFORGE_LEGACY (default ~/Documents/shorts) and never
writes to it. The legacy folder is not a git repository, so each fixture records a SHA-256 over
its Python sources (`_legacy_hash`) instead of a commit hash. `rich` and `pydantic` are not
needed by the code we compare, so they are replaced by stubs.
"""
import hashlib
import json
import os
import pathlib
import sys
import types

LEGACY = pathlib.Path(os.environ.get("TAKEFORGE_LEGACY", "~/Documents/shorts")).expanduser()
REPO = pathlib.Path(__file__).resolve().parents[2]
PACK = REPO / "packs" / "youtube-short-howto"
GOLDEN = REPO / "crates" / "packs" / "tests" / "golden"

sys.path.insert(0, str(LEGACY))
_pkg = types.ModuleType("shorts")
_pkg.__path__ = [str(LEGACY / "shorts")]
sys.modules["shorts"] = _pkg
_console = types.ModuleType("shorts.console")
_console.warn = lambda *a, **k: None
sys.modules["shorts.console"] = _console
_models = types.ModuleType("shorts.models")
_models.Scenario = object
sys.modules["shorts.models"] = _models


def legacy_hash():
    h = hashlib.sha256()
    for f in sorted((LEGACY / "shorts").glob("*.py")) + [LEGACY / "settings.json"]:
        h.update(f.name.encode())
        h.update(f.read_bytes())
    return h.hexdigest()[:16]


def write_json(name, data):
    data = {"_legacy_hash": legacy_hash(), **data}
    (GOLDEN / name).write_text(json.dumps(data, ensure_ascii=False, indent=1), encoding="utf-8")
