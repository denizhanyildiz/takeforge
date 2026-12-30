"""Bridge tests.

Pure logic is tested with fixtures; the integration tests run against the real legacy pipeline
only when it is present on this machine (``TAKEFORGE_SHORTS_ROOT`` or ``~/Documents/shorts``),
and are skipped elsewhere (e.g. CI).
"""

import contextlib
import itertools
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

from takeforge_worker.rpc import Server
from takeforge_worker.shorts_bridge import (
    BridgeError,
    ShortsBridge,
    _action_first,
    plain_path,
)

PRODUCED = [
    {"topic": "How to peel a pomegranate", "title": "How to Peel a Pomegranate"},
    {"topic": "How to brew loose-leaf tea", "title": "How to Brew Loose-Leaf Tea"},
]

LEGACY = Path(os.environ.get("TAKEFORGE_SHORTS_ROOT", "~/Documents/shorts")).expanduser()
needs_legacy = pytest.mark.skipif(
    not (LEGACY / "shorts" / "__init__.py").exists(), reason="legacy shorts pipeline not present"
)


def test_missing_pipeline_gives_actionable_error(tmp_path):
    bridge = ShortsBridge(Server(), tmp_path)
    with pytest.raises(BridgeError, match="Settings → Video engine"):
        bridge.topics({})


def test_bridge_errors_reach_the_ui_verbatim(tmp_path):
    server = Server()
    ShortsBridge(server, tmp_path)
    reply = server.handle_line('{"jsonrpc":"2.0","id":1,"method":"shorts.topics"}')
    assert reply["error"]["code"] == -32000
    assert reply["error"]["message"].startswith("No pipeline settings found")


@pytest.mark.parametrize(
    ("method", "params", "expected"),
    [
        ("shorts.check", {}, "Missing 'job'."),
        ("shorts.add_clip", {"job": "/nonexistent"}, "is not in the videos folder"),
    ],
)
def test_missing_params_give_plain_errors(tmp_path, method, params, expected):
    server = Server()
    ShortsBridge(server, tmp_path)
    reply = server.handle_line(
        json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
    )
    assert reply["error"]["code"] == -32000
    assert expected in reply["error"]["message"]


def test_handler_prints_do_not_corrupt_rpc(tmp_path):
    """A method that prints to stdout (like the legacy rich console) must not break JSON-RPC."""
    script = tmp_path / "noisy.py"
    script.write_text(
        "import os, sys\n"
        "from takeforge_worker.rpc import Server\n"
        "from takeforge_worker.stdio import claim_stdout_for_rpc\n"
        "out = claim_stdout_for_rpc()\n"
        "s = Server(idle_timeout=5)\n"
        "@s.method('noisy')\n"
        "def noisy(_p):\n"
        "    print('legacy chatter')\n"
        "    os.system('echo child-process-chatter')\n"
        "    return 'ok'\n"
        "s.serve(stdout=out)\n"
    )
    p = subprocess.run(
        [sys.executable, str(script)],
        input='{"jsonrpc":"2.0","id":1,"method":"noisy"}\n',
        capture_output=True,
        text=True,
        timeout=20,
        env={**os.environ, "PYTHONPATH": str(Path(__file__).resolve().parents[1])},
    )
    assert [json.loads(line)["result"] for line in p.stdout.splitlines()] == ["ok"]
    assert "legacy chatter" in p.stderr and "child-process-chatter" in p.stderr


def _legacy_python() -> Path:
    for candidate in ("venv/bin/python", ".venv/bin/python", "venv/Scripts/python.exe"):
        if (LEGACY / candidate).exists():
            return LEGACY / candidate
    pytest.skip("legacy pipeline has no virtual environment")


def _rpc(requests: list[dict]) -> list[dict]:
    """Run the worker exactly as the app will: legacy Python + --shorts-root, over stdio."""
    lines = "".join(json.dumps({"jsonrpc": "2.0", **r}) + "\n" for r in requests)
    p = subprocess.run(
        [
            str(_legacy_python()),
            "-m",
            "takeforge_worker",
            "--idle-timeout",
            "30",
            "--shorts-root",
            str(LEGACY),
        ],
        input=lines + '{"jsonrpc":"2.0","id":0,"method":"shutdown"}\n',
        capture_output=True,
        text=True,
        timeout=120,
        env={**os.environ, "PYTHONPATH": str(Path(__file__).resolve().parents[1])},
    )
    replies = [json.loads(line) for line in p.stdout.splitlines()]  # must all be JSON
    return [r for r in replies if r.get("id") not in (None, 0)]


@needs_legacy
def test_health_and_topics_against_real_pipeline():
    health, topics = _rpc(
        [
            {"id": 1, "method": "shorts.health"},
            {"id": 2, "method": "shorts.topics"},
        ]
    )
    names = {c["name"] for c in health["result"]["checks"]}
    assert {"pipeline folder", "ffmpeg"} <= names
    assert isinstance(topics["result"], list)


@needs_legacy
def test_check_returns_a_structured_report(tmp_path):
    jobs = sorted((LEGACY / "output").glob("*/scenario.json"))
    if not jobs:
        pytest.skip("no legacy job with a scenario.json")
    # `check` only reads, and the worker accepts only jobs of its own `output/`.
    job = jobs[0].parent
    (check,) = _rpc([{"id": 1, "method": "shorts.check", "params": {"job": str(job)}}])
    report = check["result"]
    assert set(report) == {"ready", "cast", "slop", "realism"}
    assert all({"severity", "where", "message"} <= set(f) for f in report["slop"])


# ---- scenario hand-off (screen 2) --------------------------------------------

GOOD_SCENARIO = {
    "topic": "something the chat changed",
    "title": "How to Poach an Egg",
    "verified_steps": {"method": "whirlpool", "steps": ["simmer", "swirl"], "tip": "fresh eggs"},
    "scenes": [{"narration": "a"}, {"narration": "b"}, {"narration": "c"}],
    "outro": {"narration": "thanks", "veo_prompt": ""},
    "casting_confirmed": True,
}


