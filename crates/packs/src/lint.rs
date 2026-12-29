//! Deterministic anti-slop and video-prompt lint (TF-00061), ported from the shorts pipeline
//! (`slop.py`, `realism.py`, `script.lint_veo_prompt`).
//!
//! **Owns:** the engine that strips banned hype, finds AI-tell phrases and structural tells in a
//! scenario, and warns about video prompts that break physics. All wording, regexes and
//! thresholds come from the pack's `slop.toml` and `veo_lint.toml`.
//! **Never:** calls a model, prints, or panics on odd text (a regex that fails at run time, e.g.
//! by hitting the backtrack limit, counts as "no match" / "no change").
//! **Invariant:** results equal the legacy Python on the golden fixtures (`tests/golden/lint.json`).
//! A scenario is a `serde_json::Value`; a missing or non-string field is left as it is.

use std::collections::HashMap;

use fancy_regex::{Captures, Regex};
use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

/// Errors loading the lint files.
#[derive(Debug, Error)]
pub enum LintError {
    /// A TOML file is malformed.
    #[error("invalid lint file: {0}")]
    Toml(#[from] toml::de::Error),
    /// A pattern is not a valid regex.
    #[error("invalid lint pattern `{pattern}`: {source}")]
    Pattern {
        /// The pattern.
        pattern: String,
        /// Why.
        source: Box<fancy_regex::Error>,
    },
}

/// How serious a finding is: `Block` stops the run until the scenario is rewritten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Must be fixed before narration is recorded.
    Block,
    /// Shown to the writer to judge.
    Warn,
}

/// One AI-slop finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// Block or warn.
    pub severity: Severity,
    /// Where: `title`, `scene 3`, `narration`, ...
    pub place: String,
    /// What is wrong, in plain words.
    pub message: String,
}

#[derive(Deserialize)]
struct SlopFile {
    hype_silence: String,
    hype_tag: String,
    cliche_opener: String,
    emoji: String,
    contraction: String,
    required_hashtags: Vec<String>,
    hype_map: Vec<HypeMapRaw>,
    case_sensitive: CaseSensitive,
    thresholds: Thresholds,
    messages: SlopMessages,
    phrase: Vec<PhraseRaw>,
}

#[derive(Deserialize)]
struct HypeMapRaw {
    pattern: String,
    replace: String,
}

#[derive(Deserialize)]
struct CaseSensitive {
    all_caps_title: String,
}

#[derive(Deserialize)]
struct Thresholds {
    staccato_max_words: usize,
    staccato_run: usize,
    contractions_min_words: usize,
    rhythm_min_sentences: usize,
    rhythm_max_stdev: f64,
    opener_repeat: usize,
    max_exclamations: usize,
    max_dashes: usize,
    max_hashtags: usize,
    max_title_hashtags: usize,
}

#[derive(Deserialize)]
struct SlopMessages {
    emoji: String,
    cliche_opener: String,
    question_hook: String,
    staccato: String,
    no_contractions: String,
    monotone: String,
    repeated_opener: String,
    exclamations: String,
    dashes: String,
    hashtag_spam: String,
    caps_title: String,
}

#[derive(Deserialize)]
struct PhraseRaw {
    examples: String,
    #[serde(rename = "where")]
    place: String,
    severity: String,
    pattern: String,
    why: String,
}

#[derive(Deserialize)]
struct VeoFile {
    max_words: usize,
    patterns: HashMap<String, String>,
    messages: HashMap<String, String>,
}

struct Phrase {
    raw: PhraseRaw,
    re: Regex,
}

/// The compiled lint rules of one pack.
pub struct Lint {
    /// The texts are not English (`Pack::speak`): the English word lists do not apply.
    pub(crate) foreign: bool,
    slop: SlopFile,
    phrases: Vec<Phrase>,
    hype_silence: Regex,
    hype_tag: Regex,
    cliche: Regex,
    emoji: Regex,
    contraction: Regex,
    caps_title: Regex,
    hype_map: Vec<(Regex, String)>,
    tidy: Tidy,
    veo: VeoFile,
    veo_re: HashMap<String, Regex>,
}

