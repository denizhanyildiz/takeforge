//! Loading a pack folder and building its prompts (TF-00060).
//!
//! **Owns:** reading `pack.toml` and the files it names, building the scenario and video-prompt
//! guides from the pack's rule files, checking a model's scenario against the pack's counts and
//! call-to-action rule, and the pack's cache version.
//! **Never:** contains a rule's wording (that is pack data), calls a model, or keeps files open.
//! **Invariant:** [`Pack::cache_version`] changes whenever any loaded file changes, so a cached
//! reply built from older rules is never reused, even when `version` was not bumped.
//! Loading is blocking file I/O on a few small files: call it at startup or in `spawn_blocking`.

use std::path::{Path, PathBuf};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::casting::{Casting, CastingError};
use crate::lint::{Lint, LintError};

/// Errors loading or using a pack.
#[derive(Debug, Error)]
pub enum PackError {
    /// A file the manifest names could not be read.
    #[error("pack file `{path}` could not be read: {source}")]
    Read {
        /// The file.
        path: PathBuf,
        /// Why.
        source: std::io::Error,
    },
    /// `pack.toml` is malformed.
    #[error("invalid pack.toml: {0}")]
    Manifest(#[from] toml::de::Error),
    /// A schema file is not JSON.
    #[error("schema `{path}` is not valid JSON: {source}")]
    Schema {
        /// The file.
        path: String,
        /// Why.
        source: serde_json::Error,
    },
    /// `slop.toml` or `veo_lint.toml` is invalid.
    #[error(transparent)]
    Lint(#[from] LintError),
    /// `casting.toml` is invalid.
    #[error(transparent)]
    Casting(#[from] CastingError),
    /// The call-to-action pattern is not a regex.
    #[error("invalid cta_pattern: {0}")]
    Pattern(#[from] regex::Error),
}

#[derive(Deserialize)]
struct Manifest {
    id: String,
    version: String,
    scenario_schema: String,
    review_schema: String,
    verify_schema: String,
    slop: String,
    veo_lint: String,
    casting: String,
    looks: String,
    languages: String,
    language_rules: String,
    channel_rules: String,
    prompts: Prompts,
    limits: Limits,
    scenario: ScenarioRules,
}

#[derive(Deserialize)]
struct Prompts {
    scenario: Vec<String>,
    review: Vec<String>,
    verify: Vec<String>,
    repair: Vec<String>,
    veo: Vec<String>,
}

/// Hard output caps per model step, in tokens.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Limits {
    /// Writing the scenario.
    pub draft: u32,
    /// Reviewer patches.
    pub review: u32,
    /// Accuracy verdict.
    pub verify: u32,
}

/// A visual style a video can have (`looks.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    /// Stable id, also the name of the app's example picture.
    pub id: String,
    /// Shown to the user.
    pub name: String,
    /// The sentence for every clip prompt; empty = the channel's own style.
    #[serde(default)]
    pub look: String,
}

#[derive(Deserialize)]
struct Looks {
    look: Vec<Look>,
}

/// A language a video can be made in (`languages.toml`). English has only `id` and `name`.
/// The app copies the whole record into the video's folder, where the worker reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Language {
    /// ISO 639-1 code; also what the voice is asked for.
    pub id: String,
    /// English name, shown to the user and to the writer.
    pub name: String,
    /// How many words of narration fit the usual length, e.g. `85-120`.
    pub words: String,
    /// Regex that finds a call to subscribe.
    pub subscribe: String,
    /// The outro line when the scenario has none.
    pub outro: String,
    /// The line drawn over the outro clip.
    pub banner: String,
    /// Font family when the usual one lacks the letters; empty = the usual one.
    pub font: String,
    /// The last line of the upload text: the voice is made by AI.
    pub ai_note: String,
    /// Carousel label of a step, with `{i}` and `{n}`.
    pub step: String,
    /// Carousel label of the tip.
    pub tip: String,
    /// Carousel cover line.
    pub swipe: String,
}

#[derive(Deserialize)]
struct Languages {
    language: Vec<Language>,
}

#[derive(Deserialize)]
struct ScenarioRules {
    pub(crate) min_scenes: usize,
    min_steps: usize,
    cta_pattern: String,
}

/// What a channel is for, in the words the text models read (English).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Channel {
    /// Its name.
    pub name: String,
    /// What it is for.
    pub purpose: String,
    /// Who watches; may be empty.
    pub audience: String,
    /// How its videos sound; may be empty.
    pub style: String,
}

