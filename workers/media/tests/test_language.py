# ruff: noqa: RUF001 (Turkish and Russian letters are the point)
"""A video in another language (language.json, TF-00183): text, voice times, font, labels."""

import importlib
import itertools
import json
import sys
import tomllib
from pathlib import Path

import pytest

from takeforge_worker import carousel

PACK = Path(__file__).resolve().parents[3] / "packs" / "youtube-short-howto" / "languages.toml"
RECORDS = {r["id"]: r for r in tomllib.loads(PACK.read_text(encoding="utf-8"))["language"]}
EMPTY = dict.fromkeys(("font", "words"), "")


@pytest.fixture
def shorts(tmp_path, monkeypatch):
    (tmp_path / "settings.json").write_text("{}")
    (tmp_path / "fonts").mkdir()
    monkeypatch.setenv("TAKEFORGE_SHORTS_ROOT", str(tmp_path))
    for name in [m for m in sys.modules if m.startswith("takeforge_worker.shorts.")]:
        monkeypatch.delitem(sys.modules, name)
    return lambda name: importlib.import_module(f"takeforge_worker.shorts.{name}")


def _scenario(line):
    return {
        "title": line,
        "description": line,
        "scenes": [{"narration": line}],
        "outro": {"narration": line},
    }


def test_no_or_damaged_file_means_english(shorts, tmp_path):
    lang = shorts("language")
    for text in (None, "{", "[]", "{}", '{"id": 5}', '{"id": "tr", "font": 1}'):
        if text is not None:
            (tmp_path / "language.json").write_text(text)
        assert lang.job_language(tmp_path) == {}
    (tmp_path / "language.json").write_text(json.dumps({**EMPTY, **RECORDS["tr"]}))
    assert lang.job_language(tmp_path)["banner"] == "BEĞEN VE ABONE OL"


def test_good_words_of_another_language_are_kept(shorts):
    slop = shorts("slop")
    line = "Le secret : une pâte froide, voilà."
    french = slop.sanitize_hype({**_scenario(line), "language": RECORDS["fr"]})
    assert french["scenes"][0]["narration"] == line
    assert slop.slop_findings(french) == []
    english = slop.sanitize_hype(_scenario(line))
    assert "secret" not in english["scenes"][0]["narration"]


@pytest.mark.parametrize("id", ["tr", "es", "fr", "ru"])
def test_the_outro_asks_to_subscribe_in_the_videos_language(shorts, id):
    render, record = shorts("render"), RECORDS[id]
    data = {**_scenario("x"), "language": record}
    assert render.build_outro(data, "T")["narration"] == record["outro"]
    data["outro"]["narration"] = record["outro"] + " !"
    assert render.build_outro(data, "T")["narration"] == record["outro"] + " !"
    assert "subscribe" in render.build_outro(_scenario("x"), "T")["narration"]


def test_words_share_the_sentence_in_order_with_a_rest_after_a_comma(shorts):
    words = shorts("language").timed_words("Suyu kaynat, sonra — yumurtayı koy.", 4.0)
    assert [w for _, _, w in words] == ["Suyu", "kaynat,", "sonra", "yumurtayı", "koy."]
    assert words[0][0] == 0 and words[-1][1] == pytest.approx(4.0)
    assert all(a[1] == pytest.approx(b[0]) for a, b in itertools.pairwise(words))
    assert words[1][1] - words[1][0] > words[3][1] - words[3][0]


def test_turkish_capitals_and_the_font_for_russian(shorts, tmp_path):
    lang = shorts("language")
    assert lang.upper("pişirin ılık", RECORDS["tr"]) == "PİŞİRİN ILIK"
    assert lang.upper("mix", {}) == "MIX"
    assert lang.font_name(RECORDS["tr"], "Poppins") == "Poppins"
    assert lang.font_name(RECORDS["ru"], "Poppins") == "Montserrat"
    assert (tmp_path / "fonts" / "Montserrat-Bold.ttf").stat().st_size > 100_000


def test_a_line_without_words_is_named(shorts, tmp_path, monkeypatch):
    pytest.importorskip("numpy")
    pytest.importorskip("soundfile")
    tts = shorts("tts")
    monkeypatch.setitem(tts.CFG, "voice", "af_bella")
    monkeypatch.setattr(tts, "_foreign", lambda _lang, _voice: lambda _text: [])
    with pytest.raises(shorts("language").VoiceError, match="Scene 1 has no words"):
        tts.make_voice([{"narration": "... !"}], tmp_path, RECORDS["es"])


def test_viewers_are_told_that_the_voice_is_made_by_ai(shorts, tmp_path):
    youtube = shorts("youtube")
    youtube.write_youtube(tmp_path, {**_scenario("x"), "language": RECORDS["tr"]})
    assert RECORDS["tr"]["ai_note"] in (tmp_path / "youtube.txt").read_text(encoding="utf-8")
    youtube.write_youtube(tmp_path, _scenario("x"))
    assert (tmp_path / "youtube.txt").read_text(encoding="utf-8").count("x") == 2


def test_carousel_labels_are_in_the_videos_language():
    data = {"title": "T", "verified_steps": {"steps": ["a", "b"], "tip": "c"}}
    pages = carousel.slides(data, RECORDS["ru"])
    assert [p["kicker"] for p in pages] == ["", "ШАГ 1 ИЗ 2", "ШАГ 2 ИЗ 2", "СОВЕТ"]
    assert pages[0]["foot"] == RECORDS["ru"]["swipe"]
