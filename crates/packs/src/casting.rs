//! Casting (TF-00062, ported from the shorts pipeline `casting.py`): every visible thing in a
//! video gets a fixed look that the user approved, because whatever a prompt leaves open the
//! video model invents differently in every clip.
//!
//! **Owns:** finding the castable things a prompt mentions, which of them the scenario's
//! `visual_bible` does not describe, the cast list and the question sheet for the user, and the
//! gate "cast approved?".
//! **Never:** decides a look itself. Living beings (people, hands, animals) are `ask_always`:
//! they are never filled in silently, and the gate stays closed until `casting_confirmed` is
//! true. The words and attributes per category are pack data (`casting.toml`).
//! **Invariant:** output equals the legacy Python on the golden fixtures (`tests/golden/casting.json`).
// shortcut: a non-text `visual_bible` value (the schema says text only) is searched and printed as
// compact JSON; legacy used Python's `json.dumps` and `str(dict)`, so only that unsupported case
// differs. Revisit if a bible ever holds nested objects.

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

/// Errors loading `casting.toml`.
#[derive(Debug, Error)]
pub enum CastingError {
    /// The file is malformed.
    #[error("invalid casting.toml: {0}")]
    Toml(#[from] toml::de::Error),
    /// A word could not be turned into a pattern.
    #[error("invalid casting word `{0}`")]
    Word(String),
}

#[derive(Deserialize)]
struct File {
    default_hands: String,
    default_set: String,
    ignore: Vec<String>,
    setting_attributes: Vec<String>,
    category: Vec<Category>,
}

/// One kind of visible thing.
#[derive(Debug, Clone, Deserialize)]
pub struct Category {
    /// Name, e.g. `person`.
    pub name: String,
    /// Living beings: never decided silently.
    pub ask_always: bool,
    /// Words that signal it in a prompt.
    pub words: Vec<String>,
    /// What the user must decide about it.
    pub attributes: Vec<String>,
}

/// A castable thing a prompt mentions but the bible does not describe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uncovered {
    /// The word as found, e.g. `knife`.
    pub word: String,
    /// Its category name.
    pub category: String,
    /// Where it appears: `scene 2`, `outro`.
    pub scenes: Vec<String>,
}

/// One line of the cast list.
#[derive(Debug, Clone, PartialEq)]
pub struct CastRow {
    /// Bible key or word.
    pub entity: String,
    /// Category name (`setting`, `other` for unknown).
    pub category: String,
    /// Current description, `None` when missing.
    pub description: Option<Value>,
    /// Scenes it appears in (only for missing entries).
    pub scenes: Vec<String>,
    /// What the user must decide.
    pub attributes: Vec<String>,
    /// Never decided silently.
    pub ask_always: bool,
}

/// The loaded casting rules.
pub struct Casting {
    /// Channel presenter hands used when a video does not describe its own.
    pub default_hands: String,
    /// Place used when neither the channel nor the video names one.
    pub default_set: String,
    categories: Vec<Category>,
    ignore: Vec<String>,
    setting_attributes: Vec<String>,
    /// (word, category index, pattern), longest word first.
    lexicon: Vec<(String, usize, Regex)>,
    /// "No people", "no hands or pets": things a prompt keeps out of the picture.
    absent: Regex,
}

fn word_re(word: &str) -> Result<Regex, CastingError> {
    Regex::new(&format!(r"(?i)\b{}(?:e?s)?\b", regex::escape(word)))
        .map_err(|_| CastingError::Word(word.to_owned()))
}

