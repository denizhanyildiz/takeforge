"""Minimal line-delimited JSON-RPC 2.0 server with an idle timeout.

Why a reader thread instead of ``select``: ``select`` does not work on pipes on Windows, and the
worker must behave the same on macOS and Windows. The thread only moves lines into a bounded
queue; all handling happens on the main thread.
"""

from __future__ import annotations

import json
import queue
import sys
import threading
from collections.abc import Callable
from typing import IO, Any

Handler = Callable[[dict[str, Any]], Any]

# JSON-RPC 2.0 error codes.
PARSE_ERROR = -32700
INVALID_REQUEST = -32600
METHOD_NOT_FOUND = -32601
INTERNAL_ERROR = -32603
#: Application error whose message is written for the end user (exception has ``public = True``).
USER_ERROR = -32000

_EOF = object()


class Server:
    """Dispatches requests to registered handlers until shutdown, EOF or idle timeout."""

    def __init__(self, idle_timeout: float = 60.0) -> None:
        self.idle_timeout = idle_timeout
        self._handlers: dict[str, Handler] = {}
        self._running = True
        self._out: IO[str] | None = None
        self.method("ping")(lambda _params: "pong")
        self.method("shutdown")(self._shutdown)

    def method(self, name: str) -> Callable[[Handler], Handler]:
        """Decorator that registers a handler for ``name``."""

        def register(fn: Handler) -> Handler:
            self._handlers[name] = fn
            return fn

        return register

    def notify(self, method: str, params: dict[str, Any]) -> None:
        """Send a JSON-RPC notification (no id), e.g. progress events, during a request."""
        self._write({"jsonrpc": "2.0", "method": method, "params": params})

    def _write(self, message: dict[str, Any]) -> None:
        if self._out is None:
            return  # not serving (unit tests call handlers directly)
        self._out.write(json.dumps(message, separators=(",", ":")) + "\n")
        self._out.flush()

    def _shutdown(self, _params: dict[str, Any]) -> str:
        self._running = False
        return "bye"

    def handle_line(self, line: str) -> dict[str, Any] | None:
        """Handle one request line; returns the response (``None`` for notifications)."""
        try:
            req = json.loads(line)
        except json.JSONDecodeError as exc:
            return _error(None, PARSE_ERROR, f"parse error: {exc.msg}")
        if not isinstance(req, dict) or req.get("jsonrpc") != "2.0" or "method" not in req:
            return _error(
                req.get("id") if isinstance(req, dict) else None, INVALID_REQUEST, "invalid request"
            )
        req_id = req.get("id")
        handler = self._handlers.get(req["method"])
        if handler is None:
            return _error(req_id, METHOD_NOT_FOUND, f"unknown method {req['method']!r}")
        try:
            result = handler(req.get("params") or {})
        except Exception as exc:  # report, never crash the worker
            if getattr(exc, "public", False):
                return _error(req_id, USER_ERROR, str(exc))
            return _error(req_id, INTERNAL_ERROR, f"{type(exc).__name__}: {exc}")
        if req_id is None:
            return None
        return {"jsonrpc": "2.0", "id": req_id, "result": result}

    def serve(self, stdin: IO[str] = sys.stdin, stdout: IO[str] = sys.stdout) -> str:
        """Run until shutdown/EOF/idle. Returns the reason, for logging and tests."""
        self._out = stdout
        lines: queue.Queue[object] = queue.Queue(maxsize=64)

        def reader() -> None:
            for raw in stdin:
                lines.put(raw)
            lines.put(_EOF)

        threading.Thread(target=reader, name="rpc-reader", daemon=True).start()
        while self._running:
            try:
                item = lines.get(timeout=self.idle_timeout)
            except queue.Empty:
                return "idle"
            if item is _EOF:
                return "eof"
            response = self.handle_line(str(item))
            if response is not None:
                self._write(response)
        return "shutdown"


def _error(req_id: Any, code: int, message: str) -> dict[str, Any]:
    return {"jsonrpc": "2.0", "id": req_id, "error": {"code": code, "message": message}}
