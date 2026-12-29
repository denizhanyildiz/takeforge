//! The cached, budgeted provider layer (TF-00059; ARCHITECTURE §6 rules 7 and 8).
//!
//! **Owns:** one step's trip to a provider: cache lookup, per-step output cap, run budget and cost
//! limit checks, the call, the ledger row (with its cost when the user entered the model's
//! price), and storing the reply for next time.
//! **Never:** picks a provider or model (the caller does), retries (adapters do), or shows
//! messages (the UI turns [`StepError`] into text).
//! **Invariants:** a cache hit costs 0 tokens and is not charged to the budget; a reply that was
//! paid for is cached and ledgered even when it pushes the run over budget, so resuming with a
//! bigger budget is free; a model without a price has an unknown cost (`None` in the ledger) and
//! is not held to the cost limit; replies with tool calls are never cached (tools have side effects);
//! a reply the caller calls unusable is never cached (ADR-0011 §2) but is still ledgered. The cache
//! is there to resume a stopped run: once a run has its answer, the caller forgets its replies
//! ([`Metered::forget_all`]), or writing again would give the same text for as long as they are kept.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use sha2::{Digest, Sha256};
use takeforge_providers::{ChatRequest, ChatResponse, LlmProvider, ProviderError, Usage};
use takeforge_store::{CacheCaps, CacheEntry, LedgerRow, Store, StoreError};
use thiserror::Error;

use crate::budget::{BudgetExceeded, TokenBudget};
use crate::project::Pricing;