/// Punctuation tidy-up after hype is cut out. Code, not pack data: it is about where commas and
/// full stops may stand, not about the channel's voice.
struct Tidy {
    spaces: Regex,
    before_punct: Regex,
    comma_run: Regex,
    dash_punct: Regex,
    dots: Regex,
    stop_comma: Regex,
    doubled: Regex,
    edges: Regex,
    sentence_start: Regex,
    sentence_split: Regex,
}

fn rx(pattern: &str) -> Result<Regex, LintError> {
    Regex::new(&format!("(?i){pattern}")).map_err(|e| LintError::Pattern {
        pattern: pattern.to_owned(),
        source: Box::new(e),
    })
}

fn rx_case(pattern: &str) -> Result<Regex, LintError> {
    Regex::new(pattern).map_err(|e| LintError::Pattern {
        pattern: pattern.to_owned(),
        source: Box::new(e),
    })
}

fn found(re: &Regex, text: &str) -> Option<String> {
    re.find(text).ok().flatten().map(|m| m.as_str().to_owned())
}

fn has(re: &Regex, text: &str) -> bool {
    re.is_match(text).unwrap_or(false)
}

fn sub(re: &Regex, text: &str, rep: &str) -> String {
    re.try_replacen(text, 0, rep)
        .map_or_else(|_| text.to_owned(), |c| c.into_owned())
}

fn text_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

impl Lint {
    /// Compile the rules from the pack's `slop.toml` and `veo_lint.toml` texts.
    pub fn from_toml(slop: &str, veo: &str) -> Result<Self, LintError> {
        let slop: SlopFile = toml::from_str(slop)?;
        let veo: VeoFile = toml::from_str(veo)?;
        let phrases = slop
            .phrase
            .iter()
            .map(|p| {
                Ok(Phrase {
                    raw: PhraseRaw {
                        examples: p.examples.clone(),
                        place: p.place.clone(),
                        severity: p.severity.clone(),
                        pattern: p.pattern.clone(),
                        why: p.why.clone(),
                    },
                    re: rx(&p.pattern)?,
                })
            })
            .collect::<Result<Vec<_>, LintError>>()?;
        let hype_map = slop
            .hype_map
            .iter()
            .map(|h| Ok((rx(&h.pattern)?, h.replace.clone())))
            .collect::<Result<Vec<_>, LintError>>()?;
        let veo_re = veo
            .patterns
            .iter()
            .map(|(k, p)| Ok((k.clone(), rx(p)?)))
            .collect::<Result<HashMap<_, _>, LintError>>()?;
        Ok(Self {
            foreign: false,
            hype_silence: rx(&slop.hype_silence)?,
            hype_tag: rx(&slop.hype_tag)?,
            cliche: rx(&slop.cliche_opener)?,
            emoji: rx(&slop.emoji)?,
            contraction: rx(&slop.contraction)?,
            caps_title: rx_case(&slop.case_sensitive.all_caps_title)?,
            tidy: Tidy {
                spaces: rx(r"\s{2,}")?,
                before_punct: rx(r"\s+([,.;!?])")?,
                comma_run: rx(r"([,;])\s*([,;.])")?,
                dash_punct: rx(r"[—–-]\s*([.,;!?])")?,
                dots: rx(r"\.{2,}")?,
                stop_comma: rx(r"([.!?])\s*([,;])")?,
                doubled: rx(r"([.!?;,])\s*\1")?,
                edges: rx(r"(^[\s,;:—–-]+)|([\s,;:—–-]+$)")?,
                sentence_start: rx_case(r"([.!?]\s+)([a-z])")?,
                sentence_split: rx(r"(?<=[.!?])\s+")?,
            },
            phrases,
            hype_map,
            veo_re,
            veo,
            slop,
        })
    }

