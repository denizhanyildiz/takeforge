//! Expanders (TF-00063, ported from the shorts pipeline `brief.py`): the deterministic text code
//! adds around the model's compact scene, and the production brief that lists every clip.
//!
//! **Owns:** the clip header, presenter-hands line, cast line, setting line, camera line, the
//! full video prompt, the clip length to request, and `BRIEF.md` as text. This is how the model
//! never spends tokens on what code can add (ARCHITECTURE §6, rule 1).
//! **Never:** writes files (the caller saves the brief), calls a model, or owns wording: every
//! sentence comes from the pack's `expand.toml`, the channel defaults from its `[channel]` table.
//! **Invariant:** output equals the legacy Python byte for byte on the golden fixtures
//! (`tests/golden/expand.json`).

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

use crate::guards::GuardCatalog;

/// Errors loading `expand.toml`.
#[derive(Debug, Error)]
pub enum ExpandError {
    /// The file is malformed.
    #[error("invalid expand.toml: {0}")]
    Toml(#[from] toml::de::Error),
    /// A pattern is not a valid regex.
    #[error("invalid expand pattern: {0}")]
    Pattern(#[from] regex::Error),
}

/// The channel's look and defaults, used when a video does not set its own.
#[derive(Debug, Clone, Deserialize)]
pub struct Channel {
    /// Visual style appended to every prompt.
    pub style: String,
    /// Physics guard appended to every prompt.
    pub physics: String,
    /// Presenter hands.
    pub hands: String,
    /// Default location and light.
    pub set: String,
    /// Default camera when a prompt names none.
    pub camera: String,
    /// Frame aspect, e.g. `9:16`.
    pub aspect: String,
    /// Folder the clips are saved to.
    pub clip_dir: String,
    /// Key action framing sentence.
    pub framing: String,
    /// Clip lengths (seconds) the video model supports.
    pub lengths: Vec<u32>,
}

#[derive(Deserialize)]
struct Patterns {
    has_hands: String,
    no_hands: String,
    camera_words: String,
}

#[derive(Deserialize, Clone)]
struct Text {
    header_scene: String,
    header_one: String,
    length_exact: String,
    length_short: String,
    header: String,
    hands: String,
    cast_prefix: String,
    cast_item: String,
    cast_suffix: String,
    setting: String,
    camera: String,
    tail: String,
    outro_label: String,
    hook_label: String,
    scene_label: String,
}

#[derive(Deserialize, Clone)]
struct BriefText {
    intro: String,
    method: String,
    step: String,
    tip: String,
    scene_heading: String,
    narration: String,
    length: String,
    prompt_label: String,
    prompt_line: String,
}

#[derive(Debug, Clone, Deserialize)]
struct OutroText {
    require: String,
    fallback_narration: String,
    fallback_veo: String,
    strip_prefix: String,
}

#[derive(Deserialize)]
struct File {
    outro: OutroText,
    channel: Channel,
    patterns: Patterns,
    text: Text,
    brief: BriefText,
}

/// One clip the user must produce.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    /// 1-based scene number.
    pub index: usize,
    /// File name to save it under, e.g. `01.mp4`.
    pub file: String,
    /// Narration length in seconds (two decimals).
    pub narration_s: f64,
    /// Clip length to request.
    pub target_veo_s: u32,
    /// Whether this is the outro.
    pub outro: bool,
}

/// The compiled expanders of one pack.
#[derive(Clone)]
pub struct Expander {
    /// The channel defaults; replace with the project's own settings when they exist.
    pub channel: Channel,
    text: Text,
    brief: BriefText,
    outro: OutroText,
    outro_require: Regex,
    has_hands: Regex,
    no_hands: Regex,
    camera_words: Regex,
}

fn trimmed(s: &str) -> &str {
    s.trim().trim_end_matches('.')
}

/// A non-empty string field of a JSON object.
fn field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

impl Expander {
    /// Load from the text of `expand.toml`.
    pub fn from_toml(text: &str) -> Result<Self, ExpandError> {
        let f: File = toml::from_str(text)?;
        let ci = |p: &str| Regex::new(&format!("(?i){p}"));
        Ok(Self {
            has_hands: ci(&f.patterns.has_hands)?,
            no_hands: ci(&f.patterns.no_hands)?,
            camera_words: ci(&f.patterns.camera_words)?,
            outro_require: ci(&f.outro.require)?,
            outro: f.outro,
            channel: f.channel,
            text: f.text,
            brief: f.brief,
        })
    }