fn prompts_of(data: &Value) -> Vec<(String, String)> {
    let text = |v: &Value| {
        v.get("veo_prompt")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let mut out: Vec<(String, String)> = data
        .get("scenes")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .enumerate()
        .map(|(i, s)| (format!("scene {}", i + 1), text(s)))
        .collect();
    if let Some(outro) = data
        .get("outro")
        .filter(|o| o.as_object().is_some_and(|m| !m.is_empty()))
    {
        out.push(("outro".into(), text(outro)));
    }
    out
}

impl Casting {
    /// Load from the text of `casting.toml`.
    pub fn from_toml(text: &str) -> Result<Self, CastingError> {
        let f: File = toml::from_str(text)?;
        let mut lexicon = Vec::new();
        for (i, c) in f.category.iter().enumerate() {
            for w in &c.words {
                lexicon.push((w.clone(), i, word_re(w)?));
            }
        }
        // Longest first, so 'paper towel' is not also counted as 'towel'. Stable, like Python's sort.
        lexicon.sort_by_key(|(w, _, _)| std::cmp::Reverse(w.chars().count()));
        let words: Vec<String> = lexicon.iter().map(|(w, _, _)| regex::escape(w)).collect();
        let thing = format!(
            r"(?:(?:other|visible|human|extra|additional|more)\s+)*(?:{})(?:e?s)?",
            words.join("|")
        );
        let absent = Regex::new(&format!(
            r"\b(?:no|without)\s+{thing}(?:(?:,\s+{thing})*,?\s+n?or\s+{thing})*\b"
        ))
        .map_err(|_| CastingError::Word("no ...".into()))?;
        Ok(Self {
            absent,
            default_hands: f.default_hands,
            default_set: f.default_set,
            categories: f.category,
            ignore: f.ignore,
            setting_attributes: f.setting_attributes,
            lexicon,
        })
    }

    fn category(&self, name: &str) -> Option<&Category> {
        self.categories.iter().find(|c| c.name == name)
    }

    /// `(word, category)` for every castable thing a text shows, in the order found. "No people"
    /// shows none, and asking for their look would put them into the clip.
    pub fn entities_in(&self, text: &str) -> Vec<(String, String)> {
        let text = text.to_lowercase();
        let mut t = self.absent.replace_all(&text, " ").into_owned();
        let mut found = Vec::new();
        for (w, cat, re) in &self.lexicon {
            if self.ignore.contains(w) || !re.is_match(&t) {
                continue;
            }
            found.push((w.clone(), self.categories[*cat].name.clone()));
            t = re.replace_all(&t, " ").into_owned();
        }
        found
    }

    fn bible_text<'a>(bible: impl Iterator<Item = (&'a String, &'a Value)>) -> String {
        let mut parts = Vec::new();
        for (k, v) in bible {
            parts.push(k.clone());
            parts.push(v.as_str().map_or_else(|| v.to_string(), str::to_owned));
        }
        parts.join(" ").to_lowercase()
    }

    /// Things the prompts mention that the `visual_bible` does not describe. Presenter hands are
    /// skipped when `hands_default` is given (the channel decides them).
    pub fn uncovered(&self, data: &Value, hands_default: &str) -> Vec<Uncovered> {
        let bible = || {
            data.get("visual_bible")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
        };
        let covered = Self::bible_text(bible());
        // "The hands of a young woman" does not say how a woman in the scene looks.
        let without_hands = Self::bible_text(bible().filter(|(k, _)| k.to_lowercase() != "hands"));
        let mut miss: Vec<Uncovered> = Vec::new();
        for (label, prompt) in prompts_of(data) {
            for (w, cat) in self.entities_in(&prompt) {
                if cat == "hands" && !hands_default.is_empty() {
                    continue;
                }
                let described = if cat == "hands" {
                    &covered
                } else {
                    &without_hands
                };
                if word_re(&w).is_ok_and(|re| re.is_match(described)) {
                    continue;
                }
                match miss.iter_mut().find(|m| m.word == w) {
                    Some(m) => m.scenes.push(label.clone()),
                    None => miss.push(Uncovered {
                        word: w,
                        category: cat,
                        scenes: vec![label.clone()],
                    }),
                }
            }
        }
        miss
    }

    /// Every visible thing with its description and what the user must approve.
    pub fn cast_list(&self, data: &Value, hands_default: &str) -> Vec<CastRow> {
        let mut rows = Vec::new();
        if let Some(bible) = data.get("visual_bible").and_then(Value::as_object) {
            for (key, desc) in bible {
                if key.to_lowercase() == "setting" {
                    rows.push(CastRow {
                        entity: "setting".into(),
                        category: "setting".into(),
                        description: Some(desc.clone()),
                        scenes: vec![],
                        attributes: self.setting_attributes.clone(),
                        ask_always: false,
                    });
                    continue;
                }
                let own = desc.as_str().unwrap_or("");
                let cat = self
                    .entities_in(&format!("{key} {own}"))
                    .into_iter()
                    .next()
                    .map_or_else(|| "other".to_owned(), |(_, c)| c);
                let known = self.category(&cat);
                rows.push(CastRow {
                    entity: key.clone(),
                    category: cat,
                    description: Some(desc.clone()),
                    scenes: vec![],
                    attributes: known
                        .map_or_else(|| vec!["look".to_owned()], |c| c.attributes.clone()),
                    ask_always: known.is_some_and(|c| c.ask_always),
                });
            }
        }
        let hands = self.category("hands");
        if !hands_default.is_empty()
            && prompts_of(data)
                .iter()
                .any(|(_, p)| self.entities_in(p).iter().any(|(_, c)| c == "hands"))
        {
            rows.insert(
                0,
                CastRow {
                    entity: "hands (channel default)".into(),
                    category: "hands".into(),
                    description: Some(Value::String(hands_default.to_owned())),
                    scenes: vec![],
                    attributes: hands.map_or_else(Vec::new, |c| c.attributes.clone()),
                    ask_always: true,
                },
            );
        }
        for u in self.uncovered(data, hands_default) {
            let c = self.category(&u.category);
            rows.push(CastRow {
                entity: u.word,
                category: u.category,
                description: None,
                scenes: u.scenes,
                attributes: c.map_or_else(Vec::new, |c| c.attributes.clone()),
                ask_always: c.is_some_and(|c| c.ask_always),
            });
        }
        rows
    }

    /// `(ok, problems)`: ok only when nothing is undescribed and the user approved the cast.
    pub fn status(&self, data: &Value, hands_default: &str) -> (bool, Vec<String>) {
        let mut problems = Vec::new();
        let miss = self.uncovered(data, hands_default);
        if !miss.is_empty() {
            let list: Vec<String> = miss
                .iter()
                .map(|u| format!("{} ({}, {})", u.word, u.category, u.scenes.join(", ")))
                .collect();
            problems.push(format!(
                "not described in visual_bible: {}",
                list.join(", ")
            ));
        }
        if data.get("casting_confirmed") != Some(&Value::Bool(true)) {
            problems
                .push("cast not approved by the user yet (casting_confirmed is not true)".into());
        }
        (problems.is_empty(), problems)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use serde_json::json;

    use super::*;

    fn casting() -> Casting {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packs/youtube-short-howto/casting.toml");
        Casting::from_toml(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn golden() -> Value {
        serde_json::from_str(include_str!("../tests/golden/casting.json")).unwrap()
    }

    #[test]
    fn entities_equal_the_legacy_ones() {
        let c = casting();
        for pair in golden()["entities"].as_array().unwrap() {
            let got: Vec<Value> = c
                .entities_in(pair[0].as_str().unwrap())
                .into_iter()
                .map(|(w, cat)| json!([w, cat]))
                .collect();
            // Legacy returned a dict; compare as list of pairs in insertion order.
            let want: Vec<Value> = pair[1]
                .as_object()
                .unwrap()
                .iter()
                .map(|(w, cat)| json!([w, cat]))
                .collect();
            assert_eq!(got, want, "{}", pair[0]);
        }
    }

    #[test]
    fn cast_list_status_and_questions_equal_the_legacy_ones() {
        let c = casting();
        let g = golden();
        assert!(c.default_hands.len() > 40);
        for case in g["cases"].as_array().unwrap() {
            let (data, hands) = (&case["data"], case["hands"].as_str().unwrap());
            let rows: Vec<Value> = c
                .cast_list(data, hands)
                .into_iter()
                .map(|r| {
                    let mut row = json!({"entity": r.entity, "category": r.category,
                        "description": r.description, "attributes": r.attributes,
                        "ask_always": r.ask_always});
                    if !r.scenes.is_empty() {
                        row["scenes"] = json!(r.scenes);
                    }
                    row
                })
                .collect();
            assert_eq!(Value::Array(rows), case["cast_list"], "{case}");
            let (ok, problems) = c.status(data, hands);
            assert_eq!(json!([ok, problems]), case["status"], "{case}");
            let miss: Value = c
                .uncovered(data, hands)
                .into_iter()
                .map(|u| (u.word, json!({"category": u.category, "scenes": u.scenes})))
                .collect::<serde_json::Map<_, _>>()
                .into();
            assert_eq!(miss, case["uncovered"], "{case}");
        }
    }

    #[test]
    fn what_a_prompt_keeps_out_of_the_picture_is_not_cast() {
        let c = casting();
        let words = |text: &str| -> Vec<String> {
            c.entities_in(text).into_iter().map(|(w, _)| w).collect()
        };
        assert!(words("A pump runs. No people.").is_empty());
        assert!(words("No people, no hands. No visible hands or pets.").is_empty());
        assert_eq!(
            words("No people, one hand holds a jar with no lid."),
            ["hand", "jar"]
        );
        assert!(words("No people, hands or pets. Without people or hands.").is_empty());
        assert!(words("No  man, woman, or child. No human hands.").is_empty());
        // What follows a list that has ended is really there.
        assert_eq!(words("No lid and hands hold the pot."), ["hand", "pot"]);
        assert_eq!(words("A person waves. No other people."), ["person"]);
        let data =
            json!({"scenes": [{"veo_prompt": "A pump runs. No hands."}], "visual_bible": {}});
        assert!(c.cast_list(&data, "gloved hands").is_empty());
    }

    #[test]
    fn a_person_or_animal_is_never_decided_silently() {
        let c = casting();
        for name in ["person", "hands", "animal"] {
            assert!(c.category(name).unwrap().ask_always, "{name}");
        }
        let data = json!({"scenes": [{"veo_prompt": "A woman walks a dog."}], "visual_bible": {}});
        let rows = c.cast_list(&data, "");
        assert!(rows.iter().all(|r| r.description.is_none() && r.ask_always));
        // Even with every look described, the gate stays shut until the user approves.
        let bible = json!({"scenes": data["scenes"], "visual_bible": {"woman": "a tall woman", "dog": "a black dog"}});
        let (ok, problems) = c.status(&bible, "");
        assert!(!ok);
        assert_eq!(problems.len(), 1);
        let mut approved = bible.clone();
        approved["casting_confirmed"] = json!(true);
        assert!(c.status(&approved, "").0);
    }
}
