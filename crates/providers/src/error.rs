//! Typed provider errors. The core decides retries from the variant, never from message text.

use thiserror::Error;

/// Everything that can go wrong when calling a model.
#[derive(Debug, Error)]
pub enum ProviderError {
    /// Missing, invalid or revoked API key. Not retryable.
    #[error("authentication failed for provider `{provider}`")]
    Auth {
        /// Provider id.
        provider: String,
    },
    /// Rate limit or quota hit. Retry after the given delay, if the provider sent one.
    #[error("rate limited by `{provider}`")]
    RateLimited {
        /// Provider id.
        provider: String,
        /// Suggested wait in seconds.
        retry_after_secs: Option<u64>,
    },
    /// The request does not fit the model's context window. Not retryable as is.
    #[error("the request is too long for the model's context window")]
    ContextTooLong,
    /// The model replied, but not in the requested JSON schema.
    #[error("response did not match the requested schema: {0}")]
    Schema(String),
    /// The model declined the request (a safety refusal). Not retryable; `category` names why
    /// when the provider says.
    #[error("the model declined the request{}", .category.as_ref().map(|c| format!(" ({c})")).unwrap_or_default())]
    Refused {
        /// The provider's refusal category, e.g. `cyber`.
        category: Option<String>,
    },
    /// The user cancelled (e.g. closed the manual hand-off dialog).
    #[error("cancelled by user")]
    Cancelled,
    /// Network or server-side failure; usually retryable.
    #[error("transport error: {0}")]
    Transport(String),
    /// The provider does not support a requested capability (tools, vision, ...).
    #[error("unsupported capability: {0}")]
    Unsupported(&'static str),
}