    /// Opening line of every prompt: ONE standalone clip of a stated length, so a video model
    /// never merges two pasted scenes into one video.
    pub fn clip_header(
        &self,
        seconds: Option<f64>,
        index: Option<usize>,
        total: Option<usize>,
    ) -> String {
        let t = &self.text;
        let which = match (index, total) {
            (Some(i), Some(n)) if i > 0 && n > 0 => t
                .header_scene
                .replace("{index}", &i.to_string())
                .replace("{total}", &n.to_string()),
            _ => t.header_one.clone(),
        };
        let length = match seconds {
            Some(s) if s != 0.0 => t
                .length_exact
                .replace("{seconds}", &(s.trunc() as i64).to_string()),
            _ => t.length_short.clone(),
        };
        t.header
            .replace("{which}", &which)
            .replace("{length}", &length)
    }

    /// Fixed presenter-hands description for scenes that show hands (else empty).
    pub fn hands_line(&self, prompt: &str, hands: Option<&str>) -> String {
        if !self.has_hands.is_match(prompt) || self.no_hands.is_match(prompt) {
            return String::new();
        }
        let desc = trimmed(
            hands
                .filter(|h| !h.is_empty())
                .unwrap_or(&self.channel.hands),
        );
        if desc.is_empty() {
            String::new()
        } else {
            self.text.hands.replace("{desc}", desc)
        }
    }

    /// Fixed look of every `visual_bible` entity the scene mentions, so the writer can say just
    /// "the tomato" and the model still gets the approved description.
    pub fn cast_line(&self, prompt: &str, bible: Option<&Value>) -> String {
        let low = prompt.to_lowercase();
        let mut items = Vec::new();
        for (key, desc) in bible.and_then(Value::as_object).into_iter().flatten() {
            let Some(desc) = desc.as_str() else { continue };
            if matches!(key.to_lowercase().as_str(), "setting" | "hands") {
                continue;
            }
            let mentioned = Regex::new(&format!(r"(?i)\b{}(?:e?s)?\b", regex::escape(key)))
                .is_ok_and(|re| re.is_match(prompt));
            if !mentioned {
                continue;
            }
            let d = trimmed(desc);
            if low.contains(&strip_article(d).to_lowercase()) {
                continue; // already spelled out in the prompt
            }
            items.push(
                self.text
                    .cast_item
                    .replace("{key}", key)
                    .replace("{desc}", d),
            );
        }
        if items.is_empty() {
            String::new()
        } else {
            format!(
                "{}{}{}",
                self.text.cast_prefix,
                items.join("; "),
                self.text.cast_suffix
            )
        }
    }

    /// Fixed location and light for every scene of a video.
    pub fn setting_line(&self, setting: Option<&str>) -> String {
        let s = trimmed(
            setting
                .filter(|s| !s.is_empty())
                .unwrap_or(&self.channel.set),
        );
        if s.is_empty() {
            String::new()
        } else {
            self.text.setting.replace("{setting}", s)
        }
    }

    /// Default camera when the scene prompt does not name shot size or angle itself.
    pub fn camera_line(&self, prompt: &str) -> String {
        if self.camera_words.is_match(prompt) || self.channel.camera.is_empty() {
            return String::new();
        }
        self.text
            .camera
            .replace("{camera}", trimmed(&self.channel.camera))
    }

