//! Risk guards: predicted video-model failure modes → mitigation sentence.
//!
//! Ported from the shorts pipeline (`realism.py`). Each guard has a trigger regex that is run on
//! a scene's prompt; when it matches, the guard sentence is appended to that scene. A `{match}`
//! placeholder in the guard is replaced with the matched word (e.g. the tool name).
//! Teaching the product a new failure = adding one entry to the pack's `risk_guards.toml`.

use regex::Regex;
use serde::Deserialize;
use thiserror::Error;

/// One guard as written in `risk_guards.toml`.
#[derive(Debug, Clone, Deserialize)]
pub struct RiskGuard {
    /// Stable id, e.g. `single_operator`.
    pub id: String,
    /// Case-insensitive regex run on the scene prompt.
    pub trigger: String,
    /// Sentence appended when the trigger matches; may contain `{match}`.
    pub guard: String,
    /// Only applies when the scene shows hands.
    #[serde(default)]
    pub hands_only: bool,
    /// The real failure that taught this guard (documentation, never sent to the model).
    #[serde(default)]
    pub seen: String,
}

/// Errors loading a guard catalog.
#[derive(Debug, Error)]
pub enum GuardError {
    /// The TOML file is malformed.
    #[error("invalid risk_guards.toml: {0}")]
    Parse(#[from] toml::de::Error),
    /// A trigger is not a valid regex.
    #[error("guard `{id}` has an invalid trigger: {source}")]
    BadTrigger {
        /// Guard id.
        id: String,
        /// Regex error.
        source: regex::Error,
    },
}

#[derive(Deserialize)]
struct File {
    guard: Vec<RiskGuard>,
}

/// A compiled catalog. Regexes are compiled once at load time, never per scene.
#[derive(Debug)]
pub struct GuardCatalog {
    entries: Vec<(RiskGuard, Regex)>,
}

impl GuardCatalog {
    /// Parse and compile a `risk_guards.toml` document.
    pub fn from_toml(text: &str) -> Result<Self, GuardError> {
        let file: File = toml::from_str(text)?;
        let entries = file
            .guard
            .into_iter()
            .map(|g| {
                let re = Regex::new(&format!("(?i){}", g.trigger)).map_err(|source| {
                    GuardError::BadTrigger {
                        id: g.id.clone(),
                        source,
                    }
                })?;
                Ok((g, re))
            })
            .collect::<Result<Vec<_>, GuardError>>()?;
        Ok(Self { entries })
    }

    /// Number of guards.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the catalog is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Guard sentences that apply to `prompt`, in catalog order.
    pub fn sentences_for(&self, prompt: &str, shows_hands: bool) -> Vec<String> {
        self.entries
            .iter()
            .filter(|(g, _)| shows_hands || !g.hands_only)
            .filter_map(|(g, re)| {
                re.find(prompt)
                    .map(|m| g.guard.replace("{match}", &m.as_str().to_lowercase()))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
[[guard]]
id = "single_tool_copy"
trigger = '\b(knife|spoon)\b'
guard = "There is exactly one {match} in the scene"

[[guard]]
id = "single_operator"
trigger = '\bhands?\b'
guard = "All hands belong to one person"
hands_only = true
"#;

    #[test]
    fn matches_and_fills_placeholder() {
        let cat = GuardCatalog::from_toml(SAMPLE).expect("valid");
        let out = cat.sentences_for("A hand slices bread with a Knife", true);
        assert_eq!(
            out,
            vec![
                "There is exactly one knife in the scene",
                "All hands belong to one person"
            ]
        );
    }

    #[test]
    fn hands_only_guards_skip_scenes_without_hands() {
        let cat = GuardCatalog::from_toml(SAMPLE).expect("valid");
        assert!(cat
            .sentences_for("a hand-free shot of bread", false)
            .is_empty());
    }

    #[test]
    fn shipped_pack_catalog_compiles() {
        let text = include_str!("../../../packs/youtube-short-howto/risk_guards.toml");
        let cat = GuardCatalog::from_toml(text).expect("shipped guards must compile");
        assert!(!cat.is_empty());
    }
}