/// Why a step did not produce a reply.
#[derive(Debug, Error)]
pub enum StepError {
    /// The run used up its token budget; nothing more was sent.
    #[error(
        "This run reached its token budget ({} tokens) and was stopped. Raise the budget to continue; finished steps are kept.",
        .0.limit
    )]
    Budget(BudgetExceeded),
    /// The run reached the cost limit the user set; nothing more was sent.
    #[error(
        "This run reached its cost limit (${:.2}) and was stopped. Raise the limit in Settings → Models to continue; finished steps are kept.",
        *.0 as f64 / 1_000_000.0
    )]
    CostCap(u64),
    /// The provider failed.
    #[error(transparent)]
    Provider(#[from] ProviderError),
    /// The ledger could not be written.
    #[error("could not record token use: {0}")]
    Store(#[from] StoreError),
}

/// One run's gateway to a provider.
pub struct Metered {
    store: Store,
    run_id: String,
    /// Folder name of the video, for the ledger; empty when not told ([`Metered::for_job`]).
    job: String,
    pack_version: String,
    caps: CacheCaps,
    limit: u64,
    budget: Mutex<TokenBudget>,
    pricing: Pricing,
    /// Known cost of the run so far, in millionths of a US dollar.
    cost: Mutex<u64>,
    /// Cache keys of the replies this run asked for, oldest first.
    keys: Mutex<Vec<String>>,
    /// Ask again also where a reply is kept ([`Metered::asking_again`]).
    fresh: bool,
}

impl Metered {
    /// A gateway for `run_id`. `pack_version` is part of every cache key, so a changed pack never
    /// reuses an old reply. Tokens and known cost the run already spent (a resumed run) count
    /// against the budget and the cost limit.
    pub async fn open(
        store: Store,
        run_id: impl Into<String>,
        pack_version: impl Into<String>,
        caps: CacheCaps,
        token_limit: u64,
        pricing: Pricing,
    ) -> Result<Self, StoreError> {
        let run_id = run_id.into();
        let t = store.ledger_totals(&run_id).await?;
        let spent = t.input_tokens + t.cached_input_tokens + t.output_tokens;
        Ok(Self {
            store,
            run_id,
            job: String::new(),
            pack_version: pack_version.into(),
            caps,
            limit: token_limit,
            budget: Mutex::new(TokenBudget::with_spent(token_limit, spent)),
            pricing,
            cost: Mutex::new(t.cost_micro_usd),
            keys: Mutex::new(Vec::new()),
            fresh: false,
        })
    }

    /// Write the calls to the ledger as calls for the video `job`.
    #[must_use]
    pub fn for_job(mut self, job: impl Into<String>) -> Self {
        self.job = job.into();
        self
    }

    /// With `fresh`, ask the models even for what a stopped run already asked; the new replies take
    /// the place of the kept ones.
    #[must_use]
    pub fn asking_again(mut self, fresh: bool) -> Self {
        self.fresh = fresh;
        self
    }

    /// Drop every cached reply this run used, so the next run asks the models again.
    pub async fn forget_all(&self) {
        let keys = self.keys.lock().map_or_else(|_| Vec::new(), |k| k.clone());
        for key in keys {
            // Best effort: a reply that stays only means the next run may reuse it.
            let _ = self.store.cache_remove(&key).await;
        }
    }

    /// Drop the newest reply only: it broke a rule, but the ones before it can still be used.
    pub async fn forget_last(&self) {
        let key = self.keys.lock().ok().and_then(|k| k.last().cloned());
        if let Some(key) = key {
            let _ = self.store.cache_remove(&key).await;
        }
    }

    /// Tokens spent by this run so far.
    pub fn spent(&self) -> u64 {
        self.budget.lock().map_or(0, |b| b.spent())
    }

    /// Known cost of this run so far, in millionths of a US dollar.
    pub fn cost(&self) -> u64 {
        self.cost.lock().map_or(0, |c| *c)
    }

    /// The cost limit, when the run has reached it.
    fn over_cost(&self) -> Option<u64> {
        // A poisoned lock counts as spent: never send more when the total is unknown.
        let spent = self.cost.lock().map_or(u64::MAX, |c| *c);
        self.pricing.cap.filter(|cap| spent >= *cap)
    }

    /// Run one step. `max_tokens` is this step's own output cap; it lowers, never raises,
    /// `req.max_output_tokens`. `usable` says whether a reply's text is fit to keep for next time.
    pub async fn run_step(
        &self,
        provider: &Arc<dyn LlmProvider>,
        step_id: &str,
        max_tokens: u32,
        mut req: ChatRequest,
        usable: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<ChatResponse, StepError> {
        req.max_output_tokens = req.max_output_tokens.min(max_tokens);
        let key = self.cache_key(provider.id(), &req);
        let cacheable = req.tools.is_empty();
        let price = self.pricing.price(provider.id(), &req.model).cloned();

        if cacheable {
            if let Ok(mut keys) = self.keys.lock() {
                keys.push(key.clone());
            }
            // A broken cache must not stop a run: a failed read is a miss.
            let kept = match self.fresh {
                true => None,
                false => self.store.cache_get(&key).await.ok().flatten(),
            };
            if let Some(hit) = kept {
                if let Ok(reply) = serde_json::from_str::<ChatResponse>(&hit.response) {
                    let free = price.as_ref().map(|_| 0);
                    self.ledger(
                        provider.id(),
                        step_id,
                        &req.model,
                        Usage::default(),
                        free,
                        None,
                    )
                    .await?;
                    return Ok(ChatResponse {
                        usage: Usage::default(),
                        ..reply
                    });
                }
            }
        }

        let before = self.budget.lock().map_or(0, |b| b.remaining());
        if before == 0 {
            return Err(StepError::Budget(BudgetExceeded {
                limit: self.limit,
                attempted: self.spent(),
            }));
        }
        if let Some(cap) = self.over_cost() {
            return Err(StepError::CostCap(cap));
        }

        let model = req.model.clone();
        let started = Instant::now();
        let reply = provider.complete(req).await?;
        let took = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
        let cost = price.as_ref().map(|p| p.cost(&reply.usage));
        self.ledger(
            provider.id(),
            step_id,
            &model,
            reply.usage,
            cost,
            Some(took),
        )
        .await?;
        if cacheable && reply.tool_calls.is_empty() && usable(&reply.text) {
            let entry = CacheEntry {
                step_id: step_id.to_owned(),
                model: model.clone(),
                response: serde_json::to_string(&reply).unwrap_or_default(),
                tokens_in: reply.usage.input_tokens,
                tokens_out: reply.usage.output_tokens,
            };
            // Best effort: the reply is paid for and returned even if the disk refuses it.
            let _ = self.store.cache_put(&key, entry, self.caps).await;
        }
        let charged = self
            .budget
            .lock()
            .map_or(Ok(()), |mut b| b.charge(reply.usage));
        charged.map_err(StepError::Budget)?;
        if let (Some(cost), Ok(mut spent)) = (cost, self.cost.lock()) {
            *spent = spent.saturating_add(cost);
        }
        if let Some(cap) = self.over_cost() {
            return Err(StepError::CostCap(cap));
        }
        Ok(reply)
    }

    async fn ledger(
        &self,
        provider: &str,
        step_id: &str,
        model: &str,
        usage: Usage,
        cost_micro_usd: Option<u64>,
        // `None`: answered from the cache.
        took_ms: Option<u32>,
    ) -> Result<(), StoreError> {
        self.store
            .ledger_record(LedgerRow {
                run_id: self.run_id.clone(),
                job: self.job.clone(),
                step_id: step_id.to_owned(),
                provider: provider.to_owned(),
                model: model.to_owned(),
                input_tokens: usage.input_tokens,
                cached_input_tokens: usage.cached_input_tokens,
                output_tokens: usage.output_tokens,
                cost_micro_usd,
                cache_hit: took_ms.is_none(),
                duration_ms: took_ms,
            })
            .await
    }

    /// SHA-256 over everything that can change the reply: provider, model, pack version, the
    /// whole request (system, messages, schema, output cap).
    fn cache_key(&self, provider: &str, req: &ChatRequest) -> String {
        let mut h = Sha256::new();
        h.update(provider.as_bytes());
        h.update([0]);
        h.update(self.pack_version.as_bytes());
        h.update([0]);
        h.update(serde_json::to_vec(req).unwrap_or_default());
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use async_trait::async_trait;
    use takeforge_providers::{Caps, Message, Role};

    use super::*;

    /// Always answers "ok" with 100 input + 50 output tokens; counts calls and last cap.
    struct Fake {
        calls: AtomicU32,
        last_cap: AtomicU32,
    }

    #[async_trait]
    impl LlmProvider for Fake {
        fn id(&self) -> &str {
            "fake"
        }
        fn caps(&self) -> Caps {
            Caps::default()
        }
        async fn complete(&self, req: ChatRequest) -> Result<ChatResponse, ProviderError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.last_cap.store(req.max_output_tokens, Ordering::SeqCst);
            Ok(ChatResponse {
                text: "ok".into(),
                usage: Usage {
                    input_tokens: 100,
                    output_tokens: 50,
                    ..Usage::default()
                },
                ..ChatResponse::default()
            })
        }
    }

    fn req(topic: &str) -> ChatRequest {
        ChatRequest {
            model: "m".into(),
            messages: vec![Message {
                role: Role::User,
                content: topic.into(),
            }],
            max_output_tokens: 1000,
            ..ChatRequest::default()
        }
    }

    async fn gateway(pack: &str, limit: u64, store: Store, _fake: Arc<Fake>) -> Metered {
        priced(pack, limit, store, Pricing::default()).await
    }

    async fn priced(pack: &str, limit: u64, store: Store, pricing: Pricing) -> Metered {
        Metered::open(store, "run1", pack, CacheCaps::default(), limit, pricing)
            .await
            .unwrap()
    }

    /// $1 per million input tokens and $2 per million output tokens for the fake model `m`: one
    /// call (100 in, 50 out) costs 200 millionths.
    fn pricing(cap: Option<u64>) -> Pricing {
        Pricing {
            cap,
            prices: vec![crate::project::Price {
                provider: "fake".into(),
                model: "m".into(),
                input: 1_000_000,
                output: 2_000_000,
            }],
        }
    }

    fn prov(f: &Arc<Fake>) -> Arc<dyn LlmProvider> {
        f.clone()
    }

    fn fake() -> Arc<Fake> {
        Arc::new(Fake {
            calls: AtomicU32::new(0),
            last_cap: AtomicU32::new(0),
        })
    }

    #[tokio::test]
    async fn repeated_step_is_a_cache_hit_that_costs_nothing() {
        let store = Store::open_in_memory().await.unwrap();
        let f = fake();
        let g = gateway("v1", 10_000, store.clone(), f.clone()).await;
        let first = g
            .run_step(&prov(&f), "draft", 400, req("a"), &|_| true)
            .await
            .unwrap();
        let second = g
            .run_step(&prov(&f), "draft", 400, req("a"), &|_| true)
            .await
            .unwrap();
        assert_eq!(first.text, second.text);
        assert_eq!(f.calls.load(Ordering::SeqCst), 1);
        assert_eq!(f.last_cap.load(Ordering::SeqCst), 400);
        assert_eq!(second.usage.total(), 0);
        assert_eq!(g.spent(), 150);
        let t = store.ledger_totals("run1").await.unwrap();
        assert_eq!((t.output_tokens, t.cache_hits), (50, 1));
    }

    #[tokio::test]
    async fn changed_pack_version_or_input_misses() {
        let store = Store::open_in_memory().await.unwrap();
        let f = fake();
        let a = gateway("v1", 10_000, store.clone(), f.clone()).await;
        a.run_step(&prov(&f), "s", 400, req("a"), &|_| true)
            .await
            .unwrap();
        a.run_step(&prov(&f), "s", 400, req("b"), &|_| true)
            .await
            .unwrap();
        gateway("v2", 10_000, store, f.clone())
            .await
            .run_step(&prov(&f), "s", 400, req("a"), &|_| true)
            .await
            .unwrap();
        assert_eq!(f.calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn over_budget_stops_with_a_plain_message_and_sends_nothing_more() {
        let store = Store::open_in_memory().await.unwrap();
        let f = fake();
        let g = gateway("v1", 100, store.clone(), f.clone()).await;
        let err = g
            .run_step(&prov(&f), "s1", 400, req("a"), &|_| true)
            .await
            .unwrap_err();
        assert!(matches!(err, StepError::Budget(_)));
        assert!(err.to_string().contains("token budget (100 tokens)"));
        let err = g
            .run_step(&prov(&f), "s2", 400, req("b"), &|_| true)
            .await
            .unwrap_err();
        assert!(matches!(err, StepError::Budget(_)));
        assert_eq!(f.calls.load(Ordering::SeqCst), 1);
        // The paid reply was cached: resuming with a bigger budget costs nothing.
        let again = gateway("v1", 10_000, store, f.clone()).await;
        again
            .run_step(&prov(&f), "s1", 400, req("a"), &|_| true)
            .await
            .unwrap();
        assert_eq!(f.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn an_unusable_reply_is_ledgered_but_not_cached() {
        let store = Store::open_in_memory().await.unwrap();
        let f = fake();
        let g = gateway("v1", 10_000, store.clone(), f.clone()).await;
        g.run_step(&prov(&f), "s", 400, req("a"), &|_| false)
            .await
            .unwrap();
        g.run_step(&prov(&f), "s", 400, req("a"), &|_| true)
            .await
            .unwrap();
        assert_eq!(f.calls.load(Ordering::SeqCst), 2);
        assert_eq!(
            store.ledger_totals("run1").await.unwrap().output_tokens,
            100
        );
    }

    #[tokio::test]
    async fn a_resumed_run_starts_with_what_it_already_spent() {
        let store = Store::open_in_memory().await.unwrap();
        let f = fake();
        gateway("v1", 10_000, store.clone(), f.clone())
            .await
            .run_step(&prov(&f), "s", 400, req("a"), &|_| true)
            .await
            .unwrap();
        let again = gateway("v1", 10_000, store, f.clone()).await;
        assert_eq!(again.spent(), 150);
    }

    #[tokio::test]
    async fn a_priced_call_is_ledgered_with_its_cost_and_the_limit_stops_the_run() {
        let store = Store::open_in_memory().await.unwrap();
        let f = fake();
        let g = priced("v1", 10_000, store.clone(), pricing(Some(300))).await;
        g.run_step(&prov(&f), "s1", 400, req("a"), &|_| true)
            .await
            .unwrap();
        assert_eq!(g.cost(), 200);
        // The second call is paid and kept, then the run stops at the limit.
        let err = g
            .run_step(&prov(&f), "s2", 400, req("b"), &|_| true)
            .await
            .unwrap_err();
        assert!(matches!(err, StepError::CostCap(300)));
        assert!(err.to_string().contains("cost limit ($0.00)"));
        // Nothing more is sent, and a resumed run starts from the ledger's cost.
        let again = priced("v1", 10_000, store.clone(), pricing(Some(300))).await;
        assert_eq!(again.cost(), 400);
        assert!(matches!(
            again
                .run_step(&prov(&f), "s3", 400, req("c"), &|_| true)
                .await,
            Err(StepError::CostCap(300))
        ));
        assert_eq!(f.calls.load(Ordering::SeqCst), 2);
        assert_eq!(
            store.ledger_totals("run1").await.unwrap().cost_micro_usd,
            400
        );
    }

    #[tokio::test]
    async fn a_model_without_a_price_has_no_cost_and_is_not_held_to_the_limit() {
        let store = Store::open_in_memory().await.unwrap();
        let f = fake();
        let mut unpriced = pricing(Some(1));
        unpriced.prices.clear();
        let g = priced("v1", 10_000, store.clone(), unpriced).await;
        for topic in ["a", "b"] {
            g.run_step(&prov(&f), "s", 400, req(topic), &|_| true)
                .await
                .unwrap();
        }
        assert_eq!(g.cost(), 0);
        assert_eq!(store.ledger_totals("run1").await.unwrap().cost_micro_usd, 0);
    }
}