    /// The full text handed to the video model: clip header, the scene's own prompt, cast,
    /// presenter hands, setting, camera, framing, risk guards, style, physics, no speech or text.
    #[allow(clippy::too_many_arguments)]
    pub fn full_prompt(
        &self,
        guards: &GuardCatalog,
        veo_prompt: Option<&str>,
        seconds: Option<f64>,
        index: Option<usize>,
        total: Option<usize>,
        hands: Option<&str>,
        setting: Option<&str>,
        bible: Option<&Value>,
    ) -> String {
        let base = veo_prompt.unwrap_or("").trim().trim_end_matches('.');
        let shows_hands = !self.no_hands.is_match(base);
        let guard_text: String = guards
            .sentences_for(base, shows_hands)
            .iter()
            .map(|g| format!(" {g}."))
            .collect();
        let c = &self.channel;
        format!(
            "{} {base}.{}{}{}{} {}.{guard_text} {}. {}. {}",
            self.clip_header(seconds, index, total),
            self.cast_line(base, bible),
            self.hands_line(base, hands),
            self.setting_line(setting),
            self.camera_line(base),
            c.framing,
            c.style,
            c.physics,
            self.text.tail.replace("{aspect}", &c.aspect),
        )
    }

    /// The "like and subscribe" scene that ends every video, themed to the topic: the scenario's
    /// own outro, or a safe default when it is missing or does not ask to subscribe.
    pub fn outro(&self, data: &Value, topic: &str) -> Value {
        let o = data
            .get("outro")
            .filter(|o| o.as_object().is_some_and(|m| !m.is_empty()));
        // Python `a or b`: the first non-empty text wins, then it is trimmed.
        let raw = |v: Option<&Value>, k: &str| v.and_then(|v| field(v, k)).map(str::to_owned);
        let mut narration = raw(o, "narration").unwrap_or_default().trim().to_owned();
        let mut veo = raw(o, "veo_prompt")
            .or_else(|| raw(o, "image_prompt"))
            .unwrap_or_default()
            .trim()
            .to_owned();
        let lower = topic.to_lowercase();
        let subject = lower
            .strip_prefix(self.outro.strip_prefix.as_str())
            .unwrap_or(&lower);
        if narration.is_empty() || !self.outro_require.is_match(&narration) {
            narration = self.outro.fallback_narration.replace("{topic}", subject);
        }
        if veo.is_empty() {
            let last = data
                .get("scenes")
                .and_then(Value::as_array)
                .and_then(|s| s.last());
            veo = raw(last, "veo_prompt")
                .or_else(|| raw(last, "image_prompt"))
                .unwrap_or_else(|| self.outro.fallback_veo.replace("{topic}", topic));
        }
        let mut res =
            serde_json::json!({"narration": narration, "veo_prompt": veo, "_outro": true});
        for k in ["clip_start", "clip_speed"] {
            if let Some(v) = o.and_then(|o| o.get(k)).filter(|v| !v.is_null()) {
                res[k] = v.clone();
            }
        }
        res
    }

    /// The clip length to request: the nearest supported length at or above the narration.
    pub fn suggested_length(&self, narration_s: f64) -> u32 {
        let mut lengths = self.channel.lengths.clone();
        lengths.sort_unstable();
        lengths
            .iter()
            .copied()
            .find(|l| f64::from(*l) >= narration_s)
            .or_else(|| lengths.last().copied())
            .unwrap_or(0)
    }

