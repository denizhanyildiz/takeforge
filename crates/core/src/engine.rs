//! The native text pipeline (TF-00064, ADR-0011): topic check → draft → lint → review → verify,
//! for one run. Problems the check finds go back to the writer once, then it checks again. It ends
//! with a scenario whose cast the user still has to approve.
//!
//! **Owns:** step order, role routing to providers, what each step stores, and resuming a failed
//! run.
//! **Never:** knows a provider's wire format, writes a rule's wording (rules, schemas and lint
//! come from the [`Pack`]), calls a model outside [`Metered`] (so every call is cached,
//! budgeted and ledgered), or approves a cast: only the user does that, so a
//! `casting_confirmed` the model wrote is dropped.
//! **Invariant:** a run resumes at the first step without a stored output for the same inputs.
//! A changed topic, pack, route or earlier output changes the inputs and so re-runs the step.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use takeforge_packs::{topics, Pack, Severity};
use takeforge_providers::{
    schema::validate_schema, ChatRequest, LlmProvider, Message, Role as ChatRole, SystemBlock,
};
use takeforge_store::{CacheCaps, RunRecord, StepRecord, Store, StoreError};
use thiserror::Error;

use crate::metered::{Metered, StepError};
use crate::project::{Project, ReviewPolicy, Role};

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
    #[error("The model's answer could not be used, so nothing was saved. Write it again. What was wrong: {}", .problems.join("; "))]
    Invalid {
        /// Step id.
        step: &'static str,
        /// What is wrong.
        problems: Vec<String>,
    },
    /// The accuracy check found problems, also after the writer corrected its scenario once.
    #[error("The facts are still not right after one correction, so nothing was saved. Write it again for a new version. What the check found: {}", .0.join(" "))]
    Verification(Vec<String>),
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
    /// Folder name of the video the run is for (the ledger counts per video).
    pub job: String,
    /// The topic.
    pub topic: String,
    /// The log of topics already made (see `takeforge_packs::topics`).
    pub topics: Vec<Value>,
    /// Starting over: ask for new texts, also where a stopped run left a reply.
    pub fresh: bool,
}

