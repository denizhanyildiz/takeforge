//! # takeforge-providers
//!
//! One provider-neutral interface ([`LlmProvider`]) over every model Takeforge may call.
//!
//! **Owns:** request/response types, capability flags, the adapter trait.
//! **Never:** stores secrets (the caller passes a key obtained from `takeforge-store`), talks to
//! the UI, or keeps conversation history (each call is stateless — see ARCHITECTURE §6).
//!
//! Allowed routes only (ADR-0003): user API keys (Anthropic, OpenAI, Gemini), local
//! OpenAI-compatible servers (Ollama, LM Studio, llama.cpp, mlx-lm) and the manual hand-off
//! adapter that waits for the user to paste a reply from their own chat app.
//! Adapters are added in M1; this crate currently defines the contract.

pub mod anthropic;
#[cfg(feature = "personal-cli")]
pub mod cli;
mod error;
pub mod gemini;
pub mod local;
pub mod manual;
pub mod openai;
mod types;

pub use error::ProviderError;
pub use types::{
    Caps, ChatRequest, ChatResponse, Delta, Message, Role, SystemBlock, ToolCall, ToolSpec, Usage,
};

/// JSON value type used for tool schemas and arguments.
pub use serde_json::Value as JsonValue;

use async_trait::async_trait;
use tokio::sync::mpsc::Sender;

/// A model endpoint that can complete a [`ChatRequest`].
///
/// Implementations must be cheap to hold: no background tasks, no connection pools beyond what
/// the HTTP client shares, no cached responses (caching is `takeforge-store`'s job).
#[async_trait]
pub trait LlmProvider: Send + Sync {
    /// Stable identifier, e.g. `anthropic`, `openai`, `gemini`, `local:ollama`, `manual`.
    fn id(&self) -> &str;

    /// What this provider/model supports; the core uses it to pick a prompt strategy.
    fn caps(&self) -> Caps;

    /// Run a request to completion.
    async fn complete(&self, req: ChatRequest) -> Result<ChatResponse, ProviderError>;

    /// Stream text deltas to `tx` (bounded channel owned by the caller) and return final usage.
    ///
    /// The default implementation falls back to [`LlmProvider::complete`] and sends one delta,
    /// so adapters without streaming still work.
    async fn stream(&self, req: ChatRequest, tx: Sender<Delta>) -> Result<Usage, ProviderError> {
        let response = self.complete(req).await?;
        // A closed receiver means the UI no longer wants the text; that is not an error.
        let _ = tx.send(Delta::Text(response.text)).await;
        Ok(response.usage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_request_round_trips_through_json() {
        let req = ChatRequest {
            model: "qwen3:8b".into(),
            system: vec![SystemBlock {
                text: "rules".into(),
                cacheable: true,
            }],
            messages: vec![Message {
                role: Role::User,
                content: "How to peel a pomegranate".into(),
            }],
            max_output_tokens: 800,
            ..ChatRequest::default()
        };
        let json = serde_json::to_string(&req).expect("serialize");
        let back: ChatRequest = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(req, back);
    }

    #[test]
    fn usage_total_counts_cached_tokens() {
        let u = Usage {
            input_tokens: 10,
            cached_input_tokens: 90,
            cache_write_tokens: 0,
            output_tokens: 5,
        };
        assert_eq!(u.total(), 105);
    }
}
