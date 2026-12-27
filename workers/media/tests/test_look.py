"""The video's own style in the clip prompts (look.json, TF-00182)."""

import importlib
import json


def _brief(monkeypatch, root):
    import sys

    (root / "settings.json").write_text(json.dumps({"visual_style": "CHANNEL STYLE"}))
    monkeypatch.setenv("TAKEFORGE_SHORTS_ROOT", str(root))
    for name in [m for m in sys.modules if m.startswith("takeforge_worker.shorts.")]:
        monkeypatch.delitem(sys.modules, name)
    return importlib.import_module("takeforge_worker.shorts.brief")


def test_a_look_opens_the_prompt_and_replaces_the_channel_style(tmp_path, monkeypatch):
    brief = _brief(monkeypatch, tmp_path)
    (tmp_path / "look.json").write_text(json.dumps({"id": "anime", "look": "anime style."}))
    look = brief.job_look(tmp_path)
    prompt = brief.veo_full_prompt("One hand tilts the jug", 6, 1, 3, look=look)
    assert "CHANNEL STYLE" not in prompt
    assert prompt.index("anime style;") < prompt.index("One hand tilts")
    assert brief.VEO_PHYSICS in prompt


def test_no_or_damaged_look_keeps_the_prompt_as_it_was(tmp_path, monkeypatch):
    brief = _brief(monkeypatch, tmp_path)
    usual = brief.veo_full_prompt("One hand tilts the jug", 6, 1, 3)
    assert "CHANNEL STYLE" in usual and "Visual style" not in usual
    for text in (None, "{", "[]", '{"look": 5}', '{"id": "x"}'):
        if text is not None:
            (tmp_path / "look.json").write_text(text)
        assert brief.job_look(tmp_path) == ""
