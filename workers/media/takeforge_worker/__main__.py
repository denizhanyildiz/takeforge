"""Entry point: ``python -m takeforge_worker [--idle-timeout SECONDS]``."""

from __future__ import annotations

import argparse
import sys

from .rpc import Server


def main() -> int:
    parser = argparse.ArgumentParser(prog="takeforge-worker")
    parser.add_argument(
        "--idle-timeout",
        type=float,
        default=60.0,
        help="exit after this many seconds without a request (default: 60)",
    )
    args = parser.parse_args()
    reason = Server(idle_timeout=args.idle_timeout).serve()
    print(f"takeforge-worker exiting: {reason}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
