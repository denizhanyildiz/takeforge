//! The cast form (TF-00066; ported from the legacy bridge's `cast` / `save_cast`): the list of
//! things the user must approve, and the application of the user's answers to the scenario.
//!
//! **Owns:** one card per visible thing (a per-video `hands` override folds into the channel
//! default card), the scenes each card appears in, and the rules for accepting answers.
//! **Never:** reads or writes files, or knows what the channel's default hands are (the caller
//! passes them: the project's choice or the pack's default).
//! **Invariants:** people and animals (`ask_always`) are never decided silently; the cast is
//! approved (`casting_confirmed`) only when nothing is left undescribed; on any problem nothing
//! is returned to write.

use regex::RegexBuilder;
use serde_json::{json, Map, Value};

use crate::pack::Pack;

/// The card that stands for the channel's presenter hands.
const HANDS_CARD: &str = "hands (channel default)";

/// Longest accepted description of one thing (a look is a sentence or two).
const MAX_ANSWER_CHARS: usize = 2_000;

/// `(label, video prompt)` for every scene and the outro, labelled like the quality report.
pub fn scene_prompts(data: &Value) -> Vec<(String, String)> {
    let mut items: Vec<(String, String)> = data
        .get("scenes")
        .and_then(Value::as_array)
        .map(|s| {
            s.iter()
                .enumerate()
                .map(|(i, scene)| {
                    let p = scene
                        .get("veo_prompt")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    (format!("scene {}", i + 1), p.to_owned())
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(outro) = data
        .get("outro")
        .filter(|o| o.as_object().is_some_and(|m| !m.is_empty()))
    {
        let p = outro
            .get("veo_prompt")
            .and_then(Value::as_str)
            .unwrap_or("");
        items.push(("outro".into(), p.to_owned()));
    }
    items
}

impl Pack {
    /// The cast cards, each with the scenes it appears in.
    fn cast_cards(&self, data: &Value, hands: &str) -> Vec<Map<String, Value>> {
        let casting = &self.casting;
        let mut rows: Vec<crate::casting::CastRow> = casting.cast_list(data, hands);
        // A per-video `hands` override would show twice (the default card and a plain `hands`
        // card, both writing `visual_bible.hands`): keep the default card, showing the override.
        let default = rows.iter().position(|r| r.entity == HANDS_CARD);
        let over = rows.iter().position(|r| r.entity.to_lowercase() == "hands");
        if let (Some(d), Some(o)) = (default, over) {
            if let Some(desc) = rows[o].description.clone().filter(truthy) {
                rows[d].description = Some(desc);
            }
            rows.remove(o);
        }
        let prompts = scene_prompts(data);
        rows.into_iter()
            .map(|r| {
                let scenes = if r.scenes.is_empty() {
                    self.scenes_of(&r.entity, &r.category, &prompts)
                } else {
                    r.scenes.clone()
                };
                let mut m = Map::new();
                m.insert("entity".into(), json!(r.entity));
                m.insert("category".into(), json!(r.category));
                m.insert("description".into(), r.description.unwrap_or(Value::Null));
                m.insert("attributes".into(), json!(r.attributes));
                m.insert("ask_always".into(), json!(r.ask_always));
                m.insert("scenes".into(), json!(scenes));
                m
            })
            .collect()
    }

    /// Scene labels whose video prompt shows this thing (every scene for the setting).
    fn scenes_of(&self, entity: &str, category: &str, prompts: &[(String, String)]) -> Vec<String> {
        if category == "setting" {
            return prompts.iter().map(|(l, _)| l.clone()).collect();
        }
        if entity == HANDS_CARD {
            return prompts
                .iter()
                .filter(|(_, p)| {
                    self.casting
                        .entities_in(p)
                        .iter()
                        .any(|(_, c)| c == "hands")
                })
                .map(|(l, _)| l.clone())
                .collect();
        }
        let mut words: Vec<String> = self
            .casting
            .entities_in(entity)
            .into_iter()
            .map(|(w, _)| w)
            .collect();
        if words.is_empty() {
            words.push(entity.to_owned());
        }
        let patterns: Vec<regex::Regex> = words
            .iter()
            .filter_map(|w| {
                RegexBuilder::new(&format!(r"\b{}(?:e?s)?\b", regex::escape(w)))
                    .case_insensitive(true)
                    .build()
                    .ok()
            })
            .collect();
        prompts
            .iter()
            .filter(|(_, p)| patterns.iter().any(|re| re.is_match(p)))
            .map(|(l, _)| l.clone())
            .collect()
    }

    /// What the cast form shows: whether the cast is approved, what is wrong, and the cards.
    pub fn cast_form(&self, data: &Value, hands: &str) -> Value {
        let (ok, problems) = self.casting.status(data, hands);
        json!({ "ok": ok, "problems": problems, "entities": self.cast_cards(data, hands) })
    }

    /// Write the user's answers into `visual_bible` and approve the cast. `answers` maps each card
    /// to its description; an empty answer keeps the current look, except for people and animals,
    /// which must be answered. The approved hands, and the channel's place `set` (empty: none)
    /// when the video has none of its own, are written too: the clip prompts read only the bible.
    /// Returns the normalised scenario to save and the new bible.
    pub fn apply_cast(
        &self,
        data: &Value,
        hands: &str,
        set: &str,
        answers: &Value,
    ) -> Result<(Value, Value), String> {
        let Some(answers) = answers.as_object() else {
            return Err("Missing 'answers' (one description per cast entry).".into());
        };
        let cards = self.cast_cards(data, hands);
        let known = |e: &str| cards.iter().any(|c| c["entity"] == e);
        let mut unknown: Vec<&str> = answers
            .keys()
            .map(String::as_str)
            .filter(|e| !known(e))
            .collect();
        if !unknown.is_empty() {
            unknown.sort_unstable();
            return Err(format!(
                "These are not in this video's cast (re-open the cast form): {}",
                unknown.join(", ")
            ));
        }
        let mut bible: Map<String, Value> = data
            .get("visual_bible")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut must_decide = Vec::new();
        let mut approved_hands = None;
        for card in &cards {
            let entity = card["entity"].as_str().unwrap_or("");
            let text = match answers.get(entity) {
                None | Some(Value::Null) => "",
                Some(Value::String(s)) => s.trim(),
                Some(_) => return Err(format!("The description of '{entity}' must be text.")),
            };
            if text.chars().count() > MAX_ANSWER_CHARS {
                return Err(format!(
                    "The description of '{entity}' is too long; keep it short."
                ));
            }
            if entity == HANDS_CARD {
                let shown = card["description"].as_str().unwrap_or("").trim();
                let text = [text, shown, hands].into_iter().find(|t| !t.is_empty());
                approved_hands = text.map(str::to_owned);
                continue;
            }
            if text.is_empty() {
                if card["ask_always"] == true {
                    must_decide.push(entity.to_owned());
                }
                continue;
            }
            // Names are lower-cased in the list: write the look under the key the scenario
            // already uses instead of adding a second one.
            let key = bible
                .keys()
                .find(|k| k.to_lowercase() == entity.to_lowercase())
                .cloned()
                .unwrap_or_else(|| entity.to_owned());
            bible.insert(key, json!(text));
        }
        if !must_decide.is_empty() {
            return Err(format!(
                "You must decide how these look (people and animals are never chosen for you): {}",
                must_decide.join(", ")
            ));
        }
        let mut updated = data.clone();
        updated["visual_bible"] = Value::Object(bible.clone());
        let missing = self.casting.uncovered(&updated, hands);
        if !missing.is_empty() {
            let list: Vec<String> = missing
                .iter()
                .map(|m| format!("{} ({}, {})", m.word, m.category, m.scenes.join(", ")))
                .collect();
            return Err(format!("Still missing a description: {}", list.join(", ")));
        }
        if let Some(text) = approved_hands {
            bible.retain(|k, _| k.to_lowercase() != "hands");
            bible.insert("hands".into(), json!(text));
        }
        let place = bible
            .iter()
            .filter(|(k, _)| k.to_lowercase() == "setting")
            .filter_map(|(_, v)| v.as_str().map(str::trim))
            .chain([set])
            .find(|s| !s.is_empty())
            .map(str::to_owned);
        if let Some(text) = place {
            bible.retain(|k, _| k.to_lowercase() != "setting");
            bible.insert("setting".into(), json!(text));
        }
        updated["visual_bible"] = Value::Object(bible.clone());
        updated["casting_confirmed"] = Value::Bool(true);
        let scenario = self
            .normalize_scenario(&updated)
            .map_err(|p| format!("The cast could not be saved: {}", p.join("; ")))?;
        Ok((scenario, Value::Object(bible)))
    }
}

/// Python truthiness for a description: non-empty text.
fn truthy(v: &Value) -> bool {
    v.as_str().map_or(!v.is_null(), |s| !s.is_empty())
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

    fn scenario() -> Value {
        json!({"topic": "t", "title": "T", "visual_bible": {"setting": "a kitchen"},
          "scenes": [{"narration": "Hook.", "veo_prompt": "A knife lies on the board. Two hands hold a tomato."},
                     {"narration": "Step.", "veo_prompt": "A cat sits by the sink."},
                     {"narration": "Tip.", "veo_prompt": "A bright kitchen."}],
          "outro": {"narration": "Bye.", "veo_prompt": "A tidy counter."}})
    }

    #[test]
    fn the_form_lists_the_hands_card_and_each_missing_thing_with_its_scenes() {
        let form = pack().cast_form(&scenario(), "gloved hands");
        assert_eq!(form["ok"], false);
        let cards = form["entities"].as_array().unwrap();
        let find = |e: &str| {
            cards
                .iter()
                .find(|c| c["entity"] == e)
                .unwrap_or_else(|| panic!("{e}: {cards:?}"))
        };
        assert_eq!(find(HANDS_CARD)["scenes"], json!(["scene 1"]));
        assert_eq!(find("setting")["scenes"].as_array().unwrap().len(), 4);
        assert_eq!(find("cat")["ask_always"], true);
        assert_eq!(find("cat")["scenes"], json!(["scene 2"]));
    }

    #[test]
    fn answers_are_written_the_cast_is_approved_and_people_and_animals_must_be_answered() {
        let p = pack();
        let data = p.normalize_scenario(&scenario()).unwrap();
        let err = p
            .apply_cast(
                &data,
                "gloved hands",
                "",
                &json!({"knife": "a steel chef's knife"}),
            )
            .unwrap_err();
        assert!(err.contains("must decide") && err.contains("cat"), "{err}");
        let err = p
            .apply_cast(&data, "gloved hands", "", &json!({"dog": "x"}))
            .unwrap_err();
        assert!(err.contains("not in this video's cast"), "{err}");
        let err = p
            .apply_cast(&data, "gloved hands", "", &json!({"cat": 5}))
            .unwrap_err();
        assert!(err.contains("must be text"), "{err}");
        let err = p
            .apply_cast(&data, "gloved hands", "", &json!({"cat": "a grey cat"}))
            .unwrap_err();
        assert!(
            err.contains("Still missing") && err.contains("knife"),
            "{err}"
        );
        let all = json!({"cat": " a grey cat ", "knife": "a steel chef's knife", "tomato": "one ripe tomato", "board": "a wooden board"});
        let (scenario, bible) = p
            .apply_cast(&data, "gloved hands", "", &all)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(scenario["casting_confirmed"], true);
        assert_eq!(bible["cat"], "a grey cat");
        assert_eq!(scenario["visual_bible"], bible);
        assert!(p.casting.status(&scenario, "gloved hands").0);
    }

    /// The hands and place of Settings → Models reach the clip prompts through the bible.
    #[test]
    fn the_channel_hands_and_place_are_written_when_the_cast_is_approved() {
        let p = pack();
        let all = json!({"cat": "a grey cat", "knife": "a steel knife", "tomato": "one ripe tomato", "board": "a wooden board"});
        let approve = |data: &Value, answers: &Value| {
            p.apply_cast(data, "gloved hands", "a garage", answers)
                .unwrap()
                .1
        };
        let mut data = p.normalize_scenario(&scenario()).unwrap();
        let bible = approve(&data, &all);
        assert_eq!(bible["hands"], "gloved hands");
        assert_eq!(bible["setting"], "a kitchen", "the video's own place wins");

        data["visual_bible"] = json!({"Hands": "a chef's hands", "Setting": "a boat"});
        assert_eq!(approve(&data, &all)["setting"], "a boat");
        data["visual_bible"] = json!({"Hands": "a chef's hands"});
        let bible = approve(&data, &all);
        assert_eq!(
            bible["hands"], "a chef's hands",
            "the video's own hands win"
        );
        assert!(bible.get("Hands").is_none());
        assert_eq!(bible["setting"], "a garage");

        data["visual_bible"]["Hands"] = json!(" ");
        assert_eq!(approve(&data, &all)["hands"], "gloved hands");

        let mut typed = all.clone();
        typed[HANDS_CARD] = json!("a child's hands");
        assert_eq!(approve(&data, &typed)["hands"], "a child's hands");

        data["scenes"][0]["veo_prompt"] = json!("A knife lies on the board by a tomato.");
        data["visual_bible"] = json!({});
        assert!(
            approve(&data, &all).get("hands").is_none(),
            "no hands shown"
        );
    }

    /// The saved hands ("... young woman") must not pass for the look of a woman in a scene.
    #[test]
    fn a_person_added_after_the_approval_is_still_asked_about() {
        let p = pack();
        let hands = "the hands of one young woman";
        let mut data = p.normalize_scenario(&scenario()).unwrap();
        let all = json!({"cat": "a grey cat", "knife": "a steel knife", "tomato": "one ripe tomato", "board": "a wooden board"});
        (data, _) = p.apply_cast(&data, hands, "", &all).unwrap();
        data["scenes"][2]["veo_prompt"] = json!("A woman smiles.");
        let err = p.apply_cast(&data, hands, "", &all).unwrap_err();
        assert!(
            err.contains("must decide") && err.contains("woman"),
            "{err}"
        );
    }

    /// Output of the legacy bridge's `_cast_rows` + `_scenes_of` for the same input.
    #[test]
    fn the_cards_equal_the_legacy_ones() {
        let mut data = scenario();
        data["visual_bible"]["hands"] = json!("a chef's hands");
        data.as_object_mut().unwrap().remove("title");
        data["title"] = json!("T");
        let legacy: Value = serde_json::from_str(r#"[{"entity": "hands (channel default)", "category": "hands", "description": "a chef's hands", "attributes": ["whose hands (age, gender)", "skin tone", "nails (length, polish)", "rings / watch / jewellery", "sleeves (garment and colour)"], "ask_always": true, "scenes": ["scene 1"]}, {"entity": "setting", "category": "setting", "description": "a kitchen", "attributes": ["room", "surfaces and materials", "backdrop", "light direction and time of day"], "ask_always": false, "scenes": ["scene 1", "scene 2", "scene 3", "outro"]}, {"entity": "tomato", "category": "produce", "description": null, "scenes": ["scene 1"], "attributes": ["variety", "colour", "ripeness", "size", "count", "state (whole / cut / peeled)"], "ask_always": false}, {"entity": "knife", "category": "tool", "description": null, "scenes": ["scene 1"], "attributes": ["material", "colour", "size", "handle colour / finish"], "ask_always": false}, {"entity": "board", "category": "tool", "description": null, "scenes": ["scene 1"], "attributes": ["material", "colour", "size", "handle colour / finish"], "ask_always": false}, {"entity": "cat", "category": "animal", "description": null, "scenes": ["scene 2"], "attributes": ["species and breed", "size", "coat / feather colour and pattern", "coat length and texture", "age (young / adult / old)", "collar, harness or accessories", "behaviour and mood"], "ask_always": true}]"#).unwrap();
        assert_eq!(pack().cast_form(&data, "gloved hands")["entities"], legacy);
    }

    #[test]
    fn a_hands_override_folds_into_the_default_card() {
        let mut data = scenario();
        data["visual_bible"]["hands"] = json!("a chef's hands");
        let form = pack().cast_form(&data, "gloved hands");
        let cards = form["entities"].as_array().unwrap();
        assert_eq!(
            cards
                .iter()
                .filter(|c| c["entity"]
                    .as_str()
                    .unwrap()
                    .to_lowercase()
                    .starts_with("hands"))
                .count(),
            1
        );
        assert_eq!(cards[0]["entity"], HANDS_CARD);
        assert_eq!(cards[0]["description"], "a chef's hands");
    }
}
