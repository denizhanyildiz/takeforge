"""YouTube text: title (+2-3 hashtags) and description (+5-6 hashtags) -> youtube.txt."""


def write_youtube(job, data):
    title = (data.get("title") or "").strip()
    title_line = (title + " " + " ".join(data.get("title_hashtags") or [])).strip()
    tags = " ".join(data.get("hashtags") or [])
    # The voice of another language comes from a model whose licence asks that viewers are told.
    note = (data.get("language") or {}).get("ai_note")
    text = "\n\n".join(t for t in ((data.get("description") or "").strip(), note) if t)
    (job / "youtube.txt").write_text(
        f"TITLE:\n{title_line}\n\nDESCRIPTION:\n{text}\n\n{tags}\n",
        encoding="utf-8",
    )
