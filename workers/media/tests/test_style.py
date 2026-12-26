"""Settings → Look & sound (TF-00162): what is read from and written to settings.json."""

import json
import sys
from types import SimpleNamespace

import pytest

from takeforge_worker.rpc import Server
from takeforge_worker.shorts_bridge import BridgeError, ShortsBridge


@pytest.fixture
def bridge(tmp_path, monkeypatch):
    root = tmp_path / "engine"
    root.mkdir()
    (root / "settings.json").write_text('{"voice": "af_bella", "subtitles": {"font": "Poppins"}}')
    monkeypatch.setattr("shutil.which", lambda name: name)
    bridge = ShortsBridge(Server(), root)
    config = SimpleNamespace(CFG={"old": 1})
    monkeypatch.setitem(sys.modules, "takeforge_worker.shorts.config", config)
    monkeypatch.setitem(
        sys.modules,
        "takeforge_worker.shorts.ffmpeg_utils",
        SimpleNamespace(has_sound=lambda p: "broken" not in p.name),
    )
    bridge.config = config
    return bridge


def saved(bridge):
    return json.loads((bridge.root / "settings.json").read_text(encoding="utf-8"))


def test_a_change_keeps_the_other_settings_and_reaches_the_pipeline(bridge):
    assert bridge.style({})["size"] == 84 and bridge.style({})["music"] is None
    style = bridge.save_style({"size": 70, "speed": 1, "accent": "#ff0000", "highlight": False})
    assert (style["size"], style["speed"], style["accent"], style["highlight"]) == (
        70,
        1,
        "#ff0000",
        False,
    )
    assert saved(bridge) == {
        "voice": "af_bella",
        "subtitles": {
            "font": "Poppins",
            "size": 70,
            "highlight_color": "#ff0000",
            "highlight_on": False,
        },
        "speech_speed": 1,
    }
    assert saved(bridge) == bridge.config.CFG


@pytest.mark.parametrize(
    "bad",
    [
        {"size": 500},
        {"size": "70"},
        {"words": 2.5},
        {"words": True},
        {"speed": float("nan")},
        {"fill": "red"},
        {"fill": "#ffffff\\n"},
        {"voice": "x"},
        {"music": "/nowhere/song.mp3"},
    ],
)
def test_a_bad_value_changes_nothing(bridge, bad):
    before = saved(bridge)
    song = bridge.root.parent / "song.mp3"
    song.write_bytes(b"one")
    with pytest.raises(BridgeError):
        bridge.save_style({"music": str(song), "speed": 1.1, **bad})
    assert not (bridge.root / "music").exists()
    assert saved(bridge) == before


def test_music_is_copied_and_never_overwrites_another_file(bridge, tmp_path):
    (tmp_path / "a").mkdir()
    (tmp_path / "b").mkdir()
    one, two = tmp_path / "a" / "song.mp3", tmp_path / "b" / "song.mp3"
    one.write_bytes(b"one")
    two.write_bytes(b"two")
    bridge.save_style({"music": str(one)})
    bridge.save_style({"music": str(one)})
    assert saved(bridge)["music_file"] == "music/song.mp3"
    style = bridge.save_style({"music": str(two)})
    assert saved(bridge)["music_file"] == "music/song-2.mp3"
    assert (bridge.root / "music" / "song.mp3").read_bytes() == b"one"
    assert bridge.save_style({"music": style["music"]})["music"] == style["music"]
    assert len(list((bridge.root / "music").iterdir())) == 2
    assert bridge.save_style({"music": None})["music"] is None
    (tmp_path / "broken.mp3").write_bytes(b"x")
    with pytest.raises(BridgeError, match="has no sound"):
        bridge.save_style({"music": str(tmp_path / "broken.mp3")})


def test_a_failed_write_is_told_in_plain_words(bridge, monkeypatch):
    def full(*_a):
        raise OSError(28, "No space left on device")

    monkeypatch.setattr("os.replace", full)
    with pytest.raises(BridgeError, match="disk is not full"):
        bridge.save_style({"speed": 1.1})
    assert bridge.config.CFG == {"old": 1}