FAKE_LEGACY = {
    "__init__.py": "",
    "script.py": (
        "def validate_scenario(data):\n"
        "    if len(data.get('scenes') or []) < 3:\n"
        "        raise ValueError('Not enough scenes (>=3)')\n"
        "    return {**data, 'title': data['title'].strip()}\n"
        "def load_scenario(job):\n"
        "    import json\n"
        "    return validate_scenario(json.loads((job / 'scenario.json').read_text()))\n"
        "def lint_veo_prompt(prompt, bible=None):\n"
        "    return [] if prompt else ['empty veo_prompt']\n"
    ),
    "slop.py": "def slop_findings(data):\n    return [('warn', 'scene 1', 'stiff')]\n",
    "config.py": (
        'VEO_HANDS = "default hands"\nVEO_DIR = "veo_clips"\nCFG = {"voice": "af_bella"}\n'
    ),
    "pipeline.py": (
        "import json\n"
        "def _full_scenes(data, topic):\n"
        "    return [*data['scenes'], {**data['outro'], '_outro': True}]\n"
        "def add_clip(job, src, scene, segment=None):\n"
        "    info = json.loads(src.read_text())\n"
        "    if info.get('broken'):\n"
        "        return None\n"
        "    shots = len(info.get('cuts', [])) + 1\n"
        "    if segment is not None and not 1 <= segment <= shots:\n"
        "        return None\n"
        "    out = job / 'veo_clips' / f'{scene:02d}.mp4'\n"
        "    out.parent.mkdir(exist_ok=True)\n"
        "    if out.exists():\n"
        "        (job / 'old_clips').mkdir(exist_ok=True)\n"
        "        out.rename(job / 'old_clips' / f'{out.stem}_20261212-120000.mp4')\n"
        "    if info.get('ffmpeg_fails'):\n"
        "        out.write_text('half')\n"
        "        raise RuntimeError('FFmpeg error: moov atom not found')\n"
        "    shots = len(info.get('cuts', [])) + 1\n"
        "    out.write_text(json.dumps({'from': src.name, 'segment': segment or shots}))\n"
        "    return out\n"
    ),
    # Assembly steps: each writes its file; FAIL_AT names one to fail like FFmpeg does.
    "render.py": (
        "import os\n"
        "def fit_clip(src, dur_s, out, start=0.0, speed=1.0):\n"
        "    if os.environ.get('FAIL_AT') == 'fit':\n"
        "        raise RuntimeError('FFmpeg error:\\nInvalid data found when processing input')\n"
        "    out.write_text(f'{src.name}:{dur_s}')\n"
        "def cta_banner(clip, lang):\n"
        "    clip.write_text(clip.read_text() + '+cta')\n"
    ),
    "subtitles.py": (
        "import os\n"
        "def make_subs(job, lines, durations):\n"
        "    if os.environ.get('FAIL_AT') == 'subtitles':\n"
        "        raise ImportError('No module named kokoro', name='kokoro')\n"
        "    (job / 'subtitles.ass').write_text('ass')\n"
    ),
    "mux.py": (
        "import os\n"
        "def mux(job):\n"
        "    (job / 'video.mp4').write_text('half')\n"
        "    if os.environ.get('FAIL_AT') == 'mix':\n"
        "        raise RuntimeError('FFmpeg error:\\nConversion failed!')\n"
        "    (job / 'video.mp4').write_text('final video')\n"
    ),
    "thumbnails.py": (
        "def make_thumbnails(job, data, scene_clips):\n"
        "    (job / 'thumbnail_1.png').write_text('png')\n"
    ),
    "youtube.py": (
        "def write_youtube(job, data):\n"
        "    (job / 'youtube.txt').write_text('TITLE:\\n' + data.get('title', ''))\n"
    ),
    "topics.py": (
        "LOGGED = []\n"
        "def append_topic(topic, title=None, channel=None):\n"
        "    LOGGED.append(topic)\n"
    ),
    # Fake media: a "video" is a JSON file with its length and hard cuts.
    "ffmpeg_utils.py": (
        "import json\n"
        "def dur(p):\n"
        "    try:\n"
        "        return float(json.loads(open(p).read()).get('duration', 0))\n"
        "    except ValueError:\n"
        "        return 0.0\n"
        "def scene_cuts(p):\n"
        "    return json.loads(open(p).read()).get('cuts', [])\n"
        "def ffmpeg(args, cwd=None):\n"
        "    import os\n"
        "    open(os.path.join(cwd or '.', args[-1]), 'w').write('media')\n"
    ),
    # Writes a real 16-bit WAV (one tone burst per scene, 0.5 s each) like Kokoro would.
    "tts.py": (
        "import math, struct, wave\n"
        "def make_voice(scenes, job, lang=None):\n"
        "    rate, frames = 8000, b''\n"
        "    for i, _ in enumerate(scenes, 1):\n"
        "        frames += b''.join(struct.pack('<h', int(1000 * i * math.sin(n / 5)))\n"
        "                           for n in range(rate // 2))\n"
        "    with wave.open(str(job / 'narration.wav'), 'wb') as w:\n"
        "        w.setnchannels(1); w.setsampwidth(2); w.setframerate(rate)\n"
        "        w.writeframes(frames)\n"
        "    return [0.5] * len(scenes)\n"
    ),
    "brief.py": (
        "import json\n"
        "def write_brief(job, data, scenes, durs):\n"
        "    (job / 'BRIEF.md').write_text('# brief')\n"
        "    clips = [{'index': i, 'file': f'{i:02d}.mp4', 'narration_s': d,\n"
        "              'target_veo_s': 4} for i, d in enumerate(durs, 1)]\n"
        "    (job / 'veo_brief.json').write_text(json.dumps({'clips': clips}))\n"
        "    return clips\n"
        "def clip_name(i):\n"
        "    return f'{i:02d}.mp4'\n"
        "def veo_full_prompt(veo_prompt, seconds=None, index=None, total=None, hands=None,\n"
        "                    setting=None, bible=None):\n"
        "    return f'Clip {index} of {total}, {seconds} s: {veo_prompt or \"\"}'\n"
    ),
    # English only; the real one is tested in test_language.py.
    "language.py": (
        "class VoiceError(RuntimeError):\n    pass\n"
        "def job_language(job):\n    return {}\n"
        "def font_name(lang, usual):\n    return usual\n"
    ),
    # A small stand-in with the same public contract as the legacy casting module.
    "casting.py": (
        "import re\n"
        "LEX = {'woman': ('person', True), 'hand': ('hands', True), 'dog': ('animal', True),\n"
        "       'jar': ('vessel', False), 'mug': ('vessel', False)}\n"
        "def entities_in(text):\n"
        "    return {w: c for w, (c, _) in LEX.items()\n"
        "            if re.search(rf'\\b{w}s?\\b', text or '', re.I)}\n"
        "def _prompts(data):\n"
        "    return [(f'scene {i}', s.get('veo_prompt') or '')\n"
        "            for i, s in enumerate(data.get('scenes', []), 1)]\n"
        "def uncovered(data, hands_default=''):\n"
        "    bible = ' '.join(f'{k} {v}' for k, v in (data.get('visual_bible') or {}).items())\n"
        "    miss = {}\n"
        "    for label, p in _prompts(data):\n"
        "        for w, c in entities_in(p).items():\n"
        "            if (c == 'hands' and hands_default) or re.search(rf'\\b{w}', bible):\n"
        "                continue\n"
        "            miss.setdefault(w, {'category': c, 'scenes': []})['scenes'].append(label)\n"
        "    return miss\n"
        "def casting_status(data, hands_default=''):\n"
        "    problems = (['missing'] if uncovered(data, hands_default) else []) + (\n"
        "        [] if data.get('casting_confirmed') else ['not approved'])\n"
        "    return not problems, problems\n"
    ),
}


@pytest.fixture
def fake_bridge(tmp_path):
    """A bridge over a tiny fake legacy package, so the hand-off logic runs anywhere."""
    root = tmp_path / "legacy"
    (root / "shorts").mkdir(parents=True)
    for name, text in FAKE_LEGACY.items():
        (root / "shorts" / name).write_text(text)
    job = root / "output" / "job"
    job.mkdir(parents=True)
    template = {"topic": "How to poach an egg", "title": "How to ...", "scenes": [{}]}
    (job / "scenario.json").write_text(json.dumps(template))
    saved = {k: v for k, v in sys.modules.items() if k == "shorts" or k.startswith("shorts.")}
    for key in saved:
        del sys.modules[key]
    bridge = ShortsBridge(Server(), root)
    bridge.native = False
    yield bridge, job
    for key in [k for k in sys.modules if k == "shorts" or k.startswith("shorts.")]:
        del sys.modules[key]
    sys.modules.update(saved)
    if str(root.resolve()) in sys.path:
        sys.path.remove(str(root.resolve()))


def _real_job(tmp_path: Path) -> Path:
    """A temp job holding a copy of a real legacy scenario (never writes into the pipeline)."""
    jobs = sorted((LEGACY / "output").glob("*/scenario.json"))
    if not jobs:
        pytest.skip("no legacy job with a scenario.json")
    job = tmp_path / "job"
    job.mkdir()
    shutil.copy(jobs[0], job / "scenario.json")
    return job


# ---- cast approval (screen 4) --------------------------------------------------

CAST_SCENARIO = {
    "topic": "How to poach an egg",
    "title": "How to Poach an Egg",
    "visual_bible": {"setting": "a bright kitchen", "mug": "a black mug"},
    "scenes": [
        {"narration": "a", "veo_prompt": "one hand lifts the mug"},
        {"narration": "b", "veo_prompt": "a dog watches the jar"},
        {"narration": "c", "veo_prompt": "the mug on the counter"},
    ],
}


@pytest.mark.parametrize("content", ["{not json", "[1, 2]", b"\xff\xfe\x00bad"])
def test_damaged_scenario_file_gives_plain_message(fake_bridge, content):
    bridge, job = fake_bridge
    target = job / "scenario.json"
    if isinstance(content, bytes):
        target.write_bytes(content)
    else:
        target.write_text(content)
    for call in (bridge.check,):
        with pytest.raises(BridgeError) as info:
            call({"job": str(job)})
        message = str(info.value)
        assert "damaged" in message
        assert "Error" not in message.split(":")[0]  # no Python class prefix


# ---- narration (TF-00011) -------------------------------------------------------------------


def _approved(job: Path) -> None:
    approved = {**GOOD_SCENARIO, "topic": "How to poach an egg"}
    (job / "scenario.json").write_text(json.dumps(approved))


def _capture(bridge: ShortsBridge) -> list[tuple[str, str]]:
    events: list[tuple[str, str]] = []
    bridge.server.notify = lambda _m, p: events.append((p["stage"], p["state"]))  # type: ignore[method-assign]
    return events


def test_narration_before_prepare_lists_scenes_only(fake_bridge):
    bridge, job = fake_bridge
    _approved(job)
    result = bridge.narration({"job": str(job)})
    assert result["ready"] is False and result["audio"] is None and result["voice"] == "af_bella"
    assert [s["label"] for s in result["scenes"]] == ["Hook", "Step 1", "Step 2"]


def test_prepare_refuses_without_approved_cast_and_writes_nothing(fake_bridge):
    bridge, job = fake_bridge
    (job / "scenario.json").write_text(json.dumps({**GOOD_SCENARIO, "casting_confirmed": False}))
    with pytest.raises(BridgeError, match="Approve the cast first"):
        bridge.prepare({"job": str(job)})
    assert not (job / "narration.wav").exists() and not (job / "timing.json").exists()


def test_prepare_refuses_blocking_review_findings(fake_bridge):
    bridge, job = fake_bridge
    _approved(job)
    bridge._module("slop").slop_findings = lambda _d: [("block", "scene 2", "hype word")]
    with pytest.raises(BridgeError, match="scene 2: hype word"):
        bridge.prepare({"job": str(job)})
    assert not (job / "narration.wav").exists()


def test_prepare_records_voice_timing_and_brief_without_opening_finder(fake_bridge, monkeypatch):
    bridge, job = fake_bridge
    _approved(job)
    events = _capture(bridge)
    opened: list[object] = []
    monkeypatch.setattr(subprocess, "run", lambda *a, **k: opened.append(a))
    result = bridge.prepare({"job": str(job)})
    assert events == [
        ("narration", "started"),
        ("narration", "finished"),
        ("brief", "started"),
        ("brief", "finished"),
    ]
    assert opened == []
    assert json.loads((job / "timing.json").read_text())["scene_durations"] == [0.5] * 4
    assert (job / "BRIEF.md").is_file() and (job / "veo_clips").is_dir()
    assert result["ready"] and not result["stale"]
    assert result["audio"] == str(job / "narration.wav")
    assert result["duration"] == pytest.approx(2.0)
    assert [s["label"] for s in result["scenes"]][-1] == "Outro"
    assert [s["seconds"] for s in result["scenes"]] == [0.5] * 4
    assert len(result["peaks"]) == 600 and max(result["peaks"]) == 1.0
    # Louder scenes later in the fake recording: the last quarter peaks higher than the first.
    assert max(result["peaks"][450:]) > max(result["peaks"][:150])


