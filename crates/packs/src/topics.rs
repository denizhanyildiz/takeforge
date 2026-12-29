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

/// Lower-case, without "how to", single-spaced: what two topics are compared on.
fn norm(text: &str) -> Vec<char> {
    let lower = text.to_lowercase().replace("how to", " ");
    lower
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .collect()
}

/// Length of the longest common block of `a[alo..ahi]` and `b[blo..bhi]`: (start in a, start in b,
/// length). Ties go to the earliest start in `a`, then in `b`, like Python's `difflib`.
#[allow(clippy::needless_range_loop)] // indices are the result, not just a lookup
fn longest(
    a: &[char],
    b: &[char],
    (alo, ahi): (usize, usize),
    (blo, bhi): (usize, usize),
) -> (usize, usize, usize) {
    let (mut best_i, mut best_j, mut best) = (alo, blo, 0);
    let mut prev = vec![0usize; bhi - blo + 1];
    for i in alo..ahi {
        let mut row = vec![0usize; bhi - blo + 1];
        for j in blo..bhi {
            if a[i] == b[j] {
                let k = prev[j - blo] + 1;
                row[j - blo + 1] = k;
                if k > best {
                    (best_i, best_j, best) = (i + 1 - k, j + 1 - k, k);
                }
            }
        }
        prev = row;
    }
    (best_i, best_j, best)
}

/// Similarity of two topics in 0..=1, rounded to three places: Python's
/// `difflib.SequenceMatcher(None, a, b).ratio()` on the normalised texts.
// shortcut: difflib's "popular character" shortcut for texts of 200+ characters is not ported;
// topics and titles are a few dozen characters. Port it if long texts are ever compared.
pub fn similarity(a: &str, b: &str) -> f64 {
    let (a, b) = (norm(a), norm(b));
    let total = a.len() + b.len();
    if total == 0 {
        return 1.0;
    }
    let mut matched = 0;
    let mut todo = vec![((0, a.len()), (0, b.len()))];
    while let Some((ar, br)) = todo.pop() {
        let (i, j, k) = longest(&a, &b, ar, br);
        if k == 0 {
            continue;
        }
        matched += k;
        if ar.0 < i && br.0 < j {
            todo.push(((ar.0, i), (br.0, j)));
        }
        if i + k < ar.1 && j + k < br.1 {
            todo.push(((i + k, ar.1), (j + k, br.1)));
        }
    }
    let ratio = 2.0 * matched as f64 / total as f64;
    // Python `round(x, 3)` rounds exact ties to even (0.0625 -> 0.062).
    (ratio * 1000.0).round_ties_even() / 1000.0
}

/// The best `limit` logged videos for `topic`, most similar first, each with a `score`.
pub fn similar(topic: &str, topics: &[Value], limit: usize) -> Vec<Value> {
    let mut scored: Vec<Value> = topics
        .iter()
        .map(|t| {
            let score = [text(t, "topic"), text(t, "title")]
                .iter()
                .map(|c| similarity(topic, c))
                .fold(0.0, f64::max);
            let mut t = t.clone();
            if let Some(o) = t.as_object_mut() {
                o.insert("score".into(), json!(score));
            }
            t
        })
        .collect();
    // Stable sort: equal scores keep the log's order, like Python's `sort(reverse=True)`.
    scored.sort_by(|x, y| {
        let g = |v: &Value| v.get("score").and_then(Value::as_f64).unwrap_or(0.0);
        g(y).total_cmp(&g(x))
    });
    scored.truncate(limit);
    scored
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
    #[allow(clippy::unwrap_used)]
    fn similarity_equals_the_legacy_difflib_ratio() {
        let fixture: Value =
            serde_json::from_str(include_str!("../tests/golden/similar.json")).unwrap();
        let pairs = fixture["pairs"].as_array().unwrap();
        assert!(pairs.len() > 300);
        for p in pairs {
            let (a, b) = (p[0].as_str().unwrap(), p[1].as_str().unwrap());
            assert_eq!(similarity(a, b), p[2].as_f64().unwrap(), "{a:?} vs {b:?}");
        }
    }

    #[test]
    fn the_closest_video_comes_first_and_equal_scores_keep_log_order() {
        let log = vec![
            json!({"topic": "How to boil an egg"}),
            json!({"topic": "How to peel garlic", "title": "Peel garlic fast"}),
            json!({"topic": "peel garlic"}),
        ];
        let found = similar("How to peel garlic", &log, 2);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0]["topic"], "How to peel garlic");
        assert_eq!(found[0]["score"], 1.0);
        assert_eq!(found[1]["topic"], "peel garlic");
    }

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

    #[test]
    fn topic_log_equals_the_legacy_one() {
        let t: Value =
            serde_json::from_str(include_str!("../tests/golden/topics.json")).expect("fixture");
        let mut list = Vec::new();
        for pair in t["seq"].as_array().expect("fixture") {
            append(
                &mut list,
                pair[0].as_str().expect("fixture"),
                pair[1].as_str(),
                "2026-12-21",
            );
        }
        assert_eq!(Value::Array(list.clone()), t["final"]);
        assert_eq!(summary(&list), t["summary"].as_str().expect("fixture"));
    }
}
