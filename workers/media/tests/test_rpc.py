"""Tests for the JSON-RPC server, including the real stdio process lifecycle."""

import json
import subprocess
import sys
import time

from takeforge_worker.rpc import METHOD_NOT_FOUND, PARSE_ERROR, Server


def test_ping_and_errors():
    s = Server()
    assert s.handle_line('{"jsonrpc":"2.0","id":1,"method":"ping"}')["result"] == "pong"
    assert s.handle_line("not json")["error"]["code"] == PARSE_ERROR
    assert s.handle_line('{"jsonrpc":"2.0","id":2,"method":"nope"}')["error"]["code"] == (
        METHOD_NOT_FOUND
    )
    assert s.handle_line('{"jsonrpc":"2.0","method":"ping"}') is None  # notification


def test_handler_exception_is_reported_not_raised():
    s = Server()

    @s.method("boom")
    def boom(_params):
        raise ValueError("bad input")

    err = s.handle_line('{"jsonrpc":"2.0","id":3,"method":"boom"}')["error"]
    assert "ValueError: bad input" in err["message"]


def _spawn(idle: float) -> subprocess.Popen:
    return subprocess.Popen(
        [sys.executable, "-m", "takeforge_worker", "--idle-timeout", str(idle)],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )


def test_process_answers_then_shuts_down():
    p = _spawn(idle=5)
    out, err = p.communicate(
        '{"jsonrpc":"2.0","id":1,"method":"ping"}\n{"jsonrpc":"2.0","id":2,"method":"shutdown"}\n',
        timeout=10,
    )
    replies = [json.loads(line) for line in out.splitlines()]
    assert [r["result"] for r in replies] == ["pong", "bye"]
    assert "shutdown" in err and p.returncode == 0


def test_process_exits_when_idle():
    p = _spawn(idle=0.3)
    start = time.monotonic()
    p.wait(timeout=10)  # stdin stays open: only the idle timeout can end it
    assert time.monotonic() - start < 5
    assert "idle" in p.stderr.read()
    p.stdin.close()
