//! The native text pipeline (TF-00064, ADR-0011): topic check → draft → lint → review → verify →
//! casting → brief, for one run.
//!
//! **Owns:** step order, role routing to providers, what each step stores, resuming a failed run,
//! and the pause for the user's cast approval.
//! **Never:** knows a provider's wire format, writes a rule's wording (rules, schemas, lint and
//! expanders come from the [`Pack`]), calls a model outside [`Metered`] (so every call is cached,
//! budgeted and ledgered), or asks the UI anything (it returns [`Outcome::NeedsCast`]).
//! **Invariant:** a run resumes at the first step without a stored output for the same inputs.
//! A changed topic, pack, route or earlier output changes the inputs and so re-runs the step.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use takeforge_packs::{topics, Clip, Pack, Severity};
use takeforge_providers::{
    manual::validate_schema, ChatRequest, LlmProvider, Message, Role as ChatRole, SystemBlock,
};
use takeforge_store::{CacheCaps, RunRecord, StepRecord, Store, StoreError};
use thiserror::Error;

use crate::metered::{Metered, StepError};
use crate::project::{Project, ReviewPolicy, Role};

/// Words a narrator speaks per second; the real length comes from the voice step (M3).
// shortcut: the brief is written before any audio exists, so scene length is estimated from the
// word count (about 150 words a minute); replace with measured durations once TTS runs first.
const WORDS_PER_SECOND: f64 = 2.5;