def test_narration_is_stale_only_when_the_words_change(fake_bridge):
    bridge, job = fake_bridge
    _approved(job)
    bridge.prepare({"job": str(job)})
    later = (job / "narration.wav").stat().st_mtime + 60
    os.utime(job / "scenario.json", (later, later))  # e.g. the cast saved again
    assert bridge.narration({"job": str(job)})["stale"] is False
    data = json.loads((job / "scenario.json").read_text())
    data["scenes"][1]["narration"] = "a different line"
    (job / "scenario.json").write_text(json.dumps(data))
    assert bridge.narration({"job": str(job)})["stale"] is True


def test_recordings_without_the_sidecar_fall_back_to_file_times(fake_bridge):
    bridge, job = fake_bridge
    _approved(job)
    bridge.prepare({"job": str(job)})
    (job / "narration_lines.json").unlink()
    assert bridge.narration({"job": str(job)})["stale"] is False
    later = (job / "narration.wav").stat().st_mtime + 60
    os.utime(job / "scenario.json", (later, later))
    assert bridge.narration({"job": str(job)})["stale"] is True


def test_narration_scene_count_mismatch_is_stale(fake_bridge):
    bridge, job = fake_bridge
    _approved(job)
    bridge.prepare({"job": str(job)})
    (job / "timing.json").write_text(json.dumps({"scene_durations": [1.0, 1.0]}))
    assert bridge.narration({"job": str(job)})["stale"] is True


@pytest.mark.parametrize(
    "damage",
    [
        "timing",
        "audio",
        "timing-values",
        "timing-null",
        "audio-truncated",
        "timing-nan",
        "timing-negative",
        "timing-dict",
        "timing-string",
    ],
)
def test_damaged_narration_files_give_plain_message(fake_bridge, damage):
    bridge, job = fake_bridge
    _approved(job)
    bridge.prepare({"job": str(job)})
    timing, audio = job / "timing.json", job / "narration.wav"
    if damage == "timing":
        timing.write_text("{oops")
    elif damage == "timing-values":
        timing.write_text(json.dumps({"scene_durations": ["x", 1]}))
    elif damage == "timing-null":
        timing.write_text(json.dumps({"scene_durations": None}))
    elif damage == "timing-nan":
        timing.write_text('{"scene_durations": [NaN, 1.0, Infinity, 1.0]}')
    elif damage == "timing-negative":
        timing.write_text(json.dumps({"scene_durations": [1.0, -1.0, 0, 1.0]}))
    elif damage == "timing-dict":
        timing.write_text(json.dumps({"scene_durations": {"1": 1.0, "2": 2.0}}))
    elif damage == "timing-string":
        timing.write_text(json.dumps({"scene_durations": "1234"}))
    elif damage == "audio":
        audio.write_text("{oops")
    else:  # header intact, samples cut off
        audio.write_bytes(audio.read_bytes()[:100])
    with pytest.raises(BridgeError, match="Make the narration again"):
        bridge.narration({"job": str(job)})


def test_fresh_recording_of_an_uncleaned_scenario_is_not_stale(fake_bridge, monkeypatch):
    """Issue #44: prepare records the cleaned words; narration must compare cleaned words too."""
    bridge, job = fake_bridge
    scenario = {**GOOD_SCENARIO, "topic": "How to poach an egg"}
    scenario["scenes"] = [{"narration": "a  line"}, {"narration": "b"}, {"narration": "c"}]
    (job / "scenario.json").write_text(json.dumps(scenario))
    script = bridge._module("script")
    original = script.load_scenario

    def cleaned(job_dir):  # like the legacy clean-up: tidy spacing
        data = original(job_dir)
        for scene in data["scenes"]:
            scene["narration"] = " ".join(scene["narration"].split())
        return data

    monkeypatch.setattr(script, "load_scenario", cleaned)
    assert bridge.prepare({"job": str(job)})["stale"] is False
    assert bridge.narration({"job": str(job)})["stale"] is False
    assert json.loads((job / "narration_lines.json").read_text())[0] == "a line"


class Killed(BaseException):
    """The worker process ended here: nothing after this runs."""


def _die_at(monkeypatch, step):
    """End the "process" just before the ``step``-th change of a file name."""
    real, calls = os.replace, itertools.count()

    def replace(source, target):
        if next(calls) == step:
            raise Killed
        real(source, target)

    monkeypatch.setattr(os, "replace", replace)


VOICE_FILES = ("narration.wav", "words.json", "timing.json", "narration_lines.json")


@pytest.mark.parametrize("step", [None, 0, 1, 2, 3, 4])
def test_a_stopped_recording_leaves_all_of_the_old_voice_or_all_of_the_new(
    fake_bridge, monkeypatch, step
):
    """``None``: stopped while recording."""
    bridge, job = fake_bridge
    _approved(job)
    for name in VOICE_FILES:
        (job / name).write_text("old")

    def make_voice(_scenes, folder, _lang):
        (folder / "narration.wav").write_text("new")
        if step is None:
            raise Killed
        (folder / "words.json").write_text("new")
        return [1.0]

    bridge._module("tts").make_voice = make_voice
    with monkeypatch.context() as patch:
        _die_at(patch, step)
        with pytest.raises(Killed):
            bridge.prepare({"job": str(job)})
    bridge._job({"job": str(job)})  # any next call
    old = [(job / name).read_text() == "old" for name in VOICE_FILES]
    assert old == [step in (None, 0)] * 4
    assert not (job / ".new-voice-ready").exists()


def test_another_language_makes_the_recording_stale(fake_bridge):
    bridge, job = fake_bridge
    _approved(job)
    bridge.prepare({"job": str(job)})
    data, audio = bridge._read_scenario_file(job), job / "narration.wav"
    assert not bridge._words_changed(job, data, audio)
    bridge._module("language").job_language = lambda _job: {"id": "tr"}
    bridge._module("language").narrator = lambda _voice: "F1"
    assert bridge._words_changed(job, data, audio)
    bridge._scenario = lambda _job, keep=bridge._scenario: {**keep(_job), "language": {"id": "tr"}}
    bridge.prepare({"job": str(job)})
    assert not bridge._words_changed(job, data, audio)


# ---- clips (TF-00018/19) --------------------------------------------------------------------


def _video(folder: Path, name: str, duration: float, cuts: list[float] | None = None) -> Path:
    path = folder / name
    path.write_text(json.dumps({"duration": duration, "cuts": cuts or []}))
    return path


@pytest.fixture
def prepared(fake_bridge):
    bridge, job = fake_bridge
    _approved(job)
    bridge.prepare({"job": str(job)})
    downloads = job.parent / "downloads"
    downloads.mkdir()
    return bridge, job, downloads


def test_clips_before_narration_is_not_ready(fake_bridge):
    bridge, job = fake_bridge
    _approved(job)
    assert bridge.clips({"job": str(job)}) == {
        "job": str(job),
        "ready": False,
        "stale": False,
        "done": 0,
        "total": 0,
        "cards": [],
    }


def test_clip_cards_carry_prompt_length_file_and_status(prepared):
    bridge, job, _ = prepared
    result = bridge.clips({"job": str(job)})
    assert result["ready"] and (result["done"], result["total"]) == (0, 4)
    first, last = result["cards"][0], result["cards"][-1]
    assert (first["label"], first["file"], first["target"], first["seconds"]) == (
        "Hook",
        "01.mp4",
        4,
        0.5,
    )
    assert first["prompt"].startswith("Clip 1 of 4, 4 s:") and first["clip"] is None
    assert last["label"] == "Outro" and last["narration"] == "thanks"


def test_single_shot_clip_is_imported_and_counted(prepared):
    bridge, job, downloads = prepared
    src = _video(downloads, "gemini.mp4", 6.0)
    seg = bridge.clip_segments({"job": str(job), "src": str(src)})
    assert [s["n"] for s in seg["segments"]] == [1] and seg["segments"][0]["preview"]
    result = bridge.add_clip({"job": str(job), "src": str(src), "scene": 2})
    assert result["imported"] == 2 and result["done"] == 1
    assert result["cards"][1]["clip"] == str(job / "veo_clips" / "02.mp4")
    assert not (job / ".import").exists(), "previews are removed after the import"


def test_a_one_frame_sliver_is_flagged_and_a_failed_import_says_why(prepared):
    bridge, job, downloads = prepared
    # A false cut leaves a 0.1 s sliver between two real shots.
    src = downloads / "sliver.mp4"
    src.write_text(json.dumps({"duration": 6.0, "cuts": [3.0, 3.1], "ffmpeg_fails": True}))
    seg = bridge.clip_segments({"job": str(job), "src": str(src)})
    assert [s["usable"] for s in seg["segments"]] == [True, False, True]
    with pytest.raises(BridgeError, match=r"Shot 2 lasts only 0\.10 s"):
        bridge.add_clip({"job": str(job), "src": str(src), "scene": 2, "segment": 2})
    # A real shot that fails for another reason keeps the general message.
    with pytest.raises(BridgeError, match="could not be used for scene 2"):
        bridge.add_clip({"job": str(job), "src": str(src), "scene": 2, "segment": 1})


def test_merged_gemini_video_is_split_and_the_chosen_shot_kept(prepared):
    bridge, job, downloads = prepared
    src = _video(downloads, "merged.mp4", 18.0, cuts=[0.2, 6.0, 12.0, 17.8])
    seg = bridge.clip_segments({"job": str(job), "src": str(src)})
    # Cuts within half a second of either end are ignored, like the legacy add_clip does.
    assert [(s["start"], s["end"]) for s in seg["segments"]] == [(0, 6), (6, 12), (12, 18)]
    assert all(Path(s["preview"]).parent == job / ".import" for s in seg["segments"])
    bridge.add_clip({"job": str(job), "src": str(src), "scene": 3, "segment": 2})
    saved = json.loads((job / "veo_clips" / "03.mp4").read_text())
    assert saved == {"from": "merged.mp4", "segment": 2}


