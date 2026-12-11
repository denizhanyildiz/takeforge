"""Bridge tests.

Pure logic is tested with fixtures; the integration tests run against the real legacy pipeline
only when it is present on this machine (``TAKEFORGE_SHORTS_ROOT`` or ``~/Documents/shorts``),
and are skipped elsewhere (e.g. CI).
"""

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

from takeforge_worker.rpc import Server
from takeforge_worker.shorts_bridge import BridgeError, ShortsBridge, similar_topics

PRODUCED = [
    {"topic": "How to peel a pomegranate", "title": "How to Peel a Pomegranate"},
    {"topic": "How to brew loose-leaf tea", "title": "How to Brew Loose-Leaf Tea"},
]

LEGACY = Path(os.environ.get("TAKEFORGE_SHORTS_ROOT", "~/Documents/shorts")).expanduser()
needs_legacy = pytest.mark.skipif(
    not (LEGACY / "shorts" / "__init__.py").exists(), reason="legacy shorts pipeline not present"
)


def test_similar_topics_ranks_near_duplicates_first():
    ranked = similar_topics("how to peel pomegranate", PRODUCED)
    assert ranked[0]["topic"] == "How to peel a pomegranate"
    assert ranked[0]["score"] >= 0.8
    assert ranked[1]["score"] < 0.8


def test_missing_pipeline_gives_actionable_error(tmp_path):
    bridge = ShortsBridge(Server(), tmp_path)
    with pytest.raises(BridgeError, match="Settings → Pipeline"):
        bridge.topics({})


def test_bridge_errors_reach_the_ui_verbatim(tmp_path):
    server = Server()
    ShortsBridge(server, tmp_path)
    reply = server.handle_line('{"jsonrpc":"2.0","id":1,"method":"shorts.topics"}')
    assert reply["error"]["code"] == -32000
    assert reply["error"]["message"].startswith("No shorts pipeline found")


@pytest.mark.parametrize(
    ("method", "params", "expected"),
    [
        ("shorts.new_job", {}, "Type a topic first."),
        ("shorts.check", {}, "Missing 'job'."),
        ("shorts.add_clip", {"job": "/nonexistent"}, "has no scenario.json"),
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
def test_check_and_cast_return_structured_report(tmp_path):
    jobs = sorted((LEGACY / "output").glob("*/scenario.json"))
    if not jobs:
        pytest.skip("no legacy job with a scenario.json")
    job = tmp_path / "job"
    job.mkdir()
    shutil.copy(jobs[0], job / "scenario.json")
    check, cast = _rpc(
        [
            {"id": 1, "method": "shorts.check", "params": {"job": str(job)}},
            {"id": 2, "method": "shorts.cast", "params": {"job": str(job)}},
        ]
    )
    report = check["result"]
    assert set(report) == {"ready", "cast", "slop", "realism"}
    assert all({"severity", "where", "message"} <= set(f) for f in report["slop"])
    assert isinstance(cast["result"]["entities"], list)