/// What a run gives: the checked scenario (cast not approved) and the reviewer's edits in it.
#[derive(Debug, Clone)]
pub struct Written {
    /// The scenario, with the reviewer's edits applied.
    pub scenario: Value,
    /// One object per edit that changed a text: `{path, before, after, reason}`, `path` being a
    /// JSON pointer into the scenario. Empty when the reviewer did not run or changed nothing.
    pub edits: Vec<Value>,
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

/// Put every field that `new` leaves out back from `old`, also inside scenes when their number is
/// the same (with another number, a scene's place no longer says which one it was).
fn fill_missing(new: &mut Value, old: &Value) {
    match (new, old) {
        (Value::Object(new), Value::Object(old)) => {
            for (field, value) in old {
                fill_missing(new.entry(field.as_str()).or_insert(Value::Null), value);
            }
        }
        (Value::Array(new), Value::Array(old)) if new.len() == old.len() => {
            for (n, o) in new.iter_mut().zip(old) {
                fill_missing(n, o);
            }
        }
        (new @ Value::Null, old) => *new = old.clone(),
        _ => {}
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

    /// Run (or resume) the text steps. The scenario is not approved: the user approves its cast
    /// next (the Cast screen), and may drop any of the reviewer's edits.
    pub async fn run(&self, req: &RunRequest) -> Result<Written, EngineError> {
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
            Ok(_) => "done",
            // Its stored draft is the wrong one: going on with it would only fail again.
            Err(EngineError::Verification(_)) => "rejected",
            Err(_) => "failed",
        };
        self.store.run_finish(&req.run_id, status).await?;
        result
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
            // A check's problems as they are: the user's message is about the end of the run.
            Err(EngineError::Verification(p)) => (None, "failed", Some(p.join(" "))),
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
        let read = |text: &str| -> Result<Value, String> {
            let value: Value = serde_json::from_str(fence_free(text))
                .map_err(|e| format!("the reply is not valid JSON ({e})"))?;
            validate_schema(schema, &value)?;
            Ok(value)
        };
        let fits = |text: &str| read(text).is_ok();
        let reply = metered
            .run_step(provider, step, max_tokens, request.clone(), &fits)
            .await?;
        let problem = match read(&reply.text) {
            Ok(value) => return Ok(value),
            Err(problem) => problem,
        };
        // One stray quote would throw a whole draft away: ask once more, saying what was wrong.
        let mut again = request;
        if let Some(message) = again.messages.last_mut() {
            message.content.push_str(&format!(
                "\n\nYour last reply could not be used: {problem}. Reply with the complete JSON \
                 only, and escape every double quote inside a text."
            ));
        }
        let reply = metered
            .run_step(provider, step, max_tokens, again, &fits)
            .await?;
        read(&reply.text).map_err(|problem| EngineError::Invalid {
            step,
            problems: vec![problem],
        })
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

    /// Provider and model of `role`, as part of a step's inputs.
    fn route_input(&self, role: Role) -> Value {
        self.project
            .route(role)
            .map(|r| json!([r.provider, r.model]))
            .unwrap_or(Value::Null)
    }

    /// Ask the checker about the facts in `scenario`; its problems are the error.
    async fn verify(
        &self,
        run_id: &str,
        saved: &[StepRecord],
        metered: &Metered,
        step: &'static str,
        scenario: &Value,
    ) -> Result<(), EngineError> {
        let pack = &self.pack;
        let input = json!({"scenario": scenario, "pack": pack.cache_version(),
            "route": self.route_input(Role::Verifier)});
        self.step(run_id, saved, step, &input, async {
            let verdict = self
                .ask(
                    metered,
                    Ask {
                        role: Role::Verifier,
                        step,
                        system: vec![pack.verify_prompt().to_owned()],
                        user: scenario.to_string(),
                        schema: &pack.verify_schema,
                        max_tokens: pack.limits.verify,
                    },
                )
                .await?;
            if verdict["ok"] == true {
                return Ok(verdict);
            }
            let mut problems: Vec<String> = verdict["problems"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| p.as_str().map(str::to_owned))
                .collect();
            if problems.is_empty() {
                problems.push("The checker did not say what is wrong.".into());
            }
            Err(EngineError::Verification(problems))
        })
        .await?;
        Ok(())
    }

    /// Have the writer correct the `problems` the checker found; gives the corrected scenario,
    /// checked against the pack's rules and cleaned of hype like a first draft.
    async fn repair(
        &self,
        run_id: &str,
        saved: &[StepRecord],
        metered: &Metered,
        topic: &str,
        scenario: &Value,
        problems: &[String],
    ) -> Result<Value, EngineError> {
        let pack = &self.pack;
        let input = json!({"scenario": scenario, "problems": problems, "pack": pack.cache_version(),
            "route": self.route_input(Role::Drafter)});
        self.step(run_id, saved, "repair", &input, async {
            let mut fixed = self
                .ask(
                    metered,
                    Ask {
                        role: Role::Drafter,
                        step: "repair",
                        system: vec![
                            pack.scenario_prompt().to_owned(),
                            pack.veo_prompt_guide().to_owned(),
                            pack.repair_prompt().to_owned(),
                        ],
                        user: json!({"topic": topic, "scenario": scenario, "problems": problems})
                            .to_string(),
                        schema: &pack.scenario_schema,
                        max_tokens: pack.limits.draft,
                    },
                )
                .await?;
            // The schema asks only for the scenes' narration, and a model may send back just what
            // it changed.
            fill_missing(&mut fixed, scenario);
            let bare = |s: &Value| {
                let scenes = s["scenes"].as_array();
                scenes.is_some_and(|l| l.iter().any(|x| x["veo_prompt"].is_null()))
            };
            if bare(&fixed) && !bare(scenario) {
                return Err(EngineError::Invalid {
                    step: "repair",
                    problems: vec!["a corrected scene has no video prompt".into()],
                });
            }
            pack.validate_scenario(&fixed)
                .map_err(|problems| EngineError::Invalid {
                    step: "repair",
                    problems,
                })?;
            Ok(self.lint(&fixed)["scenario"].take())
        })
        .await
    }

    async fn steps(&self, req: &RunRequest) -> Result<Written, EngineError> {
        let metered = Metered::open(
            self.store.clone(),
            req.run_id.as_str(),
            self.pack.cache_version(),
            self.caps,
            self.project.tokens_per_run(),
            self.project.pricing(),
        )
        .await?
        .for_job(req.job.as_str())
        .asking_again(req.fresh);
        let result = self.text_steps(req, &metered).await;
        match &result {
            // The run has its answer: writing again must ask the models again.
            Ok(_) | Err(EngineError::Verification(_)) => metered.forget_all().await,
            Err(EngineError::Invalid { .. }) => metered.forget_last().await,
            // A network error, a budget or a cost limit: what was paid for is kept for the retry.
            Err(_) => {}
        }
        result
    }

    async fn text_steps(
        &self,
        req: &RunRequest,
        metered: &Metered,
    ) -> Result<Written, EngineError> {
        let id = req.run_id.as_str();
        let saved = self.store.steps(id).await?;
        let pack = &self.pack;
        let version = pack.cache_version();
        let route = |role| self.route_input(role);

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
                        metered,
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
                        metered,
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
                let mut edits = Vec::new();
                for p in &patches {
                    let (path, value) = (p["path"].as_str().unwrap_or(""), p["value"].clone());
                    match scenario.pointer_mut(path) {
                        Some(slot) if slot.is_string() => {
                            // One edit per text: a second patch of the same path keeps the first
                            // one's `before`, so a drop restores the writer's line.
                            let reason = p["reason"].as_str().unwrap_or_default();
                            match edits.iter_mut().find(|e: &&mut Value| e["path"] == path) {
                                Some(edit) => {
                                    let joined = format!(
                                        "{} {reason}",
                                        edit["reason"].as_str().unwrap_or_default()
                                    );
                                    edit["reason"] = json!(joined.trim());
                                }
                                None => edits.push(json!({"path": path, "before": slot.clone(),
                                    "reason": reason})),
                            }
                            *slot = value;
                        }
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
                // `after` is the text as saved: lint rewrites some words (hype), and a drop only
                // works while the saved text equals `after`. Edits that end where they began go.
                for edit in &mut edits {
                    let path = edit["path"].as_str().unwrap_or_default().to_owned();
                    edit["after"] = out["scenario"]
                        .pointer(&path)
                        .cloned()
                        .unwrap_or(Value::Null);
                }
                edits.retain(|e| e["before"] != e["after"]);
                out["patches_applied"] = json!(patches.len());
                out["edits"] = json!(edits);
                Ok(out)
            })
            .await?;
        let scenario = reviewed["scenario"].clone();
        let edits = reviewed["edits"].as_array().cloned().unwrap_or_default();

        // 5. verify (model); 6. repair (model) and verify again, once, when it found problems
        let checked = self.verify(id, &saved, metered, "verify", &scenario).await;
        let (scenario, edits) = match checked {
            Ok(()) => (scenario, edits),
            Err(EngineError::Verification(problems)) => {
                let fixed = self
                    .repair(id, &saved, metered, &req.topic, &scenario, &problems)
                    .await?;
                self.verify(id, &saved, metered, "verify_again", &fixed)
                    .await?;
                // An edit whose text the correction changed can no longer be dropped.
                let mut edits = edits;
                edits.retain(|e| fixed.pointer(e["path"].as_str().unwrap_or("")) == e.get("after"));
                (fixed, edits)
            }
            Err(e) => return Err(e),
        };

        // The cast is the user's to approve, never the model's.
        let mut scenario = scenario;
        if let Some(fields) = scenario.as_object_mut() {
            fields.shift_remove("casting_confirmed");
        }
        Ok(Written { scenario, edits })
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
        asked: Mutex<Vec<String>>,
    }

    impl Fake {
        fn new(id: &'static str, replies: Vec<Value>) -> Arc<Self> {
            Arc::new(Self {
                id,
                replies: Mutex::new(replies.iter().map(Value::to_string).collect()),
                calls: AtomicU32::new(0),
                asked: Mutex::default(),
            })
        }
        fn calls(&self) -> u32 {
            self.calls.load(Ordering::SeqCst)
        }
        /// The user message of every call.
        fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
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
        async fn complete(&self, req: ChatRequest) -> Result<ChatResponse, ProviderError> {
            let text = req.messages.last().map(|m| m.content.clone());
            self.asked.lock().unwrap().push(text.unwrap_or_default());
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
            job: "v1".into(),
            topic: topic.into(),
            topics: vec![],
            fresh: false,
        }
    }

    fn ok() -> Value {
        json!({"ok": true, "problems": []})
    }

    #[tokio::test]
    async fn a_run_of_the_text_steps_produces_a_checked_scenario() {
        let r = rig(
            "review_policy = \"never\"",
            vec![scenario(false)],
            vec![ok()],
            vec![],
        )
        .await;
        let done = r
            .engine
            .run(&request("How to open a stuck jar"))
            .await
            .unwrap()
            .scenario;
        assert_eq!(done["title"], "How to open a stuck jar");
        assert_eq!(done["scenes"].as_array().map(Vec::len), Some(4));
        assert_eq!(
            (r.drafter.calls(), r.verifier.calls(), r.reviewer.calls()),
            (1, 1, 0)
        );
        assert_eq!(r.store.run_get("r1").await.unwrap().unwrap().status, "done");
    }

    #[tokio::test]
    async fn a_cast_approval_the_model_wrote_is_dropped() {
        let r = rig(
            "review_policy = \"never\"",
            vec![scenario(true)],
            vec![ok()],
            vec![],
        )
        .await;
        let done = r.engine.run(&request("t")).await.unwrap().scenario;
        assert!(done.get("casting_confirmed").is_none());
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
        r.verifier.push_raw("Sorry, I still cannot do that.");
        let err = r.engine.run(&request("t")).await.unwrap_err();
        assert!(matches!(err, EngineError::Invalid { step: "verify", .. }));
        assert_eq!(
            r.store.run_get("r1").await.unwrap().unwrap().status,
            "failed"
        );
        // The unusable replies were not cached, so the retry asks again; the draft is kept.
        r.verifier.push(ok());
        assert!(r.engine.run(&request("t")).await.is_ok());
        assert_eq!((r.drafter.calls(), r.verifier.calls()), (1, 3));
    }

    #[tokio::test]
    async fn a_reply_that_cannot_be_read_is_asked_for_once_more() {
        let r = rig("review_policy = \"never\"", vec![], vec![ok()], vec![]).await;
        r.drafter
            .push_raw(r#"{"topic": "How a "smart" jar opens"}"#);
        r.drafter.push(scenario(true));
        r.engine.run(&request("t")).await.unwrap();
        let asked = r.drafter.asked();
        assert_eq!(asked.len(), 2);
        assert!(!asked[0].contains("could not be used"));
        assert!(asked[1].contains("not valid JSON"));
    }

    #[tokio::test]
    async fn starting_over_after_a_failed_run_asks_for_a_new_draft() {
        let r = rig(
            "review_policy = \"never\"",
            vec![scenario(true)],
            vec![],
            vec![],
        )
        .await;
        r.verifier.push_raw("Sorry, I cannot do that.");
        assert!(r.engine.run(&request("t")).await.is_err());
        let mut second = scenario(true);
        second["title"] = json!("How to open a tight jar");
        r.drafter.push(second);
        r.verifier.push(ok());
        let again = RunRequest {
            fresh: true,
            ..retry("r2")
        };
        let done = r.engine.run(&again).await.unwrap().scenario;
        assert_eq!(done["title"], "How to open a tight jar");
        assert_eq!(r.drafter.calls(), 2);
    }

    fn problem(text: &str) -> Value {
        json!({"ok": false, "problems": [text]})
    }

    fn retry(run_id: &str) -> RunRequest {
        RunRequest {
            run_id: run_id.into(),
            ..request("t")
        }
    }

    #[tokio::test]
    async fn problems_the_checker_found_go_back_to_the_writer_once() {
        let mut fixed = scenario(true);
        fixed["scenes"][1]["narration"] =
            json!("Tap around the edge of the lid with a metal spoon handle, gently.");
        // One edit of the line that is corrected, one of a line that is not.
        let patch = json!({"patches": [
            {"path": "/scenes/1/narration", "value": "Tap around the rim of the lid with the back of a spoon.", "reason": "a"},
            {"path": "/scenes/3/narration", "value": "Dry hands grip better than wet ones, so wipe them first.", "reason": "b"}
        ]});
        fixed["scenes"][3]["narration"] = patch["patches"][1]["value"].clone();
        let r = rig(
            "review_policy = \"always\"",
            vec![scenario(true), fixed.clone()],
            vec![problem("Scene 2 names no metal."), ok()],
            vec![patch],
        )
        .await;
        let done = r.engine.run(&request("t")).await.unwrap();
        assert_eq!(
            done.scenario["scenes"][1]["narration"],
            fixed["scenes"][1]["narration"]
        );
        assert!(done.scenario.get("casting_confirmed").is_none());
        assert_eq!((r.drafter.calls(), r.verifier.calls()), (2, 2));
        assert_eq!(done.edits.len(), 1, "{:?}", done.edits);
        assert_eq!(done.edits[0]["path"], "/scenes/3/narration");
        let asked = r.drafter.asked();
        assert!(asked[1].contains("Scene 2 names no metal."));
        assert!(asked[1].contains("Tap around the rim"));
    }

    #[tokio::test]
    async fn a_scenario_that_stays_wrong_fails_and_the_next_try_asks_the_models_again() {
        let mut second = scenario(true);
        second["title"] = json!("How to open a tight jar");
        let r = rig(
            "review_policy = \"never\"",
            vec![scenario(true), second],
            vec![problem("First."), problem("Scene 2 skips the tap.")],
            vec![],
        )
        .await;
        let err = r.engine.run(&request("t")).await.unwrap_err();
        assert!(matches!(&err, EngineError::Verification(p) if p == &["Scene 2 skips the tap."]));
        assert!(err.to_string().contains("nothing was saved"));
        assert_eq!(
            r.store.run_get("r1").await.unwrap().unwrap().status,
            "rejected"
        );
        // The app gives every press of the button its own run id.
        r.drafter.push(scenario(true));
        r.verifier.push(ok());
        assert!(r.engine.run(&retry("r2")).await.is_ok());
        assert_eq!((r.drafter.calls(), r.verifier.calls()), (3, 3));
        // Also after a good one: "Write it again" is a new text.
        r.drafter.push(scenario(true));
        r.verifier.push(ok());
        assert!(r.engine.run(&retry("r3")).await.is_ok());
        assert_eq!((r.drafter.calls(), r.verifier.calls()), (4, 4));
    }

    #[tokio::test]
    async fn a_correction_that_leaves_fields_out_keeps_the_old_ones() {
        let r = rig(
            "review_policy = \"never\"",
            vec![
                scenario(true),
                json!({"title": "How to open a tight jar", "scenes": scenario(true)["scenes"]}),
            ],
            vec![problem("The title is wrong."), ok()],
            vec![],
        )
        .await;
        let done = r.engine.run(&request("t")).await.unwrap().scenario;
        assert_eq!(done["title"], "How to open a tight jar");
        for field in ["description", "outro", "verified_steps", "visual_bible"] {
            assert_eq!(done[field], scenario(true)[field], "{field}");
        }
    }

    #[tokio::test]
    async fn a_corrected_scene_never_loses_its_video_prompt() {
        let line = |n: &Value| json!({"narration": n["narration"]});
        let all = scenario(true);
        let scenes = all["scenes"].as_array().unwrap();
        let mut same: Vec<Value> = scenes.iter().map(line).collect();
        same[1]["narration"] = json!("Tap around the edge of the lid with a metal spoon handle.");
        let run = |reply: Vec<Value>| async move {
            let r = rig(
                "review_policy = \"never\"",
                vec![scenario(true), json!({"scenes": reply})],
                vec![problem("Scene 2 names no metal."), ok()],
                vec![],
            )
            .await;
            r.engine.run(&request("t")).await
        };
        let done = run(same.clone()).await.unwrap().scenario;
        assert_eq!(done["scenes"][1]["narration"], same[1]["narration"]);
        for (scene, before) in done["scenes"].as_array().unwrap().iter().zip(scenes) {
            assert_eq!(scene["veo_prompt"], before["veo_prompt"]);
        }
        // One scene fewer: nobody can tell which prompt belongs where.
        same.pop();
        let err = run(same).await.unwrap_err();
        assert!(err.to_string().contains("no video prompt"), "{err}");
        // A real correction may add or drop a scene.
        assert!(run(scenes[..3].to_vec()).await.is_ok());
    }

    #[tokio::test]
    async fn a_draft_that_breaks_the_rules_is_not_used_again() {
        let mut bad = scenario(true);
        bad["scenes"][1]["narration"] = json!("Please subscribe to my channel.");
        let r = rig("review_policy = \"never\"", vec![bad], vec![], vec![]).await;
        assert!(r.engine.run(&request("t")).await.is_err());
        r.drafter.push(scenario(true));
        r.verifier.push(ok());
        assert!(r.engine.run(&retry("r2")).await.is_ok());
    }

    #[tokio::test]
    async fn a_good_draft_is_kept_when_the_checker_gave_no_usable_answer() {
        let r = rig(
            "review_policy = \"never\"",
            vec![scenario(true)],
            vec![],
            vec![],
        )
        .await;
        r.verifier.push_raw("Sorry, I cannot do that.");
        assert!(r.engine.run(&request("t")).await.is_err());
        r.verifier.push(ok());
        assert!(r.engine.run(&retry("r2")).await.is_ok());
        assert_eq!(r.drafter.calls(), 1);
    }

    #[tokio::test]
    async fn a_no_without_a_reason_is_still_a_no() {
        let no = json!({"ok": false, "problems": []});
        let r = rig(
            "review_policy = \"never\"",
            vec![scenario(true), scenario(true)],
            vec![no.clone(), no],
            vec![],
        )
        .await;
        let err = r.engine.run(&request("t")).await.unwrap_err();
        assert!(err.to_string().contains("did not say what is wrong"));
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
        let done = r.engine.run(&request("t")).await.unwrap();
        assert_eq!(done.scenario["title"], "How to open a tight jar");
        assert_eq!(
            done.edits,
            [
                json!({"path": "/title", "before": "How to open a stuck jar",
                "after": "How to open a tight jar", "reason": "plainer"})
            ]
        );
        assert_eq!(r.reviewer.calls(), 1);
    }

    #[tokio::test]
    async fn an_edit_shows_the_text_as_saved_once_per_line() {
        // Lint turns "easy" into "simple"; the second patch of the title must not hide the first
        // one's starting text, and an edit back to the start is no edit.
        let patch = json!({"patches": [
            {"path": "/title", "value": "How to open a jar", "reason": "shorter"},
            {"path": "/title", "value": "How to open a jar the easy way", "reason": "warmer"},
            {"path": "/description", "value": "x", "reason": "a"},
            {"path": "/description", "value": "A calm way to loosen a tight lid without force.", "reason": "b"}
        ]});
        let r = rig(
            "review_policy = \"always\"",
            vec![scenario(false)],
            vec![ok()],
            vec![patch],
        )
        .await;
        let done = r.engine.run(&request("t")).await.unwrap();
        assert_eq!(done.scenario["title"], "How to open a jar the simple way");
        assert_eq!(
            done.edits,
            [
                json!({"path": "/title", "before": "How to open a stuck jar",
                "after": "How to open a jar the simple way", "reason": "shorter warmer"})
            ]
        );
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
