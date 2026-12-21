//! Turning a pasted or loaded scenario into the normalised form the rest of the pipeline reads
//! (TF-00066; ported from the legacy `models.Scenario` + `script.validate_scenario`).
//!
//! **Owns:** the shape check (types, defaults, key order, extra keys kept), the scene rules
//! (enough scenes, non-empty narration, no call to action inside a scene) and the hype clean-up.
//! **Never:** reads or writes files; decides what is *good* (that is the lint and the reviewer).
//! **Invariants:** the result has the legacy key order (declared fields first, then extras, in
//! the order given), a missing outro stays `null`, and every problem is listed, not only the first.
// shortcut: problem texts are plain words, not pydantic's exact messages; the golden test compares
// the *places* that fail. Match the wording if a screen ever depends on it.

use serde_json::{json, Map, Value};

use crate::pack::Pack;
use crate::topics::similarity;

/// A pasted reply longer than this is not a scenario (a real one is a few kilobytes).
const MAX_CHARS: usize = 200_000;

/// Below this similarity a pasted scenario is probably about another subject (a warning only).
const TOPIC_MISMATCH_BELOW: f64 = 0.5;

/// Parse a scenario pasted from a chat reply: bare JSON, a fenced block (the first that parses),
/// or JSON inside a short chat preamble (first `{` to last `}`). Errors are plain words.
pub fn extract_json(text: &str) -> Result<Value, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Paste the JSON reply from your chat first.".into());
    }
    if text.chars().count() > MAX_CHARS {
        return Err("That paste is far too long for a scenario; copy only the JSON reply.".into());
    }
    let mut candidates: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find("```") {
        let after = &rest[open + 3..];
        // The fence line may carry a language tag; the body starts on the next line.
        let Some(nl) = after.find('\n') else { break };
        let (tag, body) = (after[..nl].trim(), &after[nl + 1..]);
        let Some(close) = body.find("```") else { break };
        if tag.is_empty() || tag.eq_ignore_ascii_case("json") {
            candidates.push(&body[..close]);
        }
        rest = &body[close + 3..];
    }
    candidates.push(text);
    if let (Some(a), Some(b)) = (text.find('{'), text.rfind('}')) {
        if a < b {
            candidates.push(&text[a..=b]);
        }
    }
    let mut first_error = None;
    for c in candidates {
        match serde_json::from_str::<Value>(c) {
            Ok(v @ Value::Object(_)) => return Ok(v),
            Ok(_) => {}
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    match first_error {
        None => Err("The reply must be one JSON object ({ ... }), not a list or text.".into()),
        Some(e) => Err(format!(
            "The reply is not valid JSON (line {}, column {}: {e}). Ask the chat to reply with the JSON only, then paste it again.",
            e.line(),
            e.column()
        )),
    }
}

/// A warning when the pasted scenario's topic or title look unrelated to the job's topic. Never
/// blocks: the job topic is kept either way.
pub fn topic_mismatch(job_topic: &str, pasted: &Value) -> Option<String> {
    if job_topic.trim().is_empty() {
        return None;
    }
    let best = ["topic", "title"]
        .iter()
        .filter_map(|k| pasted.get(k).and_then(Value::as_str))
        .filter(|c| !c.trim().is_empty() && c.trim() != "How to ...")
        .map(|c| (similarity(job_topic, c), c))
        .fold(None::<(f64, &str)>, |best, x| match best {
            Some(b) if b.0 >= x.0 => Some(b),
            _ => Some(x),
        })?;
    (best.0 < TOPIC_MISMATCH_BELOW).then(|| {
        format!(
            "Heads-up: the pasted scenario looks like it is about “{}”, but this video is “{job_topic}”. It was saved anyway — check it is the right reply.",
            best.1
        )
    })
}

fn is_str_list(v: &Value) -> bool {
    v.as_array().is_some_and(|l| l.iter().all(Value::is_string))
}

/// Copy the keys of `src` that are not in `declared`, keeping their order.
fn extras(src: &Map<String, Value>, declared: &[&str], out: &mut Map<String, Value>) {
    for (k, v) in src {
        if !declared.contains(&k.as_str()) {
            out.insert(k.clone(), v.clone());
        }
    }
}

/// A string field with a default (`None` default = required). Records a problem when the value
/// is present and not a string.
fn text(
    src: &Map<String, Value>,
    key: &str,
    at: &str,
    default: Option<&str>,
    bad: &mut Vec<String>,
) -> Value {
    match (src.get(key), default) {
        (Some(Value::String(s)), _) => Value::String(s.clone()),
        (Some(_), _) => {
            bad.push(format!("{at}{key}: must be text"));
            Value::Null
        }
        (None, Some(d)) => Value::String(d.to_owned()),
        (None, None) => {
            bad.push(format!("{at}{key}: is missing"));
            Value::Null
        }
    }
}

fn list_of_text(src: &Map<String, Value>, key: &str, bad: &mut Vec<String>) -> Value {
    match src.get(key) {
        None => json!([]),
        Some(v) if is_str_list(v) => v.clone(),
        Some(_) => {
            bad.push(format!("{key}: must be a list of text"));
            Value::Null
        }
    }
}

impl Pack {
    /// Check `data` against the scenario shape and rules, and return it normalised with banned
    /// hype removed. Every problem found is returned, in plain words.
    pub fn normalize_scenario(&self, data: &Value) -> Result<Value, Vec<String>> {
        let Some(src) = data.as_object() else {
            return Err(vec!["scenario: must be one JSON object".into()]);
        };
        let mut bad = Vec::new();
        let mut out = Map::new();
        out.insert("title".into(), text(src, "title", "", Some(""), &mut bad));
        out.insert(
            "title_hashtags".into(),
            list_of_text(src, "title_hashtags", &mut bad),
        );
        out.insert(
            "description".into(),
            text(src, "description", "", Some(""), &mut bad),
        );
        out.insert("hashtags".into(), list_of_text(src, "hashtags", &mut bad));
        out.insert(
            "thumbnail_hook".into(),
            list_of_text(src, "thumbnail_hook", &mut bad),
        );
        let bible = match src.get("visual_bible") {
            None => json!({}),
            Some(Value::Object(m)) if m.values().all(Value::is_string) => Value::Object(m.clone()),
            Some(_) => {
                bad.push("visual_bible: must map names to text".into());
                Value::Null
            }
        };
        out.insert("visual_bible".into(), bible);

        let mut scenes = Vec::new();
        match src.get("scenes") {
            None => bad.push("scenes: is missing".into()),
            Some(Value::Array(list)) => {
                for (i, scene) in list.iter().enumerate() {
                    let at = format!("scenes.{i}.");
                    let Some(s) = scene.as_object() else {
                        bad.push(format!("scenes.{i}: must be an object"));
                        continue;
                    };
                    let mut o = Map::new();
                    let n = text(s, "narration", &at, None, &mut bad);
                    let n = match n {
                        Value::String(t) if t.trim().is_empty() => {
                            bad.push(format!("{at}narration: is empty"));
                            Value::Null
                        }
                        Value::String(t) => {
                            if self.cta.is_match(t.trim()) {
                                bad.push(
                                    "scenes: a scene has a call to action (subscribe/follow); it belongs only in the outro"
                                        .into(),
                                );
                            }
                            Value::String(t.trim().to_owned())
                        }
                        other => other,
                    };
                    o.insert("narration".into(), n);
                    let veo = match s.get("veo_prompt") {
                        None | Some(Value::Null) => Value::Null,
                        Some(Value::String(t)) => Value::String(t.clone()),
                        Some(_) => {
                            bad.push(format!("{at}veo_prompt: must be text"));
                            Value::Null
                        }
                    };
                    o.insert("veo_prompt".into(), veo);
                    extras(s, &["narration", "veo_prompt"], &mut o);
                    scenes.push(Value::Object(o));
                }
                if list.len() < self.min_scenes {
                    bad.push(format!(
                        "scenes: not enough scenes (at least {})",
                        self.min_scenes
                    ));
                }
            }
            Some(_) => bad.push("scenes: must be a list".into()),
        }
        out.insert("scenes".into(), Value::Array(scenes));

        let outro = match src.get("outro") {
            None | Some(Value::Null) => Value::Null,
            Some(Value::Object(m)) => {
                let mut o = Map::new();
                o.insert(
                    "narration".into(),
                    text(m, "narration", "outro.", Some(""), &mut bad),
                );
                o.insert(
                    "veo_prompt".into(),
                    text(m, "veo_prompt", "outro.", Some(""), &mut bad),
                );
                extras(m, &["narration", "veo_prompt"], &mut o);
                Value::Object(o)
            }
            Some(_) => {
                bad.push("outro: must be an object".into());
                Value::Null
            }
        };
        out.insert("outro".into(), outro);
        extras(
            src,
            &[
                "title",
                "title_hashtags",
                "description",
                "hashtags",
                "thumbnail_hook",
                "visual_bible",
                "scenes",
                "outro",
            ],
            &mut out,
        );
        if !bad.is_empty() {
            return Err(bad);
        }
        let mut out = Value::Object(out);
        self.lint.sanitize_hype(&mut out);
        Ok(out)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use std::path::Path;

    use super::*;

    fn pack() -> Pack {
        Pack::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/youtube-short-howto"))
            .unwrap()
    }

    #[test]
    fn a_reply_is_found_in_bare_json_a_fence_or_chat_text() {
        for text in [
            r#"{"a": 1}"#,
            "Sure!\n```json\n{\"a\": 1}\n```\nHope it helps",
            "Here it is: {\"a\": 1} thanks",
            "```\n{\"a\": 1}\n```",
        ] {
            assert_eq!(extract_json(text).unwrap()["a"], 1, "{text}");
        }
        assert!(extract_json("  ").unwrap_err().contains("Paste"));
        assert!(extract_json("[1, 2]")
            .unwrap_err()
            .contains("one JSON object"));
        assert!(extract_json("{ nope }")
            .unwrap_err()
            .contains("not valid JSON"));
        assert!(extract_json(&"x".repeat(MAX_CHARS + 1))
            .unwrap_err()
            .contains("too long"));
        // A broken first fence does not hide a good one later.
        assert!(extract_json("```json\n{bad}\n```\n```json\n{\"a\":1}\n```").is_ok());
    }

    #[test]
    fn a_reply_about_another_subject_gets_a_warning_but_the_right_one_does_not() {
        let same = json!({"topic": "How to peel garlic", "title": "Peel garlic"});
        assert!(topic_mismatch("How to peel garlic", &same).is_none());
        let other = json!({"topic": "How to tie a tie", "title": "How to ..."});
        assert!(topic_mismatch("How to peel garlic", &other)
            .unwrap()
            .contains("tie a tie"));
        assert!(topic_mismatch("", &other).is_none());
        assert!(topic_mismatch("x", &json!({"title": "How to ..."})).is_none());
    }

    #[test]
    fn normalising_equals_the_legacy_result() {
        let fx: Value =
            serde_json::from_str(include_str!("../tests/golden/scenario.json")).unwrap();
        let p = pack();
        for case in fx["cases"].as_array().unwrap() {
            let got = p.normalize_scenario(&case["input"]);
            match case["output"].as_object() {
                Some(_) => {
                    let got = got.unwrap_or_else(|e| panic!("{}: {e:?}", case["input"]));
                    // Compare as text: it also checks the key order.
                    assert_eq!(
                        serde_json::to_string(&got).unwrap(),
                        serde_json::to_string(&case["output"]).unwrap(),
                        "{}",
                        case["input"]
                    );
                }
                None => {
                    let problems = got.expect_err(&case["input"].to_string());
                    let places: Vec<&str> = case["places"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| v.as_str().unwrap())
                        .collect();
                    for place in places {
                        assert!(
                            problems.iter().any(|p| p.starts_with(place)),
                            "{}: no problem at {place}: {problems:?}",
                            case["input"]
                        );
                    }
                }
            }
        }
    }
}
