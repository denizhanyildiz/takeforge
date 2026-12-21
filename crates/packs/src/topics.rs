//! The log of video topics already made (TF-00063, ported from `topics.py`): prevents making the
//! same topic twice.
//!
//! **Owns:** the list's shape, a readable summary for the writer, and the idempotent append.
//! **Never:** touches a file or the clock (the caller loads and saves the list and passes today's
//! date), or decides what is "similar": the writer reads [`summary`] and judges.
//! **Invariant:** the same topic (case and surrounding spaces ignored) is never logged twice.
// shortcut: duplicates are exact matches only, like the legacy log; a fuzzy match over titles
// (ARCHITECTURE §6 rule 9) is not built yet, add it when the topic log has enough entries to need it.

use serde_json::{json, Value};

/// The saved list from its JSON text; anything that is not a JSON list counts as empty.
pub fn parse(text: &str) -> Vec<Value> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(list)) => list,
        _ => Vec::new(),
    }
}

fn text<'a>(entry: &'a Value, key: &str) -> &'a str {
    entry.get(key).and_then(Value::as_str).unwrap_or("")
}

/// A readable list for the writer: title, and the topic when it differs.
pub fn summary(topics: &[Value]) -> String {
    topics
        .iter()
        .map(|t| {
            let topic = text(t, "topic");
            let title = if text(t, "title").is_empty() {
                topic
            } else {
                text(t, "title")
            };
            if !topic.is_empty() && topic != title {
                format!("- {title}  (topic: {topic})")
            } else {
                format!("- {title}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The title (or topic) of an already logged video with the same topic, if any.
pub fn find_duplicate(topics: &[Value], topic: &str) -> Option<String> {
    let key = topic.trim().to_lowercase();
    if key.is_empty() {
        return None;
    }
    topics
        .iter()
        .find(|t| text(t, "topic").trim().to_lowercase() == key)
        .map(|t| {
            let title = text(t, "title");
            (if title.is_empty() {
                text(t, "topic")
            } else {
                title
            })
            .to_owned()
        })
}

/// Add a produced video's topic unless it is already logged. `date` is today as `YYYY-MM-DD`.
pub fn append(topics: &mut Vec<Value>, topic: &str, title: Option<&str>, date: &str) {
    let key = topic.trim().to_lowercase();
    if !key.is_empty()
        && topics
            .iter()
            .any(|t| text(t, "topic").trim().to_lowercase() == key)
    {
        return;
    }
    topics.push(json!({
        "topic": topic,
        "title": title.unwrap_or(""),
        "date": date,
        "source": "assemble",
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_is_idempotent_and_ignores_case_and_spaces() {
        let mut list = Vec::new();
        append(
            &mut list,
            "How to peel a pomegranate",
            Some("Peel it"),
            "2026-12-21",
        );
        append(
            &mut list,
            "  how to PEEL a pomegranate ",
            None,
            "2026-12-22",
        );
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["date"], "2026-12-21");
        append(&mut list, "", None, "2026-12-22");
        append(&mut list, "", None, "2026-12-22");
        assert_eq!(list.len(), 3, "an empty topic is never a duplicate");
    }

    #[test]
    fn find_duplicate_ignores_case_and_empty_topics() {
        let list = parse(r#"[{"topic":"Boil an egg","title":"Egg"}]"#);
        assert_eq!(find_duplicate(&list, " boil AN egg"), Some("Egg".into()));
        assert_eq!(find_duplicate(&list, ""), None);
        assert_eq!(find_duplicate(&list, "Peel it"), None);
    }

    #[test]
    fn summary_shows_the_topic_only_when_it_differs_from_the_title() {
        let list = parse(
            r#"[{"topic":"a","title":"A title"},{"topic":"same","title":"same"},{"topic":"only"}]"#,
        );
        assert_eq!(summary(&list), "- A title  (topic: a)\n- same\n- only");
    }

    #[test]
    fn a_broken_or_non_list_file_is_an_empty_log() {
        assert!(parse("{").is_empty());
        assert!(parse(r#"{"a":1}"#).is_empty());
    }
}