    /// The catalog as a list for the writing rules (`rules/voice.md` ends with this text).
    pub fn banned_phrases_text(&self) -> String {
        self.phrases
            .iter()
            .map(|p| format!("  - {} ({})", p.raw.examples, p.raw.why))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Does the hook start with a cliché opener ("Most people...", "Did you know...")?
    pub fn cliche_opener(&self, text: &str) -> bool {
        has(&self.cliche, text)
    }

    /// Remove or soften banned hype in one text.
    pub fn clean(&self, text: &str) -> String {
        if text.is_empty() || self.foreign {
            return text.to_owned();
        }
        let t = &self.tidy;
        let mut s = sub(&self.hype_silence, text, "");
        for (re, rep) in &self.hype_map {
            s = sub(re, &s, rep);
        }
        s = sub(&t.spaces, &s, " ");
        s = sub(&t.before_punct, &s, "${1}");
        s = sub(&t.comma_run, &s, "${2}");
        s = sub(&t.dash_punct, &s, "${1}");
        s = sub(&t.dots, &s, ".");
        s = sub(&t.stop_comma, &s, "${2}");
        s = sub(&t.doubled, &s, "${1}");
        s = sub(&t.edges, &s, "");
        let s = s.trim();
        let mut chars = s.chars();
        let Some(first) = chars.next() else {
            return String::new();
        };
        let s: String = first.to_uppercase().chain(chars).collect();
        t.sentence_start
            .try_replacen(&s, 0, |c: &Captures| {
                format!("{}{}", &c[1], c[2].to_uppercase())
            })
            .map_or(s.clone(), |c| c.into_owned())
    }

    /// Put these hashtags into every video instead of the pack's.
    pub(crate) fn require_hashtags(&mut self, tags: &[&str]) {
        self.slop.required_hashtags = tags.iter().map(|t| (*t).to_owned()).collect();
    }

    /// Drop hype hashtags, remove duplicates (keeping the first), and put the required ones in.
    fn clean_hashtags(&self, tags: &[Value], required: &[String]) -> Vec<Value> {
        let mut out: Vec<String> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for tag in tags {
            let t = tag.as_str().map_or_else(|| tag.to_string(), str::to_owned);
            let t = t.trim();
            if t.is_empty() {
                continue;
            }
            let t = if t.starts_with('#') {
                t.to_owned()
            } else {
                format!("#{}", t.trim_start_matches('#'))
            };
            if has(&self.hype_tag, &t[1..]) {
                continue;
            }
            let low = t.to_lowercase();
            if seen.contains(&low) {
                continue;
            }
            seen.push(low);
            out.push(t);
        }
        for z in required.iter().rev() {
            if !seen.contains(&z.to_lowercase()) {
                out.insert(0, z.clone());
                seen.push(z.to_lowercase());
            }
        }
        out.into_iter().map(Value::String).collect()
    }

    /// Strip banned hype from title, description, hashtags, scenes and outro, in place.
    pub fn sanitize_hype(&self, data: &mut Value) {
        for key in ["title", "description"] {
            if let Some(Value::String(s)) = data.get_mut(key) {
                *s = self.clean(s);
            }
        }
        for (key, required) in [
            ("title_hashtags", &[][..]),
            ("hashtags", &self.slop.required_hashtags[..]),
        ] {
            let tags = data.get(key).and_then(Value::as_array).cloned();
            data[key] = Value::Array(self.clean_hashtags(&tags.unwrap_or_default(), required));
        }
        if let Some(scenes) = data.get_mut("scenes").and_then(Value::as_array_mut) {
            for scene in scenes {
                if let Some(Value::String(s)) = scene.get_mut("narration") {
                    *s = self.clean(s);
                }
            }
        }
        if let Some(Value::String(s)) = data.pointer_mut("/outro/narration") {
            *s = self.clean(s);
        }
    }

    fn sentences(&self, text: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut last = 0;
        for m in self.tidy.sentence_split.find_iter(text).flatten() {
            out.push(text[last..m.start()].trim().to_owned());
            last = m.end();
        }
        out.push(text[last..].trim().to_owned());
        out.retain(|s| !s.is_empty());
        out
    }

    /// All AI-slop findings for a scenario.
    pub fn slop_findings(&self, data: &Value) -> Vec<Finding> {
        let m = &self.slop.messages;
        let th = &self.slop.thresholds;
        let mut found_all = Vec::new();
        let mut add = |severity, place: &str, message: String| {
            found_all.push(Finding {
                severity,
                place: place.to_owned(),
                message,
            });
        };
        let scenes: &[Value] = data
            .get("scenes")
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice);
        let hook_words: Vec<&str> = data
            .get("thumbnail_hook")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        // (label, kind, text) for every viewer-facing text.
        let mut texts: Vec<(String, &str, String)> = vec![
            ("title".into(), "text", text_of(data, "title").to_owned()),
            (
                "description".into(),
                "text",
                text_of(data, "description").to_owned(),
            ),
            ("thumbnail".into(), "text", hook_words.join(" ")),
        ];
        for (i, s) in scenes.iter().enumerate() {
            let kind = if i == 0 { "hook" } else { "text" };
            texts.push((
                format!("scene {}", i + 1),
                kind,
                text_of(s, "narration").to_owned(),
            ));
        }
        if let Some(outro) = data
            .get("outro")
            .filter(|o| o.as_object().is_some_and(|m| !m.is_empty()))
        {
            texts.push((
                "outro".into(),
                "outro",
                text_of(outro, "narration").to_owned(),
            ));
        }

        for (label, kind, text) in &texts {
            for p in &self.phrases {
                if self.foreign
                    || (p.raw.place == "outro" && *kind != "outro")
                    || (p.raw.place == "hook" && *kind != "hook")
                {
                    continue;
                }
                if let Some(hit) = found(&p.re, text) {
                    let severity = if p.raw.severity == "block" {
                        Severity::Block
                    } else {
                        Severity::Warn
                    };
                    add(
                        severity,
                        label,
                        format!("\"{}\" - {}", hit.trim(), p.raw.why),
                    );
                }
            }
            if has(&self.emoji, text) {
                add(Severity::Block, label, m.emoji.clone());
            }
            if *kind == "hook" && !self.foreign && self.cliche_opener(text) {
                add(Severity::Block, label, m.cliche_opener.clone());
            }
            if *kind == "hook" && text.contains('?') {
                add(Severity::Warn, label, m.question_hook.clone());
            }
        }

        let narration = scenes
            .iter()
            .map(|s| text_of(s, "narration"))
            .collect::<Vec<_>>()
            .join(" ");
        let lengths: Vec<usize> = self
            .sentences(&narration)
            .iter()
            .map(|s| s.split_whitespace().count())
            .collect();
        // Turkish and Russian say in two words what takes four in English.
        let short = if self.foreign {
            2
        } else {
            th.staccato_max_words
        };
        let (mut run, mut best) = (0, 0);
        for n in &lengths {
            run = if *n <= short { run + 1 } else { 0 };
            best = best.max(run);
        }
        if best >= th.staccato_run {
            add(
                Severity::Block,
                "narration",
                m.staccato.replace("{n}", &best.to_string()),
            );
        }
        let words = narration.split_whitespace().count();
        if !self.foreign
            && words >= th.contractions_min_words
            && !has(&self.contraction, &narration)
        {
            add(Severity::Warn, "narration", m.no_contractions.clone());
        }
        if lengths.len() >= th.rhythm_min_sentences {
            let n = lengths.len() as f64;
            let mean = lengths.iter().sum::<usize>() as f64 / n;
            let var = lengths
                .iter()
                .map(|l| (*l as f64 - mean).powi(2))
                .sum::<f64>()
                / n;
            if var.sqrt() < th.rhythm_max_stdev {
                // Round half to even, like Python's round().
                let about = mean.round_ties_even();
                add(
                    Severity::Warn,
                    "narration",
                    m.monotone.replace("{n}", &format!("{about}")),
                );
            }
        }
        let firsts: Vec<String> = scenes
            .iter()
            .filter_map(|s| text_of(s, "narration").split_whitespace().next())
            .map(|w| {
                w.to_lowercase()
                    .trim_matches(|c| c == ',' || c == '.')
                    .to_owned()
            })
            .collect();
        let mut done: Vec<&String> = Vec::new();
        for w in &firsts {
            if done.contains(&w) {
                continue;
            }
            done.push(w);
            let count = firsts.iter().filter(|f| *f == w).count();
            if count >= th.opener_repeat {
                add(
                    Severity::Warn,
                    "narration",
                    m.repeated_opener
                        .replace("{n}", &count.to_string())
                        .replace("{word}", w),
                );
            }
        }
        let all_text = texts
            .iter()
            .map(|t| t.2.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let bangs = all_text.matches('!').count();
        if bangs > th.max_exclamations {
            add(
                Severity::Block,
                "text",
                m.exclamations.replace("{n}", &bangs.to_string()),
            );
        }
        if narration.matches('—').count() + narration.matches(" - ").count() > th.max_dashes {
            add(Severity::Warn, "narration", m.dashes.clone());
        }
        let count_of = |key: &str| data.get(key).and_then(Value::as_array).map_or(0, Vec::len);
        if count_of("hashtags") > th.max_hashtags
            || count_of("title_hashtags") > th.max_title_hashtags
        {
            add(Severity::Warn, "hashtags", m.hashtag_spam.clone());
        }
        if has(&self.caps_title, text_of(data, "title")) {
            add(Severity::Warn, "title", m.caps_title.clone());
        }
        found_all
    }

    fn veo(&self, key: &str) -> Option<&Regex> {
        self.veo_re.get(key)
    }

    fn veo_has(&self, key: &str, text: &str) -> bool {
        self.veo(key).is_some_and(|re| has(re, text))
    }

    fn veo_msg(&self, key: &str, hit: &str) -> String {
        self.veo
            .messages
            .get(key)
            .map_or_else(String::new, |m| m.replace("{match}", hit))
    }

    /// Realism warnings for one video prompt (empty = clean).
    pub fn lint_veo_prompt(&self, prompt: &str) -> Vec<String> {
        let p = prompt.trim();
        if p.is_empty() {
            return vec![self.veo_msg("empty", "")];
        }
        let mut w = Vec::new();
        if p.split_whitespace().count() > self.veo.max_words {
            w.push(self.veo_msg("too_long", ""));
        }
        if self.veo_has("simultaneous", p) {
            w.push(self.veo_msg("simultaneous", ""));
        }
        let thens = self
            .veo("then")
            .map_or(0, |re| re.find_iter(p).flatten().count());
        if thens > 1 {
            w.push(self.veo_msg("many_then", ""));
        }
        if let Some(hit) = self.veo("abstract_verb").and_then(|re| found(re, p)) {
            w.push(self.veo_msg("abstract_verb", &hit));
        }
        if self.veo_has("uncounted_hands", p) {
            w.push(self.veo_msg("uncounted_hands", ""));
        }
        if self.veo_has("utensil", p) && self.veo_has("pour", p) {
            w.push(self.veo_msg("utensil_pour", ""));
        }
        if let Some(hit) = self.veo("print_prop").and_then(|re| found(re, p)) {
            if !self.veo_has("plain", p) {
                w.push(self.veo_msg("print_prop", &hit));
            }
        }
        if self.veo_has("pronoun_start", p) {
            w.push(self.veo_msg("pronoun_start", ""));
        }
        w.extend(self.lint_risks(p));
        w
    }

    /// Warnings that need the writer's judgement (guards cannot fix them alone).
    pub fn lint_risks(&self, prompt: &str) -> Vec<String> {
        let p = prompt;
        let mut w = Vec::new();
        if self.veo_has("one_hand", p)
            && self.veo_has("food_task", p)
            && !self.veo_has("other_hand", p)
        {
            w.push(self.veo_msg("free_hand", ""));
        }
        if !self.veo_has("no_hands", p)
            && self.veo_has("static_subject", p)
            && !self.veo_has("any_hands", p)
        {
            w.push(self.veo_msg("static_no_hands", ""));
        }
        if !self.veo_has("end_state", p) {
            w.push(self.veo_msg("no_end_state", ""));
        }
        w
    }

    /// Realism warnings for every video prompt of a scenario: `(place, message)`.
    pub fn lint_scenario_prompts(&self, data: &Value) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let has_setting = data
            .pointer("/visual_bible/setting")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty());
        if !has_setting {
            out.push(("scenario".to_owned(), self.veo_msg("no_setting", "")));
        }
        let mut items: Vec<(String, &str)> = data
            .get("scenes")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .enumerate()
            .map(|(i, s)| (format!("scene {}", i + 1), text_of(s, "veo_prompt")))
            .collect();
        if let Some(outro) = data.get("outro").filter(|o| o.is_object()) {
            items.push(("outro".into(), text_of(outro, "veo_prompt")));
        }
        for (label, prompt) in items {
            for msg in self.lint_veo_prompt(prompt) {
                out.push((label.clone(), msg));
            }
        }
        out
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use std::path::Path;