@pytest.mark.parametrize(
    ("params", "expected"),
    [
        ({"scene": 9}, "there is no scene 9"),
        ({"scene": 0}, "Scene must be a whole number"),
        ({"scene": "two"}, "Scene must be a whole number"),
        ({"scene": True}, "Scene must be a whole number"),
        ({"scene": 2.7}, "Scene must be a whole number"),
        ({"scene": 1e999}, "Scene must be a whole number"),
        ({"scene": 1, "segment": "x"}, "Shot must be a whole number"),
        ({"scene": 1, "segment": 0}, "Shot must be a whole number"),
        ({"scene": 1, "segment": 1e999}, "Shot must be a whole number"),
        ({"scene": "\u00b2"}, "Scene must be a whole number"),
        ({"scene": "\u0663"}, "Scene must be a whole number"),
        ({"scene": "9" * 5000}, "Scene must be a whole number"),
        ({"scene": 1, "src": "/nonexistent/clip.mp4"}, "File not found"),
    ],
)
def test_add_clip_refuses_bad_requests(prepared, params, expected):
    bridge, job, downloads = prepared
    src = _video(downloads, "ok.mp4", 5.0)
    with pytest.raises(BridgeError, match=expected):
        bridge.add_clip({"job": str(job), "src": str(src), **params})
    assert not (job / "veo_clips" / "01.mp4").exists()


def test_unreadable_files_are_explained(prepared):
    bridge, job, downloads = prepared
    notes = downloads / "notes.txt"
    notes.write_text("not a video")
    with pytest.raises(BridgeError, match="not a video Takeforge can read"):
        bridge.clip_segments({"job": str(job), "src": str(notes)})
    broken = downloads / "broken.mp4"
    broken.write_text(json.dumps({"duration": 3, "broken": True}))
    with pytest.raises(BridgeError, match="could not be used for scene 1"):
        bridge.add_clip({"job": str(job), "src": str(broken), "scene": 1})


def test_damaged_clip_list_gives_plain_message(prepared):
    bridge, job, _ = prepared
    (job / "veo_brief.json").write_text("{nope")
    with pytest.raises(BridgeError, match="Make the narration again"):
        bridge.clips({"job": str(job)})


def test_clips_becomes_stale_when_narration_words_change(prepared):
    bridge, job, _ = prepared
    assert bridge.clips({"job": str(job)})["stale"] is False
    data = json.loads((job / "scenario.json").read_text())
    data["scenes"][0]["narration"] = "completely new words"
    (job / "scenario.json").write_text(json.dumps(data))
    assert bridge.clips({"job": str(job)})["stale"] is True


@pytest.mark.parametrize(
    "scenario",
    [
        {"scenes": ["a string", {"narration": "b"}], "outro": "thanks"},
        {"scenes": "nope", "outro": None},
    ],
)
def test_narration_survives_a_malformed_scenario(fake_bridge, scenario):
    """Tester note 29: a hand-edited file with the wrong shape must not crash with a raw error."""
    bridge, job = fake_bridge
    (job / "scenario.json").write_text(json.dumps({"topic": "How to poach an egg", **scenario}))
    result = bridge.narration({"job": str(job)})
    assert result["ready"] is False


def test_huge_duration_numbers_give_plain_message(prepared):
    """Tester note 30: a 400-digit integer overflows float() — still the plain message."""
    bridge, job, _ = prepared
    (job / "timing.json").write_text('{"scene_durations": [' + "9" * 400 + ", 1, 1, 1]}")
    with pytest.raises(BridgeError, match="Make the narration again"):
        bridge.narration({"job": str(job)})


def test_failed_import_keeps_the_scenes_clip(prepared):
    """Issue #48: a file FFmpeg refuses must not cost the scene the clip it already had."""
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "good.mp4", 5.0)), "scene": 2})
    clip = job / "veo_clips" / "02.mp4"
    before = clip.read_text()
    bad = downloads / "bad.mp4"
    bad.write_text(json.dumps({"duration": 5.0, "ffmpeg_fails": True}))
    with pytest.raises(BridgeError, match="could not be used for scene 2"):
        bridge.add_clip({"job": str(job), "src": str(bad), "scene": 2})
    assert clip.read_text() == before
    assert not list((job / "old_clips").glob("*")), "the moved clip went back"
    assert bridge.clips({"job": str(job)})["done"] == 1


def test_failed_import_leaves_no_half_written_clip(prepared):
    bridge, job, downloads = prepared
    bad = downloads / "bad.mp4"
    bad.write_text(json.dumps({"duration": 5.0, "ffmpeg_fails": True}))
    with pytest.raises(BridgeError, match="could not be used for scene 1"):
        bridge.add_clip({"job": str(job), "src": str(bad), "scene": 1})
    assert not (job / "veo_clips" / "01.mp4").exists()


def test_a_non_video_is_refused_before_anything_moves(prepared):
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "good.mp4", 5.0)), "scene": 3})
    notes = downloads / "fake.mp4"
    notes.write_text("not a video")
    with pytest.raises(BridgeError, match="not a video Takeforge can read"):
        bridge.add_clip({"job": str(job), "src": str(notes), "scene": 3})
    assert (job / "veo_clips" / "03.mp4").is_file() and not (job / "old_clips").exists()


def test_clip_segments_needs_the_narration(fake_bridge, tmp_path):
    bridge, job = fake_bridge
    _approved(job)
    with pytest.raises(BridgeError, match="Make the narration first"):
        bridge.clip_segments({"job": str(job), "src": str(_video(tmp_path, "a.mp4", 4.0))})
    assert not (job / ".import").exists()


def test_clip_segments_replaces_an_import_file(prepared):
    bridge, job, downloads = prepared
    (job / ".import").write_text("in the way")
    seg = bridge.clip_segments({"job": str(job), "src": str(_video(downloads, "a.mp4", 4.0))})
    assert (job / ".import").is_dir() and len(seg["segments"]) == 1


@pytest.mark.parametrize(
    "damage",
    [
        {"outro": [1]},
        {"scenes": "oops"},
    ],
)
def test_clip_cards_of_a_damaged_script_give_a_plain_message(prepared, damage):
    """Tester note 35: shapes the legacy builders cannot read."""
    bridge, job, _ = prepared
    data = json.loads((job / "scenario.json").read_text())
    (job / "scenario.json").write_text(json.dumps({**data, **damage}))
    with pytest.raises(BridgeError, match=r"scenario.json\) is damaged"):
        bridge.clips({"job": str(job)})


def test_clip_cards_ignore_lengths_that_are_not_numbers(prepared):
    bridge, job, _ = prepared
    info = json.loads((job / "veo_brief.json").read_text())
    info["clips"][0]["target_veo_s"] = "abc"
    info["clips"][0]["narration_s"] = None
    (job / "veo_brief.json").write_text(json.dumps(info))
    first = bridge.clips({"job": str(job)})["cards"][0]
    assert first["target"] is None and first["seconds"] is None


def test_a_shot_that_does_not_exist_keeps_the_scenes_clip(prepared):
    """Issue #50: the legacy step refuses before touching anything; nothing may be deleted."""
    bridge, job, downloads = prepared
    good = _video(downloads, "good.mp4", 5.0)
    bridge.add_clip({"job": str(job), "src": str(good), "scene": 3})
    clip = job / "veo_clips" / "03.mp4"
    before = clip.read_text()
    with pytest.raises(BridgeError, match="could not be used for scene 3"):
        bridge.add_clip({"job": str(job), "src": str(good), "scene": 3, "segment": 5})
    assert clip.read_text() == before
    assert not (job / "old_clips").exists(), "no empty old_clips/ is left behind (note 49)"
    assert not list(job.glob(".keep-*")), "the safety copy is cleaned up"
    assert bridge.clips({"job": str(job)})["done"] == 1


def test_a_failed_import_never_touches_another_scenes_clip(prepared):
    """Issue #50: the brief's file names are not trusted for the clip the legacy step writes."""
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "a.mp4", 5.0)), "scene": 1})
    info = json.loads((job / "veo_brief.json").read_text())
    info["clips"][3]["file"] = "01.mp4"  # hand-edited brief
    (job / "veo_brief.json").write_text(json.dumps(info))
    bad = downloads / "bad.mp4"
    bad.write_text(json.dumps({"duration": 5.0, "ffmpeg_fails": True}))
    with pytest.raises(BridgeError, match="could not be used for scene 4"):
        bridge.add_clip({"job": str(job), "src": str(bad), "scene": 4})
    assert (job / "veo_clips" / "01.mp4").is_file()
    assert not (job / "veo_clips" / "04.mp4").exists()


def test_failed_import_restores_even_when_old_clips_name_was_taken(prepared):
    """Tester note 42: the legacy rename may overwrite an old clip of the same second."""
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "a.mp4", 5.0)), "scene": 2})
    clip = job / "veo_clips" / "02.mp4"
    before = clip.read_text()
    (job / "old_clips").mkdir()
    (job / "old_clips" / "02_20261212-120000.mp4").write_text("older take")
    bad = downloads / "bad.mp4"
    bad.write_text(json.dumps({"duration": 5.0, "ffmpeg_fails": True}))
    with pytest.raises(BridgeError):
        bridge.add_clip({"job": str(job), "src": str(bad), "scene": 2})
    assert clip.read_text() == before
    assert not list(job.glob(".keep-*"))


