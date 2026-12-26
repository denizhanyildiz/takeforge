"""Subtitles come from the script's words and Kokoro's own timing (TF-00156), on every system."""

import json
import sys
from types import SimpleNamespace

import pytest


@pytest.fixture
def subs(tmp_path, monkeypatch):
    """The real module over an empty data folder; the console is a stand-in (no rich in CI)."""
    (tmp_path / "settings.json").write_text("{}")
    monkeypatch.setenv("TAKEFORGE_SHORTS_ROOT", str(tmp_path))
    import importlib

    names = ("config", "console", "subtitles")
    for name in names:
        monkeypatch.delitem(sys.modules, f"takeforge_worker.shorts.{name}", raising=False)
    monkeypatch.setitem(
        sys.modules, "takeforge_worker.shorts.console", SimpleNamespace(log=lambda *_a: None)
    )
    yield importlib.import_module("takeforge_worker.shorts.subtitles")
    for name in names:
        sys.modules.pop(f"takeforge_worker.shorts.{name}", None)


def tok(text, space, start=None, end=None, read=None):
    """A Kokoro token; ``read`` is how it is spoken (its text when that has letters or digits)."""
    said = read or ("wun" if any(c.isalnum() for c in text) else text)
    return SimpleNamespace(text=text, whitespace=space, phonemes=said, start_ts=start, end_ts=end)


def test_tokens_become_the_scripts_words(subs):
    tokens = [
        tok("cups", "", 1.0, 1.6),
        tok(";", " ", 1.6, 1.7),
        tok("—", " ", 1.7, 1.8),
        tok("$", ""),  # Kokoro gives a currency sign no time
        tok("5.50", " ", 1.8, 2.5),
        tok('"', "", 2.5, 2.6),
        tok("rule", "", 2.6, 3.0),
        tok('"', " ", 3.0, 3.1),
        tok("+", " ", 3.1, 3.4, read="plus"),
    ]
    assert subs.spoken_words(tokens) == [
        [1.0, 1.6, "cups;"],
        [1.8, 2.5, "$5.50"],
        [2.6, 3.0, '"rule"'],
        [3.1, 3.4, "+"],
    ]
    assert subs.spoken_words(None) == []


def dialogue(job):
    lines = (job / "subtitles.ass").read_text(encoding="utf-8").splitlines()
    return [line for line in lines if line.startswith("Dialogue:")]


def test_the_recorded_times_and_spelling_reach_the_file(subs, tmp_path):
    words = [[0.5, 0.9, "Froth"], [0.9, 1.4, "{\\b1}milk."]]
    (tmp_path / "words.json").write_text(json.dumps(words))
    subs.make_subs(tmp_path, ["ignored"], [2.0])
    first, second = dialogue(tmp_path)
    assert first.startswith("Dialogue: 0,0:00:00.50,0:00:00.90,")
    assert second.startswith("Dialogue: 0,0:00:00.90,0:00:01.40,")
    assert "FROTH" in first and "B1MILK" in second and "{\\b1}" not in second.lower()


@pytest.mark.parametrize(
    "record",
    [None, "not json", '[["x"]]', "[]", '[[NaN, 1, "x"]]', '[[-2, 1, "x"]]', '[[3, 1, "x"]]'],
)
def test_an_older_recording_gets_estimated_times_inside_each_scene(subs, tmp_path, record):
    if record is not None:
        (tmp_path / "words.json").write_text(record)
    subs.make_subs(tmp_path, ["one two", "three"], [2.0, 1.0])
    assert len(dialogue(tmp_path)) == 3
    words = subs.estimated_words(["one two", "three"], [2.0, 1.0])
    assert [w for *_, w in words] == ["one", "two", "three"]
    assert words[0][0] == 0 and words[1][1] <= 2.0 and words[2][0] == 2.0 and words[2][1] <= 3.0


def test_the_srt_breaks_at_sentences_and_at_42_characters(subs, tmp_path):
    text = "Warm the mug. Then pour slowly until the milk is just below the rim"
    words = [[i * 0.5, i * 0.5 + 0.4, w] for i, w in enumerate(text.split())]
    (tmp_path / "words.json").write_text(json.dumps(words))
    subs.make_subs(tmp_path, ["ignored"], [9.0])
    cues = (tmp_path / "captions.srt").read_text(encoding="utf-8").strip().split("\n\n")
    assert cues[0] == "1\n00:00:00,000 --> 00:00:01,400\nWarm the mug."
    assert cues[1].splitlines()[2] == "Then pour slowly until the milk is just"
    assert cues[2] == "3\n00:00:05,500 --> 00:00:06,900\nbelow the rim"
    assert subs.srt([(3661.042, 3662.5, "Hi.")]) == "1\n01:01:01,042 --> 01:01:02,500\nHi.\n\n"