/// A loaded pack.
pub struct Pack {
    /// Pack id, e.g. `youtube-short-howto`.
    pub id: String,
    /// Version from `pack.toml`.
    pub version: String,
    /// JSON Schema of the whole scenario.
    pub scenario_schema: Value,
    /// JSON Schema of the reviewer's patches.
    pub review_schema: Value,
    /// JSON Schema of the accuracy verdict.
    pub verify_schema: Value,
    /// Output caps per model step.
    pub limits: Limits,
    /// Anti-slop and video-prompt lint rules.
    pub lint: Lint,
    /// Casting rules: what must be decided about every visible thing.
    pub casting: Casting,
    /// Visual styles a video can have; the first is the usual one.
    pub looks: Vec<Look>,
    /// Languages a video can be made in; the first is the pack's own.
    pub languages: Vec<Language>,
    language_rules: String,
    channel_rules: String,
    scenario_prompt: String,
    review_prompt: String,
    verify_prompt: String,
    repair_prompt: String,
    veo_prompt: String,
    pub(crate) min_scenes: usize,
    min_steps: usize,
    pub(crate) cta: Regex,
    fingerprint: String,
}

impl Pack {
    /// Load the pack in `dir`.
    pub fn load(dir: &Path) -> Result<Self, PackError> {
        let mut hash = Sha256::new();
        let mut read = |rel: &str| -> Result<String, PackError> {
            let path = dir.join(rel);
            let text = std::fs::read_to_string(&path)
                .map_err(|source| PackError::Read { path, source })?;
            hash.update(rel.as_bytes());
            hash.update([0]);
            hash.update(text.as_bytes());
            hash.update([0]);
            Ok(text)
        };
        let manifest_text = read("pack.toml")?;
        let m: Manifest = toml::from_str(&manifest_text)?;
        let json = |rel: &str, text: String| {
            serde_json::from_str::<Value>(&text).map_err(|source| PackError::Schema {
                path: rel.to_owned(),
                source,
            })
        };
        let scenario_schema = json(&m.scenario_schema, read(&m.scenario_schema)?)?;
        let review_schema = json(&m.review_schema, read(&m.review_schema)?)?;
        let verify_schema = json(&m.verify_schema, read(&m.verify_schema)?)?;
        let lint = Lint::from_toml(&read(&m.slop)?, &read(&m.veo_lint)?)?;
        let casting = Casting::from_toml(&read(&m.casting)?)?;
        let looks = toml::from_str::<Looks>(&read(&m.looks)?)?.look;
        let languages = toml::from_str::<Languages>(&read(&m.languages)?)?.language;
        let language_rules = read(&m.language_rules)?;
        let channel_rules = read(&m.channel_rules)?;
        let mut join = |files: &[String]| -> Result<String, PackError> {
            let parts = files
                .iter()
                .map(|f| read(f).map(|t| t.trim_end_matches('\n').to_owned()))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(parts.join("\n\n"))
        };
        let scenario_prompt = join(&m.prompts.scenario)?;
        let veo_prompt = join(&m.prompts.veo)?;
        let review_prompt = join(&m.prompts.review)?;
        let verify_prompt = join(&m.prompts.verify)?;
        let repair_prompt = join(&m.prompts.repair)?;
        let cta = Regex::new(&format!("(?i){}", m.scenario.cta_pattern))?;
        Ok(Self {
            id: m.id,
            version: m.version,
            scenario_schema,
            review_schema,
            verify_schema,
            limits: m.limits,
            lint,
            casting,
            looks,
            languages,
            language_rules,
            channel_rules,
            scenario_prompt,
            review_prompt,
            verify_prompt,
            repair_prompt,
            veo_prompt,
            min_scenes: m.scenario.min_scenes,
            min_steps: m.scenario.min_steps,
            cta,
            fingerprint: hash.finalize().iter().map(|b| format!("{b:02x}")).collect(),
        })
    }

