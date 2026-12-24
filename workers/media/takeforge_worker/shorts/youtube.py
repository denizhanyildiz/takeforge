"""YouTube text: title (+2-3 hashtags) and description (+5-6 hashtags) -> youtube.txt."""


def write_youtube(job, data):
    title = (data.get("title") or "").strip()
    title_line = (title + " " + " ".join(data.get("title_hashtags") or [])).strip()
    tags = " ".join(data.get("hashtags") or [])
    (job / "youtube.txt").write_text(
        f"TITLE:\n{title_line}\n\nDESCRIPTION:\n{(data.get('description') or '').strip()}\n\n{tags}\n",
        encoding="utf-8",
    )
