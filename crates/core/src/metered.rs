//! The cached, budgeted provider layer (TF-00059; ARCHITECTURE §6 rules 7 and 8).
//!
//! **Owns:** one step's trip to a provider: cache lookup, per-step output cap, run budget check,
//! the call, the ledger row, and storing the reply for next time.
//! **Never:** picks a provider or model (the caller does), retries (adapters do), or shows
//! messages (the UI turns [`StepError`] into text).
//! **Invariants:** a cache hit costs 0 tokens and is not charged to the budget; a reply that was
//! paid for is cached and ledgered even when it pushes the run over budget, so resuming with a
//! bigger budget is free; replies with tool calls are never cached (tools have side effects);
//! a reply the caller calls unusable is never cached (ADR-0011 §2) but is still ledgered.

use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};
use takeforge_providers::{ChatRequest, ChatResponse, LlmProvider, ProviderError, Usage};
use takeforge_store::{CacheCaps, CacheEntry, LedgerRow, Store, StoreError};
use thiserror::Error;

use crate::budget::{BudgetExceeded, TokenBudget};

/// Why a step did not produce a reply.
#[derive(Debug, Error)]
pub enum StepError {
    /// The run used up its token budget; nothing more was sent.
    #[error(
        "This run reached its token budget ({} tokens) and was stopped. Raise the budget to continue; finished steps are kept.",
        .0.limit
    )]
    Budget(BudgetExceeded),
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
    pack_version: String,
    caps: CacheCaps,
    limit: u64,
    budget: Mutex<TokenBudget>,
}

impl Metered {
    /// A gateway for `run_id`. `pack_version` is part of every cache key, so a changed pack never
    /// reuses an old reply. Tokens the run already spent (a resumed run) count against the budget.
    pub async fn open(
        store: Store,
        run_id: impl Into<String>,
        pack_version: impl Into<String>,
        caps: CacheCaps,
        token_limit: u64,
    ) -> Result<Self, StoreError> {
        let run_id = run_id.into();
        let t = store.ledger_totals(&run_id).await?;
        let spent = t.input_tokens + t.cached_input_tokens + t.output_tokens;
        Ok(Self {
            store,
            run_id,
            pack_version: pack_version.into(),
            caps,
            limit: token_limit,
            budget: Mutex::new(TokenBudget::with_spent(token_limit, spent)),
        })
    }

    /// Tokens spent by this run so far.
    pub fn spent(&self) -> u64 {
        self.budget.lock().map_or(0, |b| b.spent())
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

        if cacheable {
            // A broken cache must not stop a run: a failed read is a miss.
            if let Ok(Some(hit)) = self.store.cache_get(&key).await {
                if let Ok(reply) = serde_json::from_str::<ChatResponse>(&hit.response) {
                    self.ledger(provider.id(), step_id, &req.model, Usage::default(), true)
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

        let model = req.model.clone();
        let reply = provider.complete(req).await?;
        self.ledger(provider.id(), step_id, &model, reply.usage, false)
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
        Ok(reply)
    }

    async fn ledger(
        &self,
        provider: &str,
        step_id: &str,
        model: &str,
        usage: Usage,
        cache_hit: bool,
    ) -> Result<(), StoreError> {
        self.store
            .ledger_record(LedgerRow {
                run_id: self.run_id.clone(),
                step_id: step_id.to_owned(),
                provider: provider.to_owned(),
                model: model.to_owned(),
                input_tokens: usage.input_tokens,
                cached_input_tokens: usage.cached_input_tokens,
                output_tokens: usage.output_tokens,
                cost_micro_usd: None,
                cache_hit,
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
        Metered::open(store, "run1", pack, CacheCaps::default(), limit)
            .await
            .unwrap()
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
}