    /// Use the pack for a video in language `id`: the writer and the reviewer are told, a scene may
    /// not ask to subscribe in that language, and the lint leaves its English word lists out.
    /// The pack's own language and an unknown id change nothing.
    pub fn speak(&mut self, id: &str) -> Result<(), PackError> {
        let Some(l) = self.languages.iter().skip(1).find(|l| l.id == id) else {
            return Ok(());
        };
        let rules = self
            .language_rules
            .trim()
            .replace("{name}", &l.name)
            .replace("{words}", &l.words);
        self.cta = Regex::new(&format!("(?i){}", l.subscribe))?;
        for prompt in [&mut self.scenario_prompt, &mut self.review_prompt] {
            prompt.push_str("\n\n");
            prompt.push_str(&rules);
        }
        self.lint.foreign = true;
        // A cached answer in one language is never reused for another.
        self.fingerprint = format!("{id}-{}", self.fingerprint);
        Ok(())
    }

    /// Use the pack for a video of `channel`: the writer, the reviewer and the fact checker are told
    /// what it is for. After [`Pack::speak`], so the channel has the last word on the kind of video.
    pub fn for_channel(&mut self, channel: &Channel) {
        let or = |text: &str| if text.is_empty() { "(not given)" } else { text }.to_owned();
        let rules = self
            .channel_rules
            .trim()
            .replace("{name}", &channel.name)
            .replace("{purpose}", &channel.purpose)
            .replace("{audience}", &or(&channel.audience))
            .replace("{style}", &or(&channel.style));
        for prompt in [
            &mut self.scenario_prompt,
            &mut self.review_prompt,
            &mut self.verify_prompt,
        ] {
            prompt.push_str("\n\n");
            prompt.push_str(&rules);
        }
        // #howto is for the writer to decide: a channel need not teach.
        self.lint.require_hashtags(&["#shorts"]);
        // A cached answer for one channel is never reused for another.
        let mut hash = Sha256::new();
        hash.update(self.fingerprint.as_bytes());
        hash.update(rules.as_bytes());
        self.fingerprint = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    }

    /// The rules the writer follows for a scenario (the legacy `SCENARIO_GUIDE`).
    pub fn scenario_prompt(&self) -> &str {
        &self.scenario_prompt
    }

    /// The whole prompt a person pastes into their own chat app: the rules, the exact shape and
    /// "JSON only". Same wording as the legacy bridge's `scenario_prompt`, but built from the pack.
    pub fn handoff_prompt(&self, topic: &str) -> String {
        let shape = serde_json::json!({
            "topic": topic,
            "title": "How to ...",
            "title_hashtags": ["#shorts", "#..."],
            "description": "...",
            "hashtags": ["#shorts", "#howto", "#..."],
            "thumbnail_hook": ["WORD", "WORD", "WORD"],
            "verified_steps": {"method": "...", "steps": ["...", "..."], "tip": "..."},
            "review_changes": ["what you corrected while fact-checking, or nothing"],
            "visual_bible": {"setting": "...", "<object>": "one fixed description"},
            "scenes": [
                {"narration": "hook", "veo_prompt": "..."},
                {"narration": "one verified step", "veo_prompt": "..."},
                {"narration": "the useful tip", "veo_prompt": "..."},
            ],
            "outro": {"narration": "...", "veo_prompt": "..."},
        });
        let shape = serde_json::to_string_pretty(&shape).unwrap_or_default();
        [
            "You are writing the scenario for one vertical How-to YouTube Short.".to_owned(),
            format!("Topic: {topic}"),
            self.scenario_prompt.trim().to_owned(),
            self.veo_prompt_guide().trim().to_owned(),
            format!(
                "Exact JSON shape (keys and types; at least {} scenes and {} verified steps; every scene needs a non-empty narration; keep the topic exactly as given):",
                self.min_scenes, self.min_steps
            ),
            shape,
            "Reply with the JSON object only: no explanations, no markdown, no comments.".to_owned(),
        ]
        .join("\n\n")
    }

    /// The reviewer's instructions (head, accuracy and voice rules).
    pub fn review_prompt(&self) -> &str {
        &self.review_prompt
    }

    /// The accuracy checker's instructions.
    pub fn verify_prompt(&self) -> &str {
        &self.verify_prompt
    }

    /// What the writer is told, after its own prompt, when its scenario has factual problems.
    pub fn repair_prompt(&self) -> &str {
        &self.repair_prompt
    }

    /// The video-prompt guide (the legacy `VEO_PROMPT_GUIDE`).
    pub fn veo_prompt_guide(&self) -> &str {
        &self.veo_prompt
    }