def test_successful_import_drops_the_safety_copy(prepared):
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "a.mp4", 5.0)), "scene": 2})
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "b.mp4", 6.0)), "scene": 2})
    assert not list(job.glob(".keep-*"))
    assert len(list((job / "old_clips").iterdir())) == 1


def test_import_reports_the_clips_length(prepared):
    """Tester note 43: the UI warns when the imported clip is shorter than the narration."""
    bridge, job, downloads = prepared
    result = bridge.add_clip(
        {"job": str(job), "src": str(_video(downloads, "a.mp4", 5.0)), "scene": 1}
    )
    assert result["imported"] == 1 and isinstance(result["seconds"], float)


def test_read_only_job_folder_gives_a_plain_message(prepared, monkeypatch):
    """Tester note 48: the safety copy cannot be made."""
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "a.mp4", 5.0)), "scene": 2})
    import takeforge_worker.shorts_bridge as sb

    def refuse(_clip, _keep):
        raise PermissionError(13, "Permission denied")

    monkeypatch.setattr(sb, "_keep_copy", refuse)
    with pytest.raises(BridgeError, match="cannot write in this video's folder"):
        bridge.add_clip({"job": str(job), "src": str(_video(downloads, "b.mp4", 5.0)), "scene": 2})


def _killed_import(job: Path, scene: int, finished: bool) -> None:
    """The state a clip import leaves when the worker and its FFmpeg are killed (issue #53):
    safety copy + journal written, the legacy step moved the clip away and began a new one."""
    import takeforge_worker.shorts_bridge as sb

    clip = job / "veo_clips" / f"{scene:02d}.mp4"
    old_clips = job / "old_clips"
    had = old_clips.exists()
    before = sorted(p.name for p in old_clips.glob("*")) if had else []
    keep = sb._keep_copy(clip, job / f".keep-{clip.name}")
    (job / sb.IMPORT_JOURNAL).write_text(
        json.dumps(
            {
                "clip": clip.name,
                "keep": keep.name if keep else None,
                "old_clips": had,
                "kept_before": before,
            }
        )
    )
    if clip.exists():
        old_clips.mkdir(exist_ok=True)
        clip.rename(old_clips / f"{clip.stem}_20261214-120000.mp4")
    clip.parent.mkdir(exist_ok=True)
    clip.write_text("complete new clip" if finished else "half")


@pytest.mark.parametrize("finished", [False, True])
def test_a_killed_import_is_undone_by_the_next_call(prepared, finished):
    """Issue #53: Cancel kills the worker mid-import; the scene goes back to what it was."""
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "a.mp4", 5.0)), "scene": 3})
    clip = job / "veo_clips" / "03.mp4"
    before = clip.read_text()
    _killed_import(job, 3, finished)
    result = bridge.clips({"job": str(job)})
    assert clip.read_text() == before
    assert not (job / "old_clips").exists(), "the moved copy is dropped, no empty folder"
    assert not list(job.glob(".keep-*")) and not (job / ".importing.json").exists()
    assert result["done"] == 1


def test_a_killed_import_onto_an_empty_scene_leaves_it_empty(prepared):
    bridge, job, _ = prepared
    _killed_import(job, 5, finished=True)
    assert bridge.clips({"job": str(job)})["done"] == 0
    assert not (job / "veo_clips" / "05.mp4").exists()
    assert not (job / ".importing.json").exists()


def test_a_safety_copy_without_journal_is_removed(prepared):
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "a.mp4", 5.0)), "scene": 1})
    (job / ".keep-01.mp4").write_text("left by a run killed before its journal")
    assert bridge.clips({"job": str(job)})["done"] == 1
    assert not list(job.glob(".keep-*"))
    assert (job / "veo_clips" / "01.mp4").is_file()


def test_a_damaged_journal_never_blocks_the_stage(prepared):
    bridge, job, _ = prepared
    (job / ".importing.json").write_text("{nope")
    assert bridge.clips({"job": str(job)})["ready"] is True
    assert not (job / ".importing.json").exists()


def test_successful_and_failed_imports_leave_no_journal(prepared):
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "a.mp4", 5.0)), "scene": 2})
    assert not (job / ".importing.json").exists()
    bad = downloads / "bad.mp4"
    bad.write_text(json.dumps({"duration": 5.0, "ffmpeg_fails": True}))
    with pytest.raises(BridgeError):
        bridge.add_clip({"job": str(job), "src": str(bad), "scene": 2})
    assert not (job / ".importing.json").exists()


def test_a_cancel_while_the_reply_is_built_is_still_undone(prepared, monkeypatch):
    """Issue #55: the journal and safety copy stay until the import's very last step, so a
    Cancel while it measures the clip or builds the stage is undone by the next call."""
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "a.mp4", 5.0)), "scene": 3})
    clip = job / "veo_clips" / "03.mp4"
    before = clip.read_text()
    ff = bridge._module("ffmpeg_utils")
    real_dur = ff.dur
    seen = {}

    def killed_while_measuring(path):
        if str(path).endswith("03.mp4"):
            seen["journal"] = (job / ".importing.json").is_file()
            seen["keep"] = bool(list(job.glob(".keep-*")))
            raise KeyboardInterrupt  # stands for the worker being killed here
        return real_dur(path)

    monkeypatch.setattr(ff, "dur", killed_while_measuring)
    with pytest.raises(KeyboardInterrupt):
        bridge.add_clip({"job": str(job), "src": str(_video(downloads, "b.mp4", 6.0)), "scene": 3})
    assert seen == {"journal": True, "keep": True}
    bridge.clips({"job": str(job)})
    assert clip.read_text() == before


def test_an_import_does_not_undo_itself_while_building_its_reply(prepared):
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "a.mp4", 5.0)), "scene": 3})
    result = bridge.add_clip(
        {"job": str(job), "src": str(_video(downloads, "b.mp4", 6.0)), "scene": 3}
    )
    assert json.loads((job / "veo_clips" / "03.mp4").read_text())["from"] == "b.mp4"
    assert result["cards"][2]["clip"] and len(list((job / "old_clips").iterdir())) == 1
    assert not (job / ".importing.json").exists() and not list(job.glob(".keep-*"))


def test_a_journal_folder_never_blocks_the_stage(prepared):
    """Tester note 56."""
    bridge, job, _ = prepared
    (job / ".importing.json").mkdir()
    assert bridge.clips({"job": str(job)})["ready"] is True


def test_a_missing_safety_copy_takes_the_moved_clip_back(prepared):
    """Tester note 57: the journal remains but the safety copy was removed."""
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "a.mp4", 5.0)), "scene": 3})
    before = (job / "veo_clips" / "03.mp4").read_text()
    _killed_import(job, 3, finished=False)
    for keep in job.glob(".keep-*"):
        keep.unlink()
    bridge.clips({"job": str(job)})
    assert (job / "veo_clips" / "03.mp4").read_text() == before


def test_assemble_first_undoes_a_killed_import(all_clips):
    """Tester note 59: never assemble a half-written clip."""
    bridge, job, _ = all_clips
    before = (job / "veo_clips" / "03.mp4").read_text()
    _killed_import(job, 3, finished=False)
    bridge.assemble({"job": str(job), "record_topic": False})
    assert (job / "veo_clips" / "03.mp4").read_text() == before
    assert not (job / ".importing.json").exists()


@pytest.fixture
def all_clips(prepared):
    bridge, job, downloads = prepared
    for scene in range(1, 5):
        src = _video(downloads, f"s{scene}.mp4", 5.0)
        bridge.add_clip({"job": str(job), "src": str(src), "scene": scene})
    return bridge, job, downloads


def test_video_stage_lists_missing_clips(prepared):
    bridge, job, downloads = prepared
    bridge.add_clip({"job": str(job), "src": str(_video(downloads, "a.mp4", 5.0)), "scene": 1})
    stage = bridge.video({"job": str(job)})
    assert stage["narrated"] and not stage["ready"] and stage["video"] is None
    assert [m["index"] for m in stage["missing"]] == [2, 3, 4]
    with pytest.raises(BridgeError, match=r"Clips are missing for: 2 · Step 1, 3 · Step 2, 4"):
        bridge.assemble({"job": str(job), "record_topic": False})


def test_assemble_builds_the_video_and_reports_each_step(all_clips, monkeypatch):
    bridge, job, _ = all_clips
    steps = []
    monkeypatch.setattr(
        bridge.server, "notify", lambda method, p: steps.append((p["stage"], p.get("index")))
    )
    stage = bridge.assemble({"job": str(job), "record_topic": False})
    assert (job / "video.mp4").read_text() == "final video"
    assert stage["ready"] and stage["video"] == str(job / "video.mp4") and not stage["stale"]
    assert stage["thumbnails"] and stage["upload_text"]
    assert (job / "scenes" / "04.mp4").read_text().endswith("+cta"), "the outro gets the banner"
    assert [s for s in steps if s[0] == "fit"] == [("fit", 1), ("fit", 2), ("fit", 3), ("fit", 4)]
    assert [s[0] for s in steps if s[0] != "fit"] == [
        "join",
        "subtitles",
        "mix",
        "thumbnails",
        "upload_text",
    ]
    assert not (job / ".assembling.json").exists() and not (job / ".video-previous.mp4").exists()
    assert bridge._module("topics").LOGGED == []


