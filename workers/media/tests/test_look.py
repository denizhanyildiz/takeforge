"""The video's own style in the clip prompts (look.json, TF-00182)."""

import importlib
import json


def _brief(monkeypatch, root, style="CHANNEL STYLE"):
    import sys

    camera = "medium close-up from about 30 degrees above counter height, the action filling"
    settings = {"visual_style": style, "default_camera": camera}
    (root / "settings.json").write_text(json.dumps(settings))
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


def test_a_factory_scene_gets_no_kitchen_food_or_second_camera(tmp_path, monkeypatch):
    """TF-00188: the fixed texts were written for cooking videos."""
    old = (
        "photorealistic cinematic video, real modern kitchen, soft natural window light, subtle "
        "handheld camera movement, documentary food-cinematography look, vertical 9:16 framing"
    )
    brief = _brief(monkeypatch, tmp_path, old)
    for scene in (
        "Close-up, static camera. A steel blade cuts a glowing glass drop from a stream",
        "Close-up. The two halves of the mold close around the glowing glass",
        "A worker scores the glass tube and snaps it",
    ):
        prompt = brief.veo_full_prompt(scene, 8, 4, 7, setting="a glass bottle factory")
        for word in ("kitchen", "food", "handheld", "knife", "counter"):
            assert word not in prompt
    for scene in ("Hands are cutting a tomato", "She cuts the onion in half", "A saw slices wood"):
        assert "never holds a second blade" in brief.veo_full_prompt(scene)
    assert "existing cuts" in brief.veo_full_prompt("The two halves separate slowly")


def test_a_style_the_user_wrote_is_left_alone(tmp_path, monkeypatch):
    own = "moody noir in my real modern kitchen, subtle handheld camera movement, grain"
    assert own in _brief(monkeypatch, tmp_path, own).veo_full_prompt("A hand waves")