    /// Goes into every response-cache key: the pack version plus a hash of all its files.
    pub fn cache_version(&self) -> String {
        format!("{}@{}:{}", self.id, self.version, &self.fingerprint[..16])
    }

    /// Check a scenario the way the legacy `models.py` did: at least `min_scenes` scenes with
    /// text, no call to action inside a scene, and at least `min_steps` real verified steps.
    /// Returns every problem found, in plain words.
    pub fn validate_scenario(&self, scenario: &Value) -> Result<(), Vec<String>> {
        let mut problems = Vec::new();
        let scenes = scenario.get("scenes").and_then(Value::as_array);
        match scenes {
            Some(scenes) if scenes.len() >= self.min_scenes => {
                for (i, scene) in scenes.iter().enumerate() {
                    let text = scene
                        .get("narration")
                        .and_then(Value::as_str)
                        .map(str::trim);
                    match text {
                        Some(t) if !t.is_empty() => {
                            if self.cta.is_match(t) {
                                problems.push(format!(
                                    "scene {} has a call to action (subscribe/follow); it belongs only in the outro",
                                    i + 1
                                ));
                            }
                        }
                        _ => problems.push(format!("scene {} has no narration", i + 1)),
                    }
                }
            }
            _ => problems.push(format!("not enough scenes (at least {})", self.min_scenes)),
        }
        if let Some(steps) = scenario
            .pointer("/verified_steps/steps")
            .and_then(Value::as_array)
        {
            let real = steps
                .iter()
                .filter(|s| s.as_str().is_some_and(|t| !t.trim().is_empty()))
                .count();
            if real < self.min_steps {
                problems.push(format!("not enough steps (at least {})", self.min_steps));
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use serde_json::json;

    use super::*;

    fn real_pack() -> Pack {
        Pack::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/youtube-short-howto"))
            .unwrap()
    }

    #[test]
    fn a_language_tells_the_writer_and_moves_the_checks_to_that_language() {
        let ids: Vec<_> = real_pack().languages.into_iter().map(|l| l.id).collect();
        assert_eq!(ids, ["en", "tr", "es", "fr", "ru"]);
        let english = real_pack().cache_version();
        for id in &ids[1..] {
            let mut p = real_pack();
            p.speak(id).unwrap();
            let l = p.languages.iter().find(|l| &l.id == id).unwrap().clone();
            assert!(p.scenario_prompt().contains(&format!("video: {}.", l.name)));
            assert!(p.scenario_prompt().contains(&l.words) && !l.words.is_empty());
            assert!(!p.scenario_prompt().contains("{name}"));
            assert!(p.review_prompt().contains(&l.name));
            assert_ne!(p.cache_version(), english);
            // The outro asks to subscribe, so the same words are refused in a scene.
            assert!(p.cta.is_match(&l.outro) && !l.ai_note.is_empty());
            assert!(!l.banner.contains(['\'', ':', '%']));
        }
        let mut p = real_pack();
        p.speak("en").unwrap();
        p.speak("../x").unwrap();
        assert_eq!(p.cache_version(), english);
    }

    #[test]
    fn a_channel_tells_every_text_model_what_it_is_for() {
        let science = Channel {
            name: "Why".into(),
            purpose: "explains everyday physics".into(),
            audience: String::new(),
            style: "calm and curious".into(),
        };
        let mut p = real_pack();
        p.speak("tr").unwrap();
        let before = p.cache_version();
        p.for_channel(&science);
        for prompt in [p.scenario_prompt(), p.review_prompt(), p.verify_prompt()] {
            assert!(prompt.contains("- Purpose: explains everyday physics\n"));
            assert!(prompt.contains("- Audience: (not given)\n"));
            assert!(!prompt.contains("{style}"));
        }
        assert!(p.handoff_prompt("x").contains("calm and curious"));
        assert_ne!(p.cache_version(), before);
        let mut data =
            json!({"title": "t", "hashtags": ["#physics"], "title_hashtags": [], "scenes": []});
        p.lint.sanitize_hype(&mut data);
        assert_eq!(data["hashtags"], json!(["#shorts", "#physics"]));
    }

    #[test]
    fn the_english_word_lists_leave_other_languages_alone() {
        let mut p = real_pack();
        p.speak("fr").unwrap();
        let line = "Le secret : une pâte froide, voilà !";
        let mut data = json!({"title": line, "description": "", "hashtags": [], "title_hashtags": [],
            "scenes": [{"narration": line}], "outro": {"narration": line}});
        p.lint.sanitize_hype(&mut data);
        assert_eq!(data["scenes"][0]["narration"], line);
        assert_eq!(data["hashtags"], json!(["#shorts", "#howto"]));
        assert!(
            p.lint
                .slop_findings(&data)
                .iter()
                .all(|f| f.place == "text"),
            "only the !!!"
        );
    }

    #[test]
    fn only_the_first_look_is_the_channels_own_and_ids_are_unique() {
        let looks = real_pack().looks;
        assert!(looks[0].look.is_empty());
        assert!(looks[1..].iter().all(|l| !l.look.is_empty()));
        let ids: std::collections::HashSet<_> = looks.iter().map(|l| &l.id).collect();
        assert_eq!(ids.len(), looks.len());
    }

    /// Texts produced by running the legacy `shorts.prompts` (tests/golden/*).
    #[test]
    fn the_handoff_prompt_has_the_rules_topic_shape_and_json_only() {
        let p = real_pack().handoff_prompt("How to descale a kettle");
        assert!(p.contains("Topic: How to descale a kettle"));
        assert!(p.contains("\"topic\": \"How to descale a kettle\""));
        assert!(p.contains(real_pack().scenario_prompt().trim()));
        assert!(p.contains("at least 3 scenes and 2 verified steps"));
        assert!(p.ends_with("no markdown, no comments."));
    }

    #[test]
    fn prompts_equal_the_legacy_text_byte_for_byte() {
        let p = real_pack();
        assert_eq!(
            p.scenario_prompt(),
            include_str!("../tests/golden/scenario_guide.txt")
        );
        assert_eq!(
            p.veo_prompt_guide(),
            include_str!("../tests/golden/veo_prompt_guide.txt")
        );
    }

    #[test]
    fn a_changed_rule_changes_the_cache_version_even_without_a_version_bump() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/youtube-short-howto");
        let tmp = std::env::temp_dir().join(format!("tf-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("rules")).unwrap();
        for e in walk(&src) {
            let to = tmp.join(e.strip_prefix(&src).unwrap());
            std::fs::copy(&e, to).unwrap();
        }
        let before = Pack::load(&tmp).unwrap().cache_version();
        let acc = tmp.join("rules/accuracy.md");
        let mut text = std::fs::read_to_string(&acc).unwrap();
        text.push_str("- One more rule.\n");
        std::fs::write(&acc, text).unwrap();
        let after = Pack::load(&tmp).unwrap().cache_version();
        std::fs::remove_dir_all(&tmp).unwrap();
        assert_ne!(before, after);
        assert!(before.starts_with("youtube-short-howto@0.6.9:"));
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
        out
    }

    fn scenario(narrations: &[&str]) -> Value {
        json!({"scenes": narrations.iter().map(|n| json!({"narration": n})).collect::<Vec<_>>()})
    }

    #[test]
    fn scenario_needs_three_scenes_with_text() {
        let p = real_pack();
        assert!(p.validate_scenario(&scenario(&["a", "b", "c"])).is_ok());
        assert!(p.validate_scenario(&scenario(&["a", "b"])).is_err());
        assert_eq!(
            p.validate_scenario(&scenario(&["a", "  ", "c"]))
                .unwrap_err(),
            vec!["scene 2 has no narration"]
        );
    }

    #[test]
    fn a_call_to_action_in_a_scene_is_rejected_but_not_in_the_outro() {
        let p = real_pack();
        let mut s = scenario(&["a", "Please Subscribe now", "c"]);
        assert!(p.validate_scenario(&s).unwrap_err()[0].contains("scene 2"));
        s = scenario(&["a", "b", "c"]);
        s["outro"] = json!({"narration": "Like and subscribe!"});
        assert!(p.validate_scenario(&s).is_ok());
    }

    #[test]
    fn verified_steps_need_two_real_steps() {
        let p = real_pack();
        let mut s = scenario(&["a", "b", "c"]);
        s["verified_steps"] = json!({"steps": ["one", "  "]});
        assert!(p.validate_scenario(&s).unwrap_err()[0].contains("steps"));
        s["verified_steps"] = json!({"steps": ["one", "two"]});
        assert!(p.validate_scenario(&s).is_ok());
    }
}