def test_assemble_records_the_topic_by_default(all_clips):
    bridge, job, _ = all_clips
    bridge.assemble({"job": str(job)})
    assert bridge._module("topics").LOGGED[-1] == "How to poach an egg"


@pytest.mark.parametrize(
    ("step", "message"),
    [
        ("fit", "stopped at fitting the clips: Invalid data found"),
        ("subtitles", "stopped at making the subtitles: a part of the video engine is missing"),
        ("mix", "stopped at mixing the sound: Conversion failed!"),
    ],
)
def test_a_failed_build_keeps_the_previous_video(all_clips, monkeypatch, step, message):
    bridge, job, _ = all_clips
    bridge.assemble({"job": str(job), "record_topic": False})
    monkeypatch.setenv("FAIL_AT", step)
    with pytest.raises(BridgeError, match=message):
        bridge.assemble({"job": str(job), "record_topic": False})
    assert (job / "video.mp4").read_text() == "final video"
    assert not (job / ".assembling.json").exists() and not (job / ".video-previous.mp4").exists()


def test_a_failed_first_build_leaves_no_video(all_clips, monkeypatch):
    bridge, job, _ = all_clips
    monkeypatch.setenv("FAIL_AT", "mix")
    with pytest.raises(BridgeError):
        bridge.assemble({"job": str(job), "record_topic": False})
    assert not (job / "video.mp4").exists()


def test_a_killed_build_is_undone_by_the_next_call(all_clips):
    """Cancel kills the worker mid-build: the half-written video must never count as done."""
    bridge, job, _ = all_clips
    bridge.assemble({"job": str(job), "record_topic": False})
    import os as _os

    _os.replace(job / "video.mp4", job / ".video-previous.mp4")
    (job / ".assembling.json").write_text("{}")
    (job / "video.mp4").write_text("half")
    stage = bridge.video({"job": str(job)})
    assert (job / "video.mp4").read_text() == "final video" and stage["video"]
    assert not (job / ".assembling.json").exists()


def test_video_is_stale_after_a_clip_changes(all_clips):
    bridge, job, _ = all_clips
    bridge.assemble({"job": str(job), "record_topic": False})
    import os as _os

    old = (job / "video.mp4").stat().st_mtime - 10
    _os.utime(job / "video.mp4", (old, old))
    assert bridge.video({"job": str(job)})["stale"] is True


def test_assemble_refuses_when_the_script_changed(all_clips):
    bridge, job, _ = all_clips
    (job / "timing.json").write_text(json.dumps({"scene_durations": [1.0, 1.0]}))
    with pytest.raises(BridgeError, match="Make the narration again"):
        bridge.assemble({"job": str(job), "record_topic": False})


def test_a_build_killed_before_the_old_video_was_set_aside_keeps_it(all_clips):
    """Tester note 67: the marker is written first; the old video must survive a kill there."""
    bridge, job, _ = all_clips
    bridge.assemble({"job": str(job), "record_topic": False})
    (job / ".assembling.json").write_text(json.dumps({"moved": True}))
    assert bridge.video({"job": str(job)})["video"]
    assert (job / "video.mp4").read_text() == "final video"


def test_a_killed_first_build_leaves_no_video(all_clips):
    bridge, job, _ = all_clips
    (job / ".assembling.json").write_text(json.dumps({"moved": False}))
    (job / "video.mp4").write_text("half")
    assert bridge.video({"job": str(job)})["video"] is None
    assert not (job / ".assembling.json").exists()


def test_a_missing_narration_recording_is_not_ready(all_clips):
    """Tester note 70."""
    bridge, job, _ = all_clips
    (job / "narration.wav").unlink()
    stage = bridge.video({"job": str(job)})
    assert stage["narrated"] is False and stage["ready"] is False
    with pytest.raises(BridgeError, match="Make the narration first"):
        bridge.assemble({"job": str(job), "record_topic": False})


def test_an_unexpected_step_error_still_keeps_the_previous_video(all_clips, monkeypatch):
    """Tester note 72: a KeyError from a legacy step gives the plain message too."""
    bridge, job, _ = all_clips
    bridge.assemble({"job": str(job), "record_topic": False})

    def broken(_job, _data, _parts):
        raise KeyError("thumbnail")

    monkeypatch.setattr(bridge._module("subtitles"), "make_subs", broken)
    with pytest.raises(BridgeError, match="stopped at making the subtitles"):
        bridge.assemble({"job": str(job), "record_topic": False})
    assert (job / "video.mp4").read_text() == "final video"
    assert not (job / ".assembling.json").exists()


# ---- upload (TF-00021) ----------------------------------------------------------------------


def test_upload_text_is_split_into_the_fields_youtube_asks_for():
    from takeforge_worker.shorts_bridge import parse_upload_text

    text = (
        "TITLE:\nHow to Froth Milk #shorts #coffee\n\nDESCRIPTION:\nLine one.\nLine two.\n\n"
        "#shorts #howto #coffee\n"
    )
    assert parse_upload_text(text) == {
        "title": "How to Froth Milk #shorts #coffee",
        "description": "Line one.\nLine two.",
        "hashtags": "#shorts #howto #coffee",
    }
    assert parse_upload_text("garbage") == {"title": "", "description": "", "hashtags": ""}


def test_captions_for_tiktok_and_reels_keep_title_and_tags_and_cut_the_description():
    from takeforge_worker.shorts_bridge import CAPTION_LIMIT, captions

    c = captions(
        "Crisp toast #toast #Kitchen", "Butter edge to edge.", "#shorts #kitchen #tips #a #b #c #d"
    )
    assert c["tiktok"] == "Crisp toast\n\nButter edge to edge.\n\n#toast #Kitchen #tips #a #b #c #d"
    assert c["instagram"].endswith("#toast #Kitchen #tips #a #b")
    long = captions("Title", "x" * 5000, "#one #two")
    assert len(long["tiktok"]) <= CAPTION_LIMIT
    assert long["tiktok"].startswith("Title\n\n") and long["tiktok"].endswith("…\n\n#one #two")
    assert captions("", "", "") == {"tiktok": "", "instagram": ""}


def test_upload_before_the_build_is_not_ready(prepared):
    bridge, job, _ = prepared
    result = bridge.upload({"job": str(job)})
    assert result["ready"] is False and result["published"] is None


def test_mark_published_with_and_without_a_link(all_clips):
    bridge, job, _ = all_clips
    with pytest.raises(BridgeError, match="Build the video first"):
        bridge.save_published({"job": str(job), "published": True})
    bridge.assemble({"job": str(job), "record_topic": False})
    upload = bridge.upload({"job": str(job)})
    assert upload["ready"] and upload["title"] == "How to Poach an Egg" and upload["thumbnails"]
    done = bridge.save_published(
        {"job": str(job), "published": True, "url": "https://youtube.com/shorts/abcDEF12345"}
    )
    assert done["published"]["url"] == "https://youtube.com/shorts/abcDEF12345"
    assert done["published"]["at"]
    plain = bridge.save_published({"job": str(job), "published": True, "url": ""})
    assert plain["published"]["url"] is None
    undone = bridge.save_published({"job": str(job), "published": False})
    assert undone["published"] is None and not (job / "published.json").exists()


@pytest.mark.parametrize(
    "url",
    [
        "http://youtube.com/shorts/abcDEF12345",
        "https://evil.example/shorts/abcDEF12345",
        "https://youtube.com.evil.example/shorts/abcDEF12345",
        "javascript:alert(1)",
        "https://youtube.com/shorts/abc DEF",
    ],
)
def test_mark_published_refuses_links_that_are_not_youtube(all_clips, url):
    bridge, job, _ = all_clips
    bridge.assemble({"job": str(job), "record_topic": False})
    with pytest.raises(BridgeError, match="not a YouTube link"):
        bridge.save_published({"job": str(job), "published": True, "url": url})
    assert not (job / "published.json").exists()


def test_the_users_own_upload_text_survives_a_rebuild_and_can_be_taken_back(all_clips):
    bridge, job, _ = all_clips
    call = {"job": str(job), "record_topic": False}
    bridge.assemble(call)
    made = bridge.upload(call)
    assert made["edited"] is False
    text = {"title": " My \n title ", "description": "One\r\n#two", "hashtags": "a, #b#ç. (#d) -"}
    mine = bridge.save_upload_text({**call, "text": text})
    expected = {"title": "My title", "description": "One\n#two", "hashtags": "#a #b #ç #d"}
    assert {k: mine[k] for k in expected} == expected and mine["edited"]
    assert "My title" in mine["captions"]["tiktok"]
    bridge.assemble(call)
    assert bridge.upload(call)["title"] == "My title"
    assert bridge.save_upload_text({**call, "text": made["original"]}) == made
    assert not (job / "upload_edit.json").exists()


@pytest.mark.parametrize(
    ("change", "says"),
    [
        ({"title": "  "}, "empty"),
        ({"title": "x" * 101}, "101 characters"),
        ({"description": "ç" * 2600}, "too long"),
        ({"description": "a <b>"}, "< and >"),
    ],
)
def test_upload_text_youtube_would_refuse_is_not_saved(all_clips, change, says):
    bridge, job, _ = all_clips
    text = {"title": "t", "description": "d", "hashtags": "", **change}
    with pytest.raises(BridgeError, match=says):
        bridge.save_upload_text({"job": str(job), "text": text})
    assert not (job / "upload_edit.json").exists()


def test_a_damaged_upload_edit_falls_back_to_the_builds_text(all_clips):
    bridge, job, _ = all_clips
    bridge.assemble({"job": str(job), "record_topic": False})
    (job / "upload_edit.json").write_text('{"title": 3}')
    result = bridge.upload({"job": str(job)})
    assert result["title"] and not result["edited"]


