"""Persistent log of the video topics that have been made (produced_topics.json).

Purpose: prevent making the same topic twice. Duplicate checking is now done by the MANAGER
(Claude): when picking a new topic it reads this list (via topics_summary) and, if a very
similar one exists, does not produce it. On a successful assembly the topic is appended here
(append_topic). The log survives even if `output/` is cleared; it lives in the project root.
"""

import json
import os
import sys
from datetime import date, datetime

from .config import TOPICS_LOG


def load_topics():
    """Return the saved topic list (empty if none)."""
    if TOPICS_LOG.exists():
        try:
            data = json.loads(TOPICS_LOG.read_text(encoding="utf-8"))
            return data if isinstance(data, list) else []
        except Exception:
            return []
    return []


def _is_list(raw):
    try:
        return isinstance(json.loads(raw.decode("utf-8")), list)
    except ValueError:
        return False


def topics_summary(topics):
    """A readable list for the manager (title + topic)."""
    rows = []
    for t in topics:
        title = t.get("title") or t.get("topic") or ""
        topic = t.get("topic") or ""
        rows.append(f"- {title}" + (f"  (topic: {topic})" if topic and topic != title else ""))
    return "\n".join(rows)


def append_topic(topic, title=None):
    """Append a produced video's topic to the log (idempotent: skips if already logged).

    A damaged log is set aside, never overwritten: it may still hold every other topic. The new
    one is written through a temporary file, so stopping here cannot damage it."""
    topics = load_topics()
    if not topics and TOPICS_LOG.exists() and not _is_list(TOPICS_LOG.read_bytes()):
        aside = f"{TOPICS_LOG.stem}.damaged-{datetime.now():%Y%m%d-%H%M%S}.json"
        os.replace(TOPICS_LOG, TOPICS_LOG.with_name(aside))
        print(f"warning: the topic log was damaged; it is kept as {aside}", file=sys.stderr)
    key = (topic or "").strip().lower()
    if key and any((t.get("topic", "").strip().lower() == key) for t in topics):
        return topics  # already logged (e.g. re-running assemble) -> no duplicate
    topics.append(
        {
            "topic": topic,
            "title": title or "",
            "date": date.today().isoformat(),
            "source": "assemble",
        }
    )
    tmp = TOPICS_LOG.with_name(TOPICS_LOG.name + ".tmp")
    tmp.write_text(json.dumps(topics, indent=2, ensure_ascii=False), encoding="utf-8")
    os.replace(tmp, TOPICS_LOG)
    return topics
