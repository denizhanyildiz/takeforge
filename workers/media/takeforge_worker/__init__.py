"""Takeforge media worker.

Spawned on demand by the Rust core, speaks JSON-RPC 2.0 over stdio (one JSON object per line),
and exits on its own after an idle timeout so it never holds memory between jobs
(docs/PERFORMANCE.md rule 1, ADR-0002).
"""

__version__ = "0.1.0"