def test_a_damaged_published_file_reads_as_not_published(all_clips):
    bridge, job, _ = all_clips
    (job / "published.json").write_text("[1, 2]")
    assert bridge.upload({"job": str(job)})["published"] is None


def test_a_failure_after_the_video_is_made_keeps_the_new_video(all_clips, monkeypatch):
    """Tester note 69: only the extras failed, so the finished video is not thrown away."""
    bridge, job, _ = all_clips

    def broken(_job, _data, _parts):
        raise RuntimeError("no font")

    monkeypatch.setattr(bridge._module("thumbnails"), "make_thumbnails", broken)
    result = bridge.assemble({"job": str(job), "record_topic": False})
    assert result["video"] and "thumbnails" in result["warning"]
    assert not (job / ".assembling.json").exists() and not (job / ".video-previous.mp4").exists()
    assert not (job / ".video-previous-extras").exists()


def test_a_stopped_rebuild_gives_back_the_upload_text_of_the_previous_video(all_clips):
    """Tester note 68: youtube.txt and the thumbnails belong to the video they were made for."""
    bridge, job, _ = all_clips
    bridge.assemble({"job": str(job), "record_topic": False})
    old_text = (job / "youtube.txt").read_text()
    (job / "thumbnail_1.png").write_text("old cover")
    os.environ["FAIL_AT"] = "mix"
    try:
        with pytest.raises(BridgeError):
            bridge.assemble({"job": str(job), "record_topic": False})
    finally:
        del os.environ["FAIL_AT"]
    assert (job / "youtube.txt").read_text() == old_text
    assert (job / "thumbnail_1.png").read_text() == "old cover"
    assert not (job / ".video-previous-extras").exists()


def test_a_killed_rebuild_gives_back_the_upload_text_too(all_clips):
    bridge, job, _ = all_clips
    bridge.assemble({"job": str(job), "record_topic": False})
    old_text = (job / "youtube.txt").read_text()
    # What a build killed mid-way leaves: marker, the old video and extras set aside, new junk.
    (job / ".assembling.json").write_text(json.dumps({"moved": True}))
    os.replace(job / "video.mp4", job / ".video-previous.mp4")
    (job / ".video-previous-extras").mkdir()
    os.replace(job / "youtube.txt", job / ".video-previous-extras" / "youtube.txt")
    (job / "youtube.txt").write_text("from the stopped build")
    (job / "video.mp4").write_text("half")
    assert bridge.video({"job": str(job)})["video"]
    assert (job / "youtube.txt").read_text() == old_text
    assert (job / "video.mp4").read_text() == "final video"


@pytest.mark.parametrize("at", ["thumbnails", "upload_text"])
def test_a_rebuild_whose_app_is_gone_gives_back_the_old_video_and_its_text(
    all_clips, monkeypatch, at
):
    """The app quit: the next progress message fails, which is not a failed thumbnail."""
    bridge, job, _ = all_clips
    bridge.assemble({"job": str(job), "record_topic": False})
    (job / "youtube.txt").write_text("old text")
    (job / "video.mp4").write_text("old video")

    def notify(_method, params):
        if params["stage"] == at:
            raise BrokenPipeError(32, "Broken pipe")

    monkeypatch.setattr(bridge.server, "notify", notify)
    with pytest.raises(BridgeError):
        bridge.assemble({"job": str(job), "record_topic": False})
    assert (job / "youtube.txt").read_text() == "old text"
    assert (job / "video.mp4").read_text() == "old video"
    assert not (job / ".assembling.json").exists()


@pytest.mark.parametrize("at", range(8))
@pytest.mark.parametrize("again", [None, *range(8)])
def test_a_rebuild_killed_at_any_file_change_keeps_the_old_video_whole(
    all_clips, monkeypatch, at, again
):
    """``again``: the recovery is killed as well, at that change."""
    bridge, job, _ = all_clips
    call = {"job": str(job), "record_topic": False}
    bridge.assemble(call)
    files = ("video.mp4", "youtube.txt", "captions.srt", "thumbnail_1.png", "thumbnail_2.png")
    for name in files:
        (job / name).write_text("old")

    def last(_job, _data):
        for name in files[1:]:
            (job / name).write_text("new")
        raise Killed

    with monkeypatch.context() as patch:
        patch.setattr(bridge._module("youtube"), "write_youtube", last)
        _die_at(patch, at)
        with pytest.raises(Killed):
            bridge.assemble(call)
    if again is not None:
        with monkeypatch.context() as patch, contextlib.suppress(Killed):
            _die_at(patch, again)
            bridge.video(call)
    bridge.video(call)
    assert {name: (job / name).read_text() for name in files} == dict.fromkeys(files, "old")
    assert not [p.name for p in job.iterdir() if p.name.startswith((".video", ".assembl"))]


def test_a_build_killed_by_version_0_1_3_before_it_moved_the_extras_keeps_them(all_clips):
    bridge, job, _ = all_clips
    bridge.assemble({"job": str(job), "record_topic": False})
    old_text = (job / "youtube.txt").read_text()
    (job / ".assembling.json").write_text(json.dumps({"moved": True}))
    os.replace(job / "video.mp4", job / ".video-previous.mp4")
    assert bridge.video({"job": str(job)})["video"]
    assert (job / "youtube.txt").read_text() == old_text


def test_a_recording_that_cannot_be_kept_says_so_plainly(fake_bridge, monkeypatch):
    bridge, job = fake_bridge
    _approved(job)

    def full(_source, _target):
        raise OSError(28, "No space left on device")

    monkeypatch.setattr(os, "replace", full)
    with pytest.raises(BridgeError, match="disk is not full"):
        bridge.prepare({"job": str(job)})


def test_reworded_script_with_the_same_scene_count_is_refused(all_clips):
    """Tester note 73."""
    bridge, job, _ = all_clips
    data = json.loads((job / "scenario.json").read_text())
    data["scenes"][0]["narration"] = "Completely different words that were never recorded."
    (job / "scenario.json").write_text(json.dumps(data))
    with pytest.raises(BridgeError, match="language changed"):
        bridge.assemble({"job": str(job), "record_topic": False})


def test_a_folder_in_the_place_of_the_journal_gets_a_clear_message(prepared):
    """Tester note 62: not the misleading "cannot write" remedy."""
    bridge, job, downloads = prepared
    (job / ".importing.json").mkdir()
    src = _video(downloads, "gemini.mp4", 6.0)
    with pytest.raises(BridgeError, match="in the way"):
        bridge.add_clip({"job": str(job), "src": str(src), "scene": 1})


def test_a_kill_between_the_safety_copy_and_the_journal_going_undoes_the_import(prepared):
    """Tester note 66: the import counts as cancelled (it never replied), so the previous
    clip comes back from old_clips/ and the new one goes; nothing is left behind."""
    bridge, job, _ = prepared
    clip = bridge._clip_path(job, 2)
    clip.parent.mkdir(parents=True, exist_ok=True)
    clip.write_text("NEW")
    old = job / "old_clips"
    old.mkdir()
    (old / f"{clip.stem}_20261214-2200.mp4").write_text("OLD")
    (job / ".importing.json").write_text(
        json.dumps(
            {
                "clip": clip.name,
                "keep": f".keep-{clip.name}",
                "old_clips": False,
                "kept_before": [],
                "kept_stamps": {},
            }
        )
    )
    bridge.clips({"job": str(job)})
    assert clip.read_text() == "OLD"
    assert not (job / ".importing.json").exists() and not old.exists()


def test_a_same_named_copy_written_since_is_not_counted_as_before(prepared):
    """Tester note 65: legacy names moved clips by the second, so a name can be reused."""
    bridge, job, _ = prepared
    clip = bridge._clip_path(job, 2)
    clip.parent.mkdir(parents=True, exist_ok=True)
    clip.write_text("NEW")
    old = job / "old_clips"
    old.mkdir()
    name = f"{clip.stem}_20261214-2200.mp4"
    (old / name).write_text("OLD, overwritten within the same second")
    (job / ".importing.json").write_text(
        json.dumps(
            {
                "clip": clip.name,
                "keep": f".keep-{clip.name}",
                "old_clips": True,
                "kept_before": [name],
                "kept_stamps": {name: [3, 1]},
            }
        )
    )
    bridge.clips({"job": str(job)})
    assert clip.read_text() == "OLD, overwritten within the same second"


def test_prepare_reads_with_the_voice_chosen_in_settings(fake_bridge):
    bridge, job = fake_bridge
    _approved(job)
    tts, cfg = bridge._module("tts"), bridge._module("config").CFG
    used: list[str] = []
    real = tts.make_voice

    def spy(scenes, job_dir, lang):
        used.append(cfg["voice"])
        return real(scenes, job_dir, lang)

    tts.make_voice = spy
    result = bridge.prepare({"job": str(job), "voice": "am_michael"})
    assert used == ["am_michael"]
    assert result["voice"] == "am_michael"
    # The legacy default is back for anything else that reads it.
    assert cfg["voice"] == "af_bella"