    /// `BRIEF.md` as text, and the clips it asks for. `scenes` includes the outro (marked
    /// `_outro`); `durations` is the narration length in seconds per scene; `fallback_title`
    /// (the job folder name) is used when the scenario has no title.
    pub fn brief(
        &self,
        guards: &GuardCatalog,
        fallback_title: &str,
        data: &Value,
        scenes: &[Value],
        durations: &[f64],
    ) -> (String, Vec<Clip>) {
        let title = field(data, "title").map_or("", str::trim);
        let c = &self.channel;
        let b = &self.brief;
        let heading = if title.is_empty() {
            fallback_title
        } else {
            title
        };
        let mut lines: Vec<String> = b
            .intro
            .replace("{title}", heading)
            .replace("{clip_dir}", &c.clip_dir)
            .trim_end_matches('\n')
            .split('\n')
            .map(str::to_owned)
            .collect();
        lines.push(String::new());
        let steps = data.get("verified_steps").filter(|s| s.is_object());
        let method = steps.and_then(|s| field(s, "method"));
        let step_list: Vec<&str> = steps
            .and_then(|s| s.get("steps"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if method.is_some() || !step_list.is_empty() {
            lines.push(b.method.replace("{method}", method.unwrap_or("")));
            for st in &step_list {
                lines.push(b.step.replace("{step}", st));
            }
            if let Some(tip) = steps.and_then(|s| field(s, "tip")) {
                lines.push(b.tip.replace("{tip}", tip));
            }
            lines.push(String::new());
        }
        lines.push("---".into());
        lines.push(String::new());

        let bible = data
            .get("visual_bible")
            .filter(|v| v.as_object().is_some_and(|m| !m.is_empty()));
        let total = scenes.len().min(durations.len());
        let mut clips = Vec::new();
        for (n, (s, d)) in scenes.iter().zip(durations).enumerate() {
            let i = n + 1;
            let is_outro = s.get("_outro").is_some_and(crate::casting::truthy);
            let label = if is_outro {
                self.text.outro_label.clone()
            } else if i == 1 {
                self.text.hook_label.clone()
            } else {
                self.text.scene_label.replace("{index}", &i.to_string())
            };
            let target = self.suggested_length(*d);
            let file = format!("{i:02}.mp4");
            let narration_s = format!("{d:.2}").parse::<f64>().unwrap_or(*d);
            clips.push(Clip {
                index: i,
                file: file.clone(),
                narration_s,
                target_veo_s: target,
                outro: is_outro,
            });
            lines.push(
                b.scene_heading
                    .replace("{index}", &i.to_string())
                    .replace("{label}", &label)
                    .replace("{clip_dir}", &c.clip_dir)
                    .replace("{file}", &file),
            );
            lines.push(
                b.narration
                    .replace("{seconds}", &format!("{d:.1}"))
                    .replace(
                        "{text}",
                        s.get("narration").and_then(Value::as_str).unwrap_or(""),
                    ),
            );
            lines.push(b.length.replace("{target}", &target.to_string()));
            lines.push(b.prompt_label.clone());
            lines.push(String::new());
            let prompt = field(s, "veo_prompt").or_else(|| field(s, "image_prompt"));
            let full = self.full_prompt(
                guards,
                prompt,
                Some(f64::from(target)),
                Some(i),
                Some(total),
                bible.and_then(|b| field(b, "hands")),
                bible.and_then(|b| field(b, "setting")),
                bible,
            );
            lines.push(b.prompt_line.replace("{prompt}", &full));
            lines.push(String::new());
        }
        (lines.join("\n") + "\n", clips)
    }
}

/// `re.sub(r"^(a|an|the)\s+", "", d, flags=re.I)`.
fn strip_article(d: &str) -> &str {
    let lower = d.to_lowercase();
    for art in ["an", "the", "a"] {
        if let Some(rest) = lower.strip_prefix(art) {
            if rest.starts_with(char::is_whitespace) {
                let skip = art.len() + (rest.len() - rest.trim_start().len());
                return d.get(skip..).unwrap_or(d);
            }
        }
    }
    d
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use std::path::{Path, PathBuf};

    use serde_json::json;

    use super::*;

    fn pack_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/youtube-short-howto")
    }

    fn expander() -> Expander {
        Expander::from_toml(&std::fs::read_to_string(pack_dir().join("expand.toml")).unwrap())
            .unwrap()
    }

    fn guards() -> GuardCatalog {
        GuardCatalog::from_toml(
            &std::fs::read_to_string(pack_dir().join("risk_guards.toml")).unwrap(),
        )
        .unwrap()
    }

    /// The legacy fixtures with the one intended change applied (TF-00086): the clip length
    /// phrase now asks for the action first instead of an exact length.
    fn golden() -> Value {
        let raw = include_str!("../tests/golden/expand.json");
        let re = regex::Regex::new(r"exactly (\d+) seconds long").unwrap();
        let new = expander().text.length_exact.replace("{seconds}", "$1");
        serde_json::from_str(&re.replace_all(raw, new.as_str())).unwrap()
    }

    fn opt(v: &Value) -> Option<&str> {
        v.as_str()
    }

    #[test]
    fn headers_and_lengths_equal_the_legacy_ones() {
        let (e, g) = (expander(), golden());
        for h in g["headers"].as_array().unwrap() {
            let a = &h[0];
            let n = |i: usize| a[i].as_f64();
            let got = e.clip_header(n(0), n(1).map(|x| x as usize), n(2).map(|x| x as usize));
            assert_eq!(got, h[1].as_str().unwrap(), "{a}");
        }
        for l in g["lengths"].as_array().unwrap() {
            assert_eq!(
                u64::from(e.suggested_length(l[0].as_f64().unwrap())),
                l[1].as_u64().unwrap(),
                "{l}"
            );
        }
    }

    #[test]
    fn the_small_lines_equal_the_legacy_ones() {
        let e = expander();
        for l in golden()["lines"].as_array().unwrap() {
            if l.get("bible").is_some() {
                let prompt = l["prompt"].as_str().unwrap_or("");
                assert_eq!(
                    e.hands_line(prompt, opt(&l["hands"])),
                    l["hands_line"].as_str().unwrap(),
                    "{l}"
                );
                assert_eq!(
                    e.cast_line(prompt, Some(&l["bible"])),
                    l["cast"].as_str().unwrap(),
                    "{l}"
                );
                assert_eq!(
                    e.cast_line(prompt, None),
                    l["no_bible_cast"].as_str().unwrap(),
                    "{l}"
                );
                assert_eq!(e.camera_line(prompt), l["camera"].as_str().unwrap(), "{l}");
            } else {
                assert_eq!(
                    e.setting_line(opt(&l["setting"])),
                    l["setting_line"].as_str().unwrap(),
                    "{l}"
                );
            }
        }
    }

    #[test]
    fn full_prompts_equal_the_legacy_ones() {
        let (e, g, guards) = (expander(), golden(), guards());
        for c in g["full"].as_array().unwrap() {
            let got = e.full_prompt(
                &guards,
                opt(&c["prompt"]),
                c["seconds"].as_f64(),
                c["index"].as_u64().map(|x| x as usize),
                c["total"].as_u64().map(|x| x as usize),
                opt(&c["hands"]),
                opt(&c["setting"]),
                Some(&c["bible"]).filter(|b| !b.is_null()),
            );
            assert_eq!(got, c["text"].as_str().unwrap(), "{c}");
        }
    }

    #[test]
    fn briefs_equal_the_legacy_ones_byte_for_byte() {
        let (e, g, guards) = (expander(), golden(), guards());
        for b in g["briefs"].as_array().unwrap() {
            let durations: Vec<f64> = b["durations"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_f64)
                .collect();
            let (md, clips) = e.brief(
                &guards,
                b["fallback"].as_str().unwrap(),
                &b["data"],
                b["scenes"].as_array().unwrap(),
                &durations,
            );
            assert_eq!(md, b["md"].as_str().unwrap());
            let got: Vec<Value> = clips
                .iter()
                .map(|c| {
                    json!({"index": c.index, "file": c.file, "narration_s": c.narration_s,
                    "target_veo_s": c.target_veo_s, "outro": c.outro})
                })
                .collect();
            assert_eq!(Value::Array(got), b["clips"]);
        }
    }

    #[test]
    fn outros_equal_the_legacy_ones() {
        let e = expander();
        for o in golden()["outros"].as_array().unwrap() {
            assert_eq!(e.outro(&o[0], o[1].as_str().unwrap()), o[2], "{o}");
        }
    }

    #[test]
    fn topic_log_equals_the_legacy_one() {
        let t = &golden()["topics"];
        let mut list = Vec::new();
        for pair in t["seq"].as_array().unwrap() {
            crate::topics::append(
                &mut list,
                pair[0].as_str().unwrap(),
                opt(&pair[1]),
                "2026-12-21",
            );
        }
        assert_eq!(Value::Array(list.clone()), t["final"]);
        assert_eq!(
            crate::topics::summary(&list),
            t["summary"].as_str().unwrap()
        );
    }
}
