"""The log of made videos (produced_topics.json) survives damage and an interrupted write."""

import importlib
import json
import sys

import pytest


@pytest.fixture
def topics(tmp_path, monkeypatch):
    (tmp_path / "settings.json").write_text("{}")
    monkeypatch.setenv("TAKEFORGE_SHORTS_ROOT", str(tmp_path))
    names = [f"takeforge_worker.shorts.{n}" for n in ("config", "topics")]
    for name in names:
        monkeypatch.delitem(sys.modules, name, raising=False)
    yield importlib.import_module(names[1])
    for name in names:
        sys.modules.pop(name, None)


def logged(topics):
    return [t["topic"] for t in json.loads(topics.TOPICS_LOG.read_text(encoding="utf-8"))]


def test_a_topic_is_added_once_and_the_others_stay(topics):
    for topic in ("Çay", "Rice", " rice "):
        topics.append_topic(topic)
    assert logged(topics) == ["Çay", "Rice"]


@pytest.mark.parametrize("damage", [b'[{"topic": "Rice"}, {"to', b"", b"{}", b"\xff\xfe"])
def test_a_damaged_log_is_kept_aside(topics, damage):
    topics.TOPICS_LOG.write_bytes(damage)
    topics.append_topic("Tea")
    assert logged(topics) == ["Tea"]
    (aside,) = topics.TOPICS_LOG.parent.glob("produced_topics.damaged-*.json")
    assert aside.read_bytes() == damage


def test_a_stopped_write_leaves_the_log_as_it_was(topics, monkeypatch):
    topics.append_topic("Rice")

    def stop(*_args):
        raise OSError("disk full")

    monkeypatch.setattr(topics.os, "replace", stop)
    with pytest.raises(OSError, match="disk full"):
        topics.append_topic("Tea")
    assert logged(topics) == ["Rice"]


def test_the_hands_text_does_not_describe_a_person_in_a_scene():
    """The same rule as the app's `Casting::uncovered`."""
    from takeforge_worker.shorts.casting import uncovered

    data = {
        "visual_bible": {"hands": "the hands of one young woman"},
        "scenes": [{"veo_prompt": "A woman smiles. One finger points."}],
    }
    assert list(uncovered(data, "gloved hands")) == ["woman"]
    assert set(uncovered(data)) == {"woman", "finger"}


def test_what_a_prompt_keeps_out_of_the_picture_is_not_cast():
    from takeforge_worker.shorts.brief import cast_line, hands_line
    from takeforge_worker.shorts.casting import entities_in
    from takeforge_worker.shorts.realism import scene_guards

    assert entities_in("No people, no hands. No visible hands or pets.") == {}
    assert entities_in("No people, hands or pets. No  man, woman, or child. No human hands.") == {}
    assert list(entities_in("No lid and hands hold the pot.")) == ["hand", "pot"]
    for text in ("No people or hands.", "No visible hands."):
        assert hands_line(text, "slim") == "" and scene_guards(text) == []
    assert "slim" in hands_line("No people, one hand waves.", "slim")
    assert list(entities_in("No people, one hand holds a jar.")) == ["hand", "jar"]
    bible = {"people": "two old men", "pump": "a green pump"}
    assert "old men" in cast_line("People wait.", bible)
    assert cast_line("The pump runs. No people.", bible) == (
        " Exact look: the pump is a green pump; identical in every scene."
    )


def test_the_same_topic_is_logged_once_for_each_channel(topics):
    for channel in (None, "c1", "c1", "c2"):
        topics.append_topic("Tea", channel=channel)
    assert [t.get("channel") for t in topics.load_topics()] == [None, "c1", "c2"]