def test_a_voice_sample_is_recorded_once_per_voice_and_speed(fake_bridge):
    bridge, _job = fake_bridge
    (bridge.root / "settings.json").write_text("{}")
    tts, cfg = bridge._module("tts"), bridge._module("config").CFG
    real, used = tts.make_voice, []

    def spy(scenes, folder, lang):
        used.append(cfg["voice"])
        return real(scenes, folder, lang)

    tts.make_voice = spy
    first = bridge.voice_sample({"voice": "bf_emma"})
    assert Path(first).is_file() and bridge.voice_sample({"voice": "bf_emma"}) == first
    (bridge.root / "settings.json").write_text('{"speech_speed": 1.2}')
    assert bridge.voice_sample({"voice": "bf_emma"}) != first
    assert used == ["bf_emma", "bf_emma"] and cfg["voice"] == "af_bella"
    assert [p.suffix for p in Path(first).parent.iterdir()] == [".wav", ".wav"]
    with pytest.raises(BridgeError, match="not a voice name"):
        bridge.voice_sample({"voice": "../x"})

    def offline(*_a):
        raise OSError("no route to host")

    tts.make_voice = offline
    with pytest.raises(BridgeError, match="check the connection"):
        bridge.voice_sample({"voice": "am_puck"})


def test_prepare_refuses_a_voice_that_is_not_a_voice_name(fake_bridge):
    bridge, job = fake_bridge
    _approved(job)
    with pytest.raises(BridgeError):
        bridge.prepare({"job": str(job), "voice": "../../etc/passwd"})


def test_clip_prompts_ask_for_the_action_first_not_an_exact_length():
    legacy = "a single continuous shot, exactly 6 seconds long, no cuts"
    assert _action_first(legacy) == (
        "a single continuous shot, with the key action at the very start and finished within "
        "the first 6 seconds, then the same shot held calmly, no cuts"
    )
    assert _action_first("a single continuous shot, short, no cuts").endswith("short, no cuts")


def test_a_drawn_scene_becomes_a_preview_in_its_own_folder(fake_bridge, tmp_path):
    bridge, job = fake_bridge
    frames = tmp_path / "frames.mjpeg"
    frames.write_bytes(b"jpegs\xff\xd9")
    params = {"job": str(job), "scene": 2, "frames": str(frames), "fps": 30}
    result = bridge.claude_scene(params)
    assert result["path"] == str(job / "claude_scenes" / "scene-02.mp4")
    assert [f.name for f in (job / "claude_scenes").iterdir()] == ["scene-02.mp4"]


def test_missing_frames_write_nothing(fake_bridge, tmp_path):
    bridge, job = fake_bridge
    empty = tmp_path / "empty.mjpeg"
    empty.write_bytes(b"")
    cut = tmp_path / "cut.mjpeg"
    cut.write_bytes(b"\xff\xd8 one \xff\xd9\xff\xd8 half")
    for frames, fps in [(tmp_path / "no.mjpeg", 30), (empty, 30), (cut, 30), (Path(__file__), 0)]:
        with pytest.raises(BridgeError, match="did not arrive"):
            bridge.claude_scene({"job": str(job), "scene": 1, "frames": str(frames), "fps": fps})
    assert not (job / "claude_scenes").exists()


def test_painted_frames_become_a_gif_only_in_the_pictures_folder(fake_bridge, tmp_path):
    bridge, job = fake_bridge
    frames = tmp_path / "frames.mjpeg"
    frames.write_bytes(b"jpegs\xff\xd9")
    folder = bridge.root / "pictures" / "20261231-020000_a-cat"
    folder.mkdir(parents=True)
    params = {"picture": str(folder), "frames": str(frames), "fps": 15}
    assert bridge.picture_gif(params)["path"] == str(folder / "new.gif")
    assert [f.name for f in folder.iterdir()] == ["new.gif"]
    for wrong in (job, folder.parent, folder / ".." / ".."):
        with pytest.raises(BridgeError, match="not in the pictures folder"):
            bridge.picture_gif({**params, "picture": str(wrong)})
    with pytest.raises(BridgeError, match="did not arrive"):
        bridge.picture_gif({**params, "fps": 0})


def test_a_gif_is_refused_before_its_drawing_without_ffmpeg(fake_bridge, monkeypatch):
    bridge, _ = fake_bridge
    monkeypatch.setattr("shutil.which", lambda _name: None)
    with pytest.raises(BridgeError, match="Install media tools"):
        bridge.gif_ready({})


def test_the_pipeline_code_is_takeforges_own_and_reads_data_from_the_folder(tmp_path):
    """TF-00096: the modules come from takeforge_worker.shorts; the folder only gives data."""
    (tmp_path / "settings.json").write_text('{"voice": "af_bella"}')
    bridge = ShortsBridge(Server(), tmp_path)
    utils = bridge._module("ffmpeg_utils")
    assert utils.__name__ == "takeforge_worker.shorts.ffmpeg_utils"
    # Settings shows the pack's default place, the prompts use the worker's: they are one text.
    pack = Path(__file__).parents[3] / "packs/youtube-short-howto/casting.toml"
    assert f'default_set = "{bridge._module("config").VEO_SET}"' in pack.read_text("utf-8")


def test_carousel_replaces_slides_only_when_every_slide_drew(fake_bridge, monkeypatch):
    """TF-00115/00121: a failed draw keeps the earlier slides; leftovers of a killed draw go."""
    import types

    bridge, job = fake_bridge
    (job / "scenario.json").write_text(
        json.dumps({"title": "Eggs", "verified_steps": {"steps": ["simmer", "swirl"]}})
    )
    fonts = job.parent / "fonts"
    fonts.mkdir()
    (fonts / "Poppins-Bold.ttf").write_bytes(b"font")
    out = job / "carousel"
    out.mkdir()
    (out / "slide-01.png").write_bytes(b"old")
    (out / "new-slide-09.png").write_bytes(b"killed")
    fail = {"on": 2}

    def ffmpeg(args, cwd=None):
        if fail["on"] and args[-1].endswith(f"{fail['on']:02d}.png"):
            raise RuntimeError("FFmpeg error:\nboom")
        (Path(cwd) / args[-1]).write_bytes(b"new")

    modules = {
        "language": types.SimpleNamespace(
            job_language=lambda _job: {}, font_name=lambda _lang, usual: usual
        ),
        "config": types.SimpleNamespace(FONTS=fonts),
        "ffmpeg_utils": types.SimpleNamespace(ffmpeg=ffmpeg),
    }
    monkeypatch.setattr(bridge, "_module", lambda name: modules[name])
    with pytest.raises(BridgeError, match="earlier ones are kept"):
        bridge.carousel({"job": str(job)})
    assert sorted(p.name for p in out.iterdir()) == ["slide-01.png"]
    assert (out / "slide-01.png").read_bytes() == b"old"

    fail["on"] = 0
    (out / "new-slide-09.png").write_bytes(b"killed")
    result = bridge.carousel({"job": str(job)})
    assert [Path(p).name for p in result["carousel"]] == [
        "slide-01.png",
        "slide-02.png",
        "slide-03.png",
    ]
    assert sorted(p.name for p in out.iterdir()) == ["slide-01.png", "slide-02.png", "slide-03.png"]


@pytest.mark.parametrize(
    ("given", "plain"),
    [
        ("\\\\?\\C:\\Users\\me\\output\\job", "C:\\Users\\me\\output\\job"),
        ("\\\\?\\UNC\\host\\share\\output\\job", "\\\\host\\share\\output\\job"),
        ("C:\\Users\\me\\output\\job", "C:\\Users\\me\\output\\job"),
        ("/Users/me/output/job", "/Users/me/output/job"),
    ],
)
def test_windows_extended_paths_lose_their_prefix(given, plain):
    assert plain_path(given) == plain


@pytest.mark.skipif(sys.platform != "win32", reason="the prefix exists only on Windows")
def test_a_canonical_windows_path_from_the_app_is_accepted(fake_bridge):
    bridge, job = fake_bridge
    assert bridge._job({"job": "\\\\?\\" + str(job.resolve())}) == job.resolve()


def test_a_job_folder_that_is_a_link_is_refused(fake_bridge):
    bridge, job = fake_bridge
    # Even a link to a real video of the same folder: it could be re-pointed after the check.
    link = job.parent / "linked"
    try:
        link.symlink_to(job, target_is_directory=True)
    except OSError:
        pytest.skip("this system does not let the test make a link")
    with pytest.raises(BridgeError, match="not in the videos folder"):
        bridge._job({"job": str(link)})
    assert bridge._job({"job": str(job)}) == job


@pytest.mark.skipif(sys.platform != "win32", reason="junctions exist only on Windows")
def test_a_job_folder_that_is_a_junction_is_refused(fake_bridge):
    import _winapi

    bridge, job = fake_bridge
    junction = job.parent / "joined"
    _winapi.CreateJunction(str(job), str(junction))
    with pytest.raises(BridgeError, match="not in the videos folder"):
        bridge._job({"job": str(junction)})


def test_a_changed_look_is_told_until_the_video_is_built_again(all_clips):
    bridge, job, _downloads = all_clips
    settings = bridge.root / "settings.json"
    settings.write_text("{}")
    params = {"job": str(job)}
    assert bridge.assemble(params)["restyled"] is False
    bridge.save_style({"speed": 1.2, "musicLevel": 0.3})  # neither is used by this build
    bridge.save_style({"accent": bridge.style({})["accent"].swapcase()})  # the same colour
    assert bridge.video(params)["restyled"] is False
    bridge.save_style({"size": 90})
    assert bridge.video(params)["restyled"] is True

    def broken(*_a, **_k):
        raise RuntimeError("no")

    render, fit = bridge._module("render"), bridge._module("render").fit_clip
    render.fit_clip = broken
    with pytest.raises(BridgeError):
        bridge.assemble(params)
    assert bridge.video(params)["restyled"] is True  # the video is still the old one
    render.fit_clip = fit
    assert bridge.assemble(params)["restyled"] is False
    (job / "built_style.json").unlink()
    assert bridge.video(params)["restyled"] is False  # a video from before this was kept
