"""Entry point: ``python -m takeforge_worker [--idle-timeout S] [--shorts-root DIR]``.

The host launches the worker with the Python environment that can import the media stack
(for M1: the legacy shorts pipeline's environment) and talks JSON-RPC over stdin/stdout.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from .rpc import Server
from .stdio import claim_stdout_for_rpc


def main() -> int:
    parser = argparse.ArgumentParser(prog="takeforge-worker")
    parser.add_argument(
        "--idle-timeout",
        type=float,
        default=60.0,
        help="exit after this many seconds without a request (default: 60)",
    )
    parser.add_argument(
        "--shorts-root",
        type=Path,
        default=None,
        help="legacy shorts pipeline folder; enables the shorts.* methods",
    )
    args = parser.parse_args()

    rpc_out = claim_stdout_for_rpc()  # before anything can print
    server = Server(idle_timeout=args.idle_timeout)
    if args.shorts_root is not None:
        from .shorts_bridge import ShortsBridge

        ShortsBridge(server, args.shorts_root)
    reason = server.serve(stdout=rpc_out)
    print(f"takeforge-worker exiting: {reason}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