    use serde_json::json;

    use super::*;

    const GOLDEN: &str = include_str!("../tests/golden/lint.json");

    fn pack_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/youtube-short-howto")
    }

    fn lint() -> Lint {
        let dir = pack_dir();
        Lint::from_toml(
            &std::fs::read_to_string(dir.join("slop.toml")).unwrap(),
            &std::fs::read_to_string(dir.join("veo_lint.toml")).unwrap(),
        )
        .unwrap()
    }

    fn golden() -> Value {
        serde_json::from_str(GOLDEN).unwrap()
    }

    fn pairs(g: &Value, key: &str) -> Vec<(Value, Value)> {
        g[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p[0].clone(), p[1].clone()))
            .collect()
    }

    #[test]
    fn clean_equals_the_legacy_output() {
        let l = lint();
        for (input, want) in pairs(&golden(), "clean") {
            assert_eq!(
                l.clean(input.as_str().unwrap()),
                want.as_str().unwrap(),
                "{input}"
            );
        }
    }

    #[test]
    fn sanitize_hype_equals_the_legacy_output() {
        let l = lint();
        for (mut input, want) in pairs(&golden(), "sanitize") {
            l.sanitize_hype(&mut input);
            assert_eq!(input, want);
        }
    }

    #[test]
    fn slop_findings_equal_the_legacy_findings() {
        let l = lint();
        for (input, want) in pairs(&golden(), "slop") {
            let got: Vec<Value> = l
                .slop_findings(&input)
                .into_iter()
                .map(|f| {
                    let sev = if f.severity == Severity::Block {
                        "block"
                    } else {
                        "warn"
                    };
                    json!([sev, f.place, f.message])
                })
                .collect();
            assert_eq!(Value::Array(got), want, "{input}");
        }
    }

    #[test]
    fn veo_lint_equals_the_legacy_warnings() {
        let l = lint();
        for (prompt, want) in pairs(&golden(), "veo") {
            let got = l.lint_veo_prompt(prompt.as_str().unwrap());
            assert_eq!(json!(got), want, "{prompt}");
        }
    }

    #[test]
    fn voice_rules_list_the_same_banned_phrases_as_the_catalog() {
        let voice = std::fs::read_to_string(pack_dir().join("rules/voice.md")).unwrap();
        let text = lint().banned_phrases_text();
        assert_eq!(text, golden()["banned_phrases_text"].as_str().unwrap());
        assert!(
            voice.trim_end().ends_with(&text),
            "regenerate rules/voice.md from slop.toml"
        );
    }

    #[test]
    fn scenario_prompt_lint_reports_a_missing_setting_and_each_bad_prompt() {
        let l = lint();
        let data =
            json!({"scenes": [{"veo_prompt": "It pours."}], "outro": {"veo_prompt": "Wave."}});
        let got = l.lint_scenario_prompts(&data);
        assert_eq!(got[0].0, "scenario");
        assert!(got
            .iter()
            .any(|(p, m)| p == "scene 1" && m.contains("pronoun")));
        assert!(got.iter().any(|(p, _)| p == "outro"));
    }
}
