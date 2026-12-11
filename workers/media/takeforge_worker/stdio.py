"""Protect the JSON-RPC channel from stray output.

The worker's stdout carries JSON-RPC and nothing else. Legacy code (rich console, FFmpeg child
processes, libraries) writes to stdout freely, which would corrupt the protocol. At start-up we
move the protocol to a private duplicate of file descriptor 1 and point fd 1 — and Python's
``sys.stdout`` — at stderr, so every other write becomes log output for the host to show.
Works on macOS and Windows (``os.dup``/``os.dup2`` exist on both).
"""

from __future__ import annotations

import os
import sys
from typing import IO


def claim_stdout_for_rpc() -> IO[str]:
    """Return a text stream bound to the original stdout; redirect fd 1 to stderr."""
    sys.stdout.flush()
    rpc_fd = os.dup(1)
    os.dup2(2, 1)  # child processes inherit fd 1 -> they now log to stderr
    sys.stdout = sys.stderr
    return os.fdopen(rpc_fd, "w", encoding="utf-8", buffering=1)