/// Why a run stopped. Every message is meant to be shown to the user as it is.
#[derive(Debug, Error)]
pub enum EngineError {
    /// The topic was already made.
    #[error("You already made a video about this topic: \"{0}\". Pick a different topic.")]
    Duplicate(String),
    /// A model step failed (budget, provider, ledger).
    #[error(transparent)]
    Step(#[from] StepError),
    /// The run's saved state could not be read or written.
    #[error("could not save the run: {0}")]
    Store(#[from] StoreError),
    /// No provider is set up for a role.
    #[error("No model is set up for the {0} role. Open Settings → Models and choose one.")]
    NoRoute(&'static str),
    /// The project names a provider the app has not set up.
    #[error("The provider \"{0}\" is not set up. Add its key or start it in Settings → Connected models.")]
    NoProvider(String),
    /// The model answered, but not in the requested shape.
    #[error("The {step} step got an answer that does not fit: {}", .problems.join("; "))]
    Invalid {
        /// Step id.
        step: &'static str,
        /// What is wrong.
        problems: Vec<String>,
    },
    /// The accuracy check found problems.
    #[error("The accuracy check found problems: {}", .0.join("; "))]
    Verification(Vec<String>),
    /// The cast is not ready to approve.
    #[error("The cast is not ready: {}", .0.join("; "))]
    Cast(Vec<String>),
}

/// The providers the app has set up, by id.
#[derive(Default, Clone)]
pub struct ProviderSet(HashMap<String, Arc<dyn LlmProvider>>);

impl ProviderSet {
    /// Add a provider under its own id.
    pub fn insert(&mut self, provider: Arc<dyn LlmProvider>) {
        self.0.insert(provider.id().to_owned(), provider);
    }

    fn get(&self, id: &str) -> Option<&Arc<dyn LlmProvider>> {
        self.0.get(id)
    }
}

/// What to run.
#[derive(Debug, Clone)]
pub struct RunRequest {
    /// Run id; the same id resumes the same run.
    pub run_id: String,
    /// The topic.
    pub topic: String,
    /// The log of topics already made (see `takeforge_packs::topics`).
    pub topics: Vec<Value>,
}

/// A finished text run.
#[derive(Debug, Clone)]
pub struct Finished {
    /// The approved scenario.
    pub scenario: Value,
    /// `BRIEF.md`.
    pub brief_md: String,
    /// The clips the brief asks for.
    pub clips: Vec<Clip>,
    /// Lint findings left in the scenario, as one line each.
    pub findings: Vec<String>,
}

/// How a run ended.
#[derive(Debug, Clone)]
pub enum Outcome {
    /// Everything is done.
    Finished(Box<Finished>),
    /// The user must approve the cast first: answer the questions, then call
    /// [`TextEngine::confirm_cast`] and run again.
    NeedsCast {
        /// The scenario as it stands.
        scenario: Value,
        /// The question sheet.
        questions: String,
        /// What is missing.
        problems: Vec<String>,
    },
}

/// One model call: who answers, with which prompt, in which shape.
struct Ask<'a> {
    role: Role,
    step: &'static str,
    system: Vec<String>,
    user: String,
    schema: &'a Value,
    max_tokens: u32,
}

/// Told the id of each step as it starts (`draft`, `review`, ...), so a screen can show where the run is.
pub type Progress = Arc<dyn Fn(&'static str) + Send + Sync>;

/// The text pipeline of one channel.
pub struct TextEngine {
    pack: Arc<Pack>,
    store: Store,
    providers: ProviderSet,
    project: Project,
    caps: CacheCaps,
    progress: Option<Progress>,
}

fn sha(v: &Value) -> String {
    Sha256::digest(v.to_string().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn fence_free(text: &str) -> &str {
    let t = text.trim();
    match (t.find("```"), t.rfind("```")) {
        (Some(a), Some(b)) if b > a => {
            let inner = &t[a + 3..b];
            inner
                .split_once('\n')
                .map_or(inner, |(_, rest)| rest)
                .trim()
        }
        _ => t,
    }
}

impl TextEngine {
    /// An engine for `project`, calling `providers`, storing in `store`.
    pub fn new(
        pack: Arc<Pack>,
        store: Store,
        providers: ProviderSet,
        project: Project,
        caps: CacheCaps,
    ) -> Self {
        Self {
            pack,
            store,
            providers,
            project,
            caps,
            progress: None,
        }
    }

    /// Report each step to `progress` as it starts.
    #[must_use]
    pub fn with_progress(mut self, progress: Progress) -> Self {
        self.progress = Some(progress);
        self
    }

    fn hands(&self) -> String {
        if self.project.hands.is_empty() {
            self.pack.casting.default_hands.clone()
        } else {
            self.project.hands.clone()
        }
    }

    /// Run (or resume) the text steps.
    pub async fn run(&self, req: &RunRequest) -> Result<Outcome, EngineError> {
        self.store
            .run_start(RunRecord {
                run_id: req.run_id.clone(),
                project: self.project.name.clone(),
                topic: req.topic.clone(),
                status: "running".into(),
            })
            .await?;
        let result = self.steps(req).await;
        let status = match &result {
            Ok(Outcome::Finished(_)) => "done",
            Ok(Outcome::NeedsCast { .. }) => "stopped",
            Err(_) => "failed",
        };
        self.store.run_finish(&req.run_id, status).await?;
        result
    }

    /// Record the user's approval: `scenario` is the scenario with the cast answered in
    /// `visual_bible` and `casting_confirmed: true`. Refused while anything is undescribed.
    pub async fn confirm_cast(&self, run_id: &str, scenario: Value) -> Result<(), EngineError> {
        let (ok, problems) = self.pack.casting.status(&scenario, &self.hands());
        if !ok {
            return Err(EngineError::Cast(problems));
        }
        let saved = self.store.steps(run_id).await?;
        let before = Self::stored(&saved, "review")
            .or_else(|| Self::stored(&saved, "lint"))
            .and_then(|r| r.get("scenario").cloned())
            .unwrap_or(Value::Null);
        let input = json!({"scenario": before, "hands": self.hands()});
        self.save(run_id, "casting", &input, Ok(&scenario)).await
    }

    fn stored(saved: &[StepRecord], id: &str) -> Option<Value> {
        saved
            .iter()
            .find(|s| s.step_id == id && s.status == "done")
            .and_then(|s| s.output.as_deref())
            .and_then(|o| serde_json::from_str(o).ok())
    }

    async fn save(
        &self,
        run_id: &str,
        id: &str,
        input: &Value,
        out: Result<&Value, &EngineError>,
    ) -> Result<(), EngineError> {
        let (output, status, error) = match out {
            Ok(v) => (Some(v.to_string()), "done", None),
            Err(e) => (None, "failed", Some(e.to_string())),
        };
        self.store
            .step_save(
                run_id,
                StepRecord {
                    step_id: id.to_owned(),
                    input_hash: sha(input),
                    output,
                    status: status.into(),
                    error,
                },
            )
            .await?;
        Ok(())
    }

    /// The stored output of step `id` when it ran with exactly these inputs; else run `work`,
    /// store its result (or its failure) and return it.
    async fn step<F>(
        &self,
        run_id: &str,
        saved: &[StepRecord],
        id: &'static str,
        input: &Value,
        work: F,
    ) -> Result<Value, EngineError>
    where
        F: std::future::Future<Output = Result<Value, EngineError>>,
    {
        if let Some(progress) = &self.progress {
            progress(id);
        }
        let hash = sha(input);
        if let Some(rec) = saved
            .iter()
            .find(|s| s.step_id == id && s.status == "done" && s.input_hash == hash)
        {
            if let Some(v) = rec
                .output
                .as_deref()
                .and_then(|o| serde_json::from_str(o).ok())
            {
                return Ok(v);
            }
        }
        let result = work.await;
        self.save(run_id, id, input, result.as_ref()).await?;
        result
    }

    /// One model call for `role`: the pack's prompt as a cached prefix, the schema as the shape.
    async fn ask(&self, metered: &Metered, a: Ask<'_>) -> Result<Value, EngineError> {
        let Ask {
            role,
            step,
            system,
            user,
            schema,
            max_tokens,
        } = a;
        let route = self
            .project
            .route(role)
            .ok_or(EngineError::NoRoute(role_name(role)))?;
        let provider = self
            .providers
            .get(&route.provider)
            .ok_or_else(|| EngineError::NoProvider(route.provider.clone()))?;
        let request = ChatRequest {
            model: route.model.clone(),
            system: system
                .into_iter()
                .map(|text| SystemBlock {
                    text,
                    cacheable: true,
                })
                .collect(),
            messages: vec![Message {
                role: ChatRole::User,
                content: user,
            }],
            response_schema: Some(schema.clone()),
            max_output_tokens: max_tokens,
            ..ChatRequest::default()
        };
        let fits = |text: &str| {
            serde_json::from_str::<Value>(fence_free(text))
                .is_ok_and(|v| validate_schema(schema, &v).is_ok())
        };
        let reply = metered
            .run_step(provider, step, max_tokens, request, &fits)
            .await?;
        let value: Value =
            serde_json::from_str(fence_free(&reply.text)).map_err(|e| EngineError::Invalid {
                step,
                problems: vec![format!("the reply is not valid JSON ({e})")],
            })?;
        validate_schema(schema, &value).map_err(|p| EngineError::Invalid {
            step,
            problems: vec![p],
        })?;
        Ok(value)
    }

    fn lint(&self, scenario: &Value) -> Value {
        let mut s = scenario.clone();
        self.pack.lint.sanitize_hype(&mut s);
        let findings: Vec<Value> = self
            .pack
            .lint
            .slop_findings(&s)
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
        let warnings: Vec<Value> = self
            .pack
            .lint
            .lint_scenario_prompts(&s)
            .into_iter()
            .map(|(p, m)| json!([p, m]))
            .collect();
        json!({"scenario": s, "findings": findings, "prompt_warnings": warnings})
    }

    async fn steps(&self, req: &RunRequest) -> Result<Outcome, EngineError> {
        let id = req.run_id.as_str();
        let saved = self.store.steps(id).await?;
        let pack = &self.pack;
        let version = pack.cache_version();
        let metered = Metered::open(
            self.store.clone(),
            id,
            version.clone(),
            self.caps,
            self.project.tokens_per_run(),
        )
        .await?;
        let route = |role| {
            self.project
                .route(role)
                .map(|r| json!([r.provider, r.model]))
                .unwrap_or(Value::Null)
        };

        // 1. topic_check (code)
        let input = json!({"topic": req.topic, "log": sha(&Value::Array(req.topics.clone()))});
        self.step(id, &saved, "topic_check", &input, async {
            match topics::find_duplicate(&req.topics, &req.topic) {
                Some(title) => Err(EngineError::Duplicate(title)),
                None => Ok(json!({"duplicate": null})),
            }
        })
        .await?;

        // 2. draft (model)
        let input = json!({"topic": req.topic, "pack": version, "route": route(Role::Drafter)});
        let draft = self
            .step(id, &saved, "draft", &input, async {
                let scenario = self
                    .ask(
                        &metered,
                        Ask {
                            role: Role::Drafter,
                            step: "draft",
                            system: vec![
                                pack.scenario_prompt().to_owned(),
                                pack.veo_prompt_guide().to_owned(),
                            ],
                            user: format!("Topic: {}", req.topic),
                            schema: &pack.scenario_schema,
                            max_tokens: pack.limits.draft,
                        },
                    )
                    .await?;
                pack.validate_scenario(&scenario)
                    .map_err(|problems| EngineError::Invalid {
                        step: "draft",
                        problems,
                    })?;
                Ok(scenario)
            })
            .await?;

        // 3. lint (code)
        let linted = self
            .step(
                id,
                &saved,
                "lint",
                &json!({"scenario": draft, "pack": version}),
                async { Ok(self.lint(&draft)) },
            )
            .await?;

        // 4. review (model, by policy)
        let blocks = linted["findings"]
            .as_array()
            .is_some_and(|f| f.iter().any(|x| x[0] == "block"));
        let wanted = match self.project.review_policy {
            ReviewPolicy::Always => true,
            ReviewPolicy::WhenLintFails => blocks,
            ReviewPolicy::Never => false,
        };
        let reviewing = wanted && self.project.route(Role::Reviewer).is_some();
        let input = json!({"lint": linted, "reviewing": reviewing, "pack": version, "route": route(Role::Reviewer)});
        let reviewed = self
            .step(id, &saved, "review", &input, async {
                if !reviewing {
                    return Ok(json!({"skipped": true, "scenario": linted["scenario"]}));
                }
                let user = json!({"scenario": linted["scenario"], "findings": linted["findings"],
                    "prompt_warnings": linted["prompt_warnings"]})
                .to_string();
                let answer = self
                    .ask(
                        &metered,
                        Ask {
                            role: Role::Reviewer,
                            step: "review",
                            system: vec![pack.review_prompt().to_owned()],
                            user,
                            schema: &pack.review_schema,
                            max_tokens: pack.limits.review,
                        },
                    )
                    .await?;
                let mut scenario = linted["scenario"].clone();
                let patches = answer["patches"].as_array().cloned().unwrap_or_default();
                let mut bad = Vec::new();
                for p in &patches {
                    let (path, value) = (p["path"].as_str().unwrap_or(""), p["value"].clone());
                    match scenario.pointer_mut(path) {
                        Some(slot) if slot.is_string() => *slot = value,
                        _ => bad.push(format!("`{path}` does not point to a text in the scenario")),
                    }
                }
                if !bad.is_empty() {
                    return Err(EngineError::Invalid {
                        step: "review",
                        problems: bad,
                    });
                }
                pack.validate_scenario(&scenario)
                    .map_err(|problems| EngineError::Invalid {
                        step: "review",
                        problems,
                    })?;
                let mut out = self.lint(&scenario);
                out["patches_applied"] = json!(patches.len());
                Ok(out)
            })
            .await?;
        let scenario = reviewed["scenario"].clone();

        // 5. verify (model)
        let input = json!({"scenario": scenario, "pack": version, "route": route(Role::Verifier)});
        self.step(id, &saved, "verify", &input, async {
            let verdict = self
                .ask(
                    &metered,
                    Ask {
                        role: Role::Verifier,
                        step: "verify",
                        system: vec![pack.verify_prompt().to_owned()],
                        user: scenario.to_string(),
                        schema: &pack.verify_schema,
                        max_tokens: pack.limits.verify,
                    },
                )
                .await?;
            if verdict["ok"] == true {
                Ok(verdict)
            } else {
                let problems = verdict["problems"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|p| p.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                Err(EngineError::Verification(problems))
            }
        })
        .await?;

        // 6. casting (code, the user decides)
        let hands = self.hands();
        let input = json!({"scenario": scenario, "hands": hands});
        let (ok, problems) = pack.casting.status(&scenario, &hands);
        let cast_saved = Self::stored(&saved, "casting").filter(|_| {
            saved
                .iter()
                .any(|s| s.step_id == "casting" && s.input_hash == sha(&input))
        });
        let approved = match cast_saved {
            Some(v) => v,
            None if ok => {
                self.save(id, "casting", &input, Ok(&scenario)).await?;
                scenario.clone()
            }
            None => {
                return Ok(Outcome::NeedsCast {
                    questions: pack.casting.questions_markdown(&scenario, &hands),
                    scenario,
                    problems,
                })
            }
        };

        // 7. brief (code)
        let mut expander = pack.expand.clone();
        if !self.project.hands.is_empty() {
            expander.channel.hands.clone_from(&self.project.hands);
        }
        if !self.project.set.is_empty() {
            expander.channel.set.clone_from(&self.project.set);
        }
        let input = json!({"scenario": approved, "channel": [expander.channel.hands, expander.channel.set], "pack": version});
        let brief = self
            .step(id, &saved, "brief", &input, async {
                let mut scenes: Vec<Value> =
                    approved["scenes"].as_array().cloned().unwrap_or_default();
                scenes.push(expander.outro(&approved, &req.topic));
                let durations: Vec<f64> = scenes
                    .iter()
                    .map(|s| {
                        let words = s["narration"]
                            .as_str()
                            .unwrap_or("")
                            .split_whitespace()
                            .count();
                        words as f64 / WORDS_PER_SECOND
                    })
                    .collect();
                let (md, clips) =
                    expander.brief(&pack.guards, &req.topic, &approved, &scenes, &durations);
                let clips: Vec<Value> = clips
                    .iter()
                    .map(|c| {
                        json!({"index": c.index, "file": c.file, "narration_s": c.narration_s,
                        "target_veo_s": c.target_veo_s, "outro": c.outro})
                    })
                    .collect();
                Ok(json!({"brief_md": md, "clips": clips}))
            })
            .await?;

        let clips = brief["clips"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|c| Clip {
                        index: c["index"].as_u64().unwrap_or(0) as usize,
                        file: c["file"].as_str().unwrap_or("").to_owned(),
                        narration_s: c["narration_s"].as_f64().unwrap_or(0.0),
                        target_veo_s: c["target_veo_s"].as_u64().unwrap_or(0) as u32,
                        outro: c["outro"].as_bool().unwrap_or(false),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let findings = reviewed["findings"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|f| {
                        format!(
                            "{}: {}: {}",
                            f[0].as_str().unwrap_or(""),
                            f[1].as_str().unwrap_or(""),
                            f[2].as_str().unwrap_or("")
                        )
                    })
                    .collect()
            })
            .unwrap_or_else(|| {
                linted["findings"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|f| format!("{}: {}: {}", f[0], f[1], f[2]))
                            .collect()
                    })
                    .unwrap_or_default()
            });
        Ok(Outcome::Finished(Box::new(Finished {
            scenario: approved,
            brief_md: brief["brief_md"].as_str().unwrap_or("").to_owned(),
            clips,
            findings,
        })))
    }
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Drafter => "drafter",
        Role::Reviewer => "reviewer",
        Role::Verifier => "verifier",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use std::collections::VecDeque;
    use std::path::Path;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Mutex;

    use async_trait::async_trait;
    use takeforge_providers::{Caps, ChatResponse, ProviderError, Usage};

    use super::*;

    /// Answers from a script, one reply per call; counts calls.
    struct Fake {
        id: &'static str,
        replies: Mutex<VecDeque<String>>,
        calls: AtomicU32,
    }

    impl Fake {
        fn new(id: &'static str, replies: Vec<Value>) -> Arc<Self> {
            Arc::new(Self {
                id,
                replies: Mutex::new(replies.iter().map(Value::to_string).collect()),
                calls: AtomicU32::new(0),
            })
        }
        fn calls(&self) -> u32 {
            self.calls.load(Ordering::SeqCst)
        }
        fn push(&self, reply: Value) {
            self.replies.lock().unwrap().push_back(reply.to_string());
        }
        fn push_raw(&self, text: &str) {
            self.replies.lock().unwrap().push_back(text.to_owned());
        }
    }

    #[async_trait]
    impl LlmProvider for Fake {
        fn id(&self) -> &str {
            self.id
        }
        fn caps(&self) -> Caps {
            Caps::default()
        }
        async fn complete(&self, _req: ChatRequest) -> Result<ChatResponse, ProviderError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let text = self.replies.lock().unwrap().pop_front().unwrap_or_default();
            Ok(ChatResponse {
                text,
                usage: Usage {
                    input_tokens: 10,
                    output_tokens: 10,
                    ..Usage::default()
                },
                ..ChatResponse::default()
            })
        }
    }

    fn scenario(confirmed: bool) -> Value {
        let prompt =
            "one hand holds a plain glass jar on the counter. The clip ends with the jar upright.";
        json!({
            "topic": "How to open a stuck jar",
            "title": "How to open a stuck jar",
            "title_hashtags": ["#shorts", "#jar"],
            "description": "A calm way to loosen a tight lid without force.",
            "hashtags": ["#shorts", "#howto", "#jar"],
            "thumbnail_hook": ["TAP", "TWIST"],
            "verified_steps": {"method": "Tap and twist", "steps": ["Tap the lid edge", "Twist it open"], "tip": "Dry hands grip better"},
            "visual_bible": {"jar": "a plain clear glass jar with a metal lid", "setting": "a bright kitchen"},
            "casting_confirmed": confirmed,
            "scenes": [
                {"narration": "A jar lid that will not budge is mostly a grip problem, so start there.", "veo_prompt": prompt},
                {"narration": "Tap around the edge of the lid with the back of a spoon handle.", "veo_prompt": prompt},
                {"narration": "Now twist it the usual way and it should come loose in your hand.", "veo_prompt": prompt},
                {"narration": "Dry hands grip far better than wet ones, so wipe them first.", "veo_prompt": prompt}
            ],
            "outro": {"narration": "Hope that helps, like and subscribe for more kitchen basics.", "veo_prompt": prompt}
        })
    }

    struct Rig {
        engine: TextEngine,
        drafter: Arc<Fake>,
        verifier: Arc<Fake>,
        reviewer: Arc<Fake>,
        store: Store,
    }

    async fn rig(project: &str, draft: Vec<Value>, verify: Vec<Value>, review: Vec<Value>) -> Rig {
        let pack = Arc::new(
            Pack::load(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/youtube-short-howto"),
            )
            .unwrap(),
        );
        let store = Store::open_in_memory().await.unwrap();
        let (drafter, verifier, reviewer) = (
            Fake::new("draft", draft),
            Fake::new("verify", verify),
            Fake::new("review", review),
        );
        let mut providers = ProviderSet::default();
        providers.insert(drafter.clone());
        providers.insert(verifier.clone());
        providers.insert(reviewer.clone());
        let base = "[roles.drafter]\nprovider = \"draft\"\n[roles.verifier]\nprovider = \"verify\"\n[roles.reviewer]\nprovider = \"review\"\n";
        let project = Project::from_toml(&format!("{project}\n{base}")).unwrap();
        let engine = TextEngine::new(
            pack,
            store.clone(),
            providers,
            project,
            CacheCaps::default(),
        );
        Rig {
            engine,
            drafter,
            verifier,
            reviewer,
            store,
        }
    }

    fn request(topic: &str) -> RunRequest {
        RunRequest {
            run_id: "r1".into(),
            topic: topic.into(),
            topics: vec![],
        }
    }

    fn ok() -> Value {
        json!({"ok": true, "problems": []})
    }

    #[tokio::test]
    async fn a_run_of_the_text_steps_produces_a_valid_scenario_and_brief() {
        let r = rig(
            "review_policy = \"never\"",
            vec![scenario(true)],
            vec![ok()],
            vec![],
        )
        .await;
        let Outcome::Finished(done) = r
            .engine
            .run(&request("How to open a stuck jar"))
            .await
            .unwrap()
        else {
            panic!("expected a finished run");
        };
        assert!(done.brief_md.contains("## Scene 1 — HOOK"));
        assert!(done.brief_md.contains("OUTRO (like & subscribe)"));
        assert_eq!(done.clips.len(), 5);
        assert!(done.clips[4].outro);
        assert_eq!(
            (r.drafter.calls(), r.verifier.calls(), r.reviewer.calls()),
            (1, 1, 0)
        );
        assert_eq!(r.store.run_get("r1").await.unwrap().unwrap().status, "done");
    }

    #[tokio::test]
    async fn the_run_waits_for_the_cast_then_continues_without_new_model_calls() {
        let r = rig(
            "review_policy = \"never\"",
            vec![scenario(false)],
            vec![ok()],
            vec![],
        )
        .await;
        let Outcome::NeedsCast {
            scenario: s,
            questions,
            problems,
        } = r.engine.run(&request("t")).await.unwrap()
        else {
            panic!("expected the cast question");
        };
        assert!(questions.contains("# Cast questions"));
        assert!(problems[0].contains("not approved"));
        assert_eq!(
            r.store.run_get("r1").await.unwrap().unwrap().status,
            "stopped"
        );
        // Refused while the user has not approved.
        assert!(matches!(
            r.engine.confirm_cast("r1", s.clone()).await,
            Err(EngineError::Cast(_))
        ));
        let mut approved = s;
        approved["casting_confirmed"] = json!(true);
        r.engine.confirm_cast("r1", approved).await.unwrap();
        let Outcome::Finished(done) = r.engine.run(&request("t")).await.unwrap() else {
            panic!("expected a finished run");
        };
        assert_eq!(done.scenario["casting_confirmed"], true);
        assert_eq!((r.drafter.calls(), r.verifier.calls()), (1, 1));
    }

    #[tokio::test]
    async fn a_failed_step_can_be_resumed_and_finished_steps_are_kept() {
        let r = rig(
            "review_policy = \"never\"",
            vec![scenario(true)],
            vec![],
            vec![],
        )
        .await;
        r.verifier.push_raw("Sorry, I cannot do that.");
        let err = r.engine.run(&request("t")).await.unwrap_err();
        assert!(matches!(err, EngineError::Invalid { step: "verify", .. }));
        assert_eq!(
            r.store.run_get("r1").await.unwrap().unwrap().status,
            "failed"
        );
        // The unusable reply was not cached, so the retry asks again; the draft is kept.
        r.verifier.push(ok());
        assert!(matches!(
            r.engine.run(&request("t")).await.unwrap(),
            Outcome::Finished(_)
        ));
        assert_eq!((r.drafter.calls(), r.verifier.calls()), (1, 2));
    }

    #[tokio::test]
    async fn a_problem_the_checker_found_stays_until_the_scenario_changes() {
        let bad = json!({"ok": false, "problems": ["Scene 2 skips the tap."]});
        let r = rig(
            "review_policy = \"never\"",
            vec![scenario(true)],
            vec![bad],
            vec![],
        )
        .await;
        let err = r.engine.run(&request("t")).await.unwrap_err();
        assert!(err.to_string().contains("Scene 2 skips the tap."));
        // Same scenario, same question: the cached verdict answers without a new call.
        assert!(matches!(
            r.engine.run(&request("t")).await.unwrap_err(),
            EngineError::Verification(_)
        ));
        assert_eq!(r.verifier.calls(), 1);
    }

    #[tokio::test]
    async fn a_topic_that_was_already_made_stops_before_any_model_call() {
        let r = rig("", vec![], vec![], vec![]).await;
        let mut req = request("how to OPEN a stuck jar ");
        req.topics = vec![json!({"topic": "How to open a stuck jar", "title": "Stuck jar"})];
        let err = r.engine.run(&req).await.unwrap_err();
        assert!(matches!(err, EngineError::Duplicate(t) if t == "Stuck jar"));
        assert_eq!(r.drafter.calls(), 0);
    }

    #[tokio::test]
    async fn the_steps_are_reported_in_order() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = seen.clone();
        let mut r = rig("", vec![scenario(true)], vec![ok()], vec![]).await;
        r.engine = r
            .engine
            .with_progress(Arc::new(move |s| sink.lock().unwrap().push(s)));
        let _ = r.engine.run(&request("t")).await.unwrap();
        let steps = seen.lock().unwrap().clone();
        assert_eq!(&steps[..4], ["topic_check", "draft", "lint", "review"]);
        assert!(steps.contains(&"verify"));
    }

    #[tokio::test]
    async fn the_reviewer_patch_is_applied_when_the_policy_asks_for_it() {
        let patch = json!({"patches": [{"path": "/title", "value": "How to open a tight jar", "reason": "plainer"}]});
        let r = rig(
            "review_policy = \"always\"",
            vec![scenario(true)],
            vec![ok()],
            vec![patch],
        )
        .await;
        let Outcome::Finished(done) = r.engine.run(&request("t")).await.unwrap() else {
            panic!("expected a finished run");
        };
        assert_eq!(done.scenario["title"], "How to open a tight jar");
        assert_eq!(r.reviewer.calls(), 1);
    }

    #[tokio::test]
    async fn a_patch_that_points_nowhere_is_a_plain_error() {
        let patch =
            json!({"patches": [{"path": "/scenes/9/narration", "value": "x", "reason": "r"}]});
        let r = rig(
            "review_policy = \"always\"",
            vec![scenario(true)],
            vec![ok()],
            vec![patch],
        )
        .await;
        let err = r.engine.run(&request("t")).await.unwrap_err();
        assert!(err.to_string().contains("does not point to a text"));
    }

    #[tokio::test]
    async fn an_answer_that_breaks_the_scenario_rules_is_rejected() {
        let mut s = scenario(true);
        s["scenes"][1]["narration"] = json!("Please subscribe to my channel.");
        let r = rig("review_policy = \"never\"", vec![s], vec![ok()], vec![]).await;
        let err = r.engine.run(&request("t")).await.unwrap_err();
        assert!(matches!(&err, EngineError::Invalid { step: "draft", .. }));
        assert!(err.to_string().contains("scene 2 has a call to action"));
    }

    #[tokio::test]
    async fn the_run_budget_stops_the_run_with_a_plain_message() {
        let r = rig(
            "review_policy = \"never\"\n[budget]\ntokens_per_run = 5",
            vec![scenario(true)],
            vec![ok()],
            vec![],
        )
        .await;
        let err = r.engine.run(&request("t")).await.unwrap_err();
        assert!(err.to_string().contains("token budget (5 tokens)"));
        assert_eq!(r.verifier.calls(), 0);
    }
}
