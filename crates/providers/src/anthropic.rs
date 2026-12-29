//! The Anthropic adapter (TF-00056, ADR-0011 §5): the Messages API over plain HTTPS with the
//! user's own API key.
//!
//! **Owns:** mapping [`ChatRequest`] to `/v1/messages` and back, prompt-cache markers on the
//! static system prefix, schema-constrained output (`output_config.format`),
//! usage with cache reads and writes, typed errors, and the bounded retry.
//! **Never:** stores or logs the key (it only goes into the `x-api-key` header, is hidden from
//! `Debug`, and is refused over plain http off this computer), keeps history, or sends sampling
//! parameters (API version 2026-10-21 rejects them).
//! **Invariants:** every request has a deadline; at most two retries, only for 408/409/429/5xx
//! (honouring `x-should-retry` and `retry-after`, capped); a spend-limit 429, auth and schema
//! errors are never retried.
//! **Notes:** thinking is left at each model's default (Opus 5.5 always thinks, so `max_tokens`
//! must leave room for it); a schema must satisfy Anthropic's structured-output subset, which the
//! step engine's schemas are written to (TF-00060); tool results are not replayed (steps are
//! stateless), so [`Role::Tool`] is refused.

use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{HeaderMap, RETRY_AFTER};
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};

use crate::{Caps, ChatRequest, ChatResponse, LlmProvider, ProviderError, Role, ToolCall, Usage};

/// The API version this adapter is written against.
const API_VERSION: &str = "2026-10-21";
/// Longest wait honoured from `retry-after`.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(30);
/// Retries after the first attempt.
const MAX_RETRIES: u32 = 2;
/// The API allows at most four cache breakpoints per request.
const MAX_CACHE_BREAKPOINTS: usize = 4;

/// Settings of one endpoint.
#[derive(Clone)]
pub struct Config {
    /// Base URL including `/v1`.
    pub base_url: String,
    /// API key.
    pub api_key: String,
    /// Deadline for one request.
    pub timeout: Duration,
    /// Base wait between retries when the server gives no `retry-after`.
    pub retry_base: Duration,
    /// Context window reported through [`Caps`].
    pub max_context_tokens: u32,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("base_url", &self.base_url)
            .field("api_key", &"<redacted>")
            .finish_non_exhaustive()
    }
}

impl Config {
    /// Anthropic's API with the user's key.
    pub fn new(api_key: String) -> Self {
        Self {
            base_url: "https://api.anthropic.com/v1".into(),
            api_key,
            timeout: Duration::from_secs(300),
            retry_base: Duration::from_secs(1),
            max_context_tokens: 200_000,
        }
    }
}

/// The adapter. Cheap to hold: one HTTP client, no background tasks, no cache.
pub struct Anthropic {
    cfg: Config,
    http: Client,
}

fn is_loopback(url: &str) -> bool {
    let host = url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("");
    let host = host.rsplit_once(':').map_or(host, |(h, _)| h);
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

impl Anthropic {
    /// Build the adapter. Refuses to send the key over plain HTTP to a non-loopback host.
    pub fn new(cfg: Config) -> Result<Self, ProviderError> {
        if cfg.base_url.starts_with("http://") && !is_loopback(&cfg.base_url) {
            return Err(ProviderError::Unsupported(
                "an API key is never sent over plain http",
            ));
        }
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(cfg.timeout)
            .build()
            .map_err(|e| ProviderError::Transport(e.to_string()))?;
        Ok(Self { cfg, http })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.cfg.base_url.trim_end_matches('/'))
    }

    fn headers(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.header("x-api-key", &self.cfg.api_key)
            .header("anthropic-version", API_VERSION)
    }

    /// POST with the bounded retry; returns the successful response.
    async fn post(&self, body: &Value) -> Result<reqwest::Response, ProviderError> {
        let mut attempt = 0;
        loop {
            let sent = self
                .headers(self.http.post(self.url("/messages")))
                .json(body)
                .send()
                .await;
            let (err, wait) = match sent {
                Ok(resp) if resp.status().is_success() => return Ok(resp),
                Ok(resp) => {
                    let status = resp.status();
                    let retry_after = retry_after(resp.headers());
                    let should_retry = resp
                        .headers()
                        .get("x-should-retry")
                        .and_then(|v| v.to_str().ok())
                        .map(|v| v.trim().eq_ignore_ascii_case("true"));
                    let text = resp.text().await.unwrap_or_default();
                    let err = map_error(status, retry_after, &text);
                    let by_status =
                        matches!(status.as_u16(), 408 | 409 | 429) || status.is_server_error();
                    let spend_limit = text.contains("enforced_spend_limit_reached");
                    if spend_limit || !should_retry.unwrap_or(by_status) {
                        return Err(err);
                    }
                    (err, retry_after.map(Duration::from_secs))
                }
                Err(e) if e.is_timeout() => {
                    return Err(ProviderError::Transport(
                        "the model did not answer in time".into(),
                    ))
                }
                Err(e) if e.is_connect() => (
                    ProviderError::Transport("cannot reach Anthropic".into()),
                    None,
                ),
                Err(e) => return Err(ProviderError::Transport(e.without_url().to_string())),
            };
            if attempt >= MAX_RETRIES {
                return Err(err);
            }
            attempt += 1;
            let wait = wait
                .unwrap_or(self.cfg.retry_base * attempt)
                .min(MAX_RETRY_WAIT);
            tokio::time::sleep(wait).await;
        }
    }

    /// Model ids the key can use; also the cheapest way to test a key (one authenticated GET).
    pub async fn list_models(&self) -> Result<Vec<String>, ProviderError> {
        let resp = self
            .headers(self.http.get(self.url("/models?limit=1000")))
            .send()
            .await
            .map_err(|e| ProviderError::Transport(e.without_url().to_string()))?;
        let status = resp.status();
        let retry = retry_after(resp.headers());
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(map_error(status, retry, &text));
        }
        let body: Value = serde_json::from_str(&text)
            .map_err(|_| ProviderError::Transport("unreadable model list".into()))?;
        Ok(body["data"]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter_map(|m| m["id"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default())
    }
}

fn retry_after(headers: &HeaderMap) -> Option<u64> {
    headers.get(RETRY_AFTER)?.to_str().ok()?.trim().parse().ok()
}

/// Map an error reply to a typed error. Messages never contain the key (the API does not echo it).
pub(crate) fn map_error(
    status: StatusCode,
    retry_after_secs: Option<u64>,
    body: &str,
) -> ProviderError {
    let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let message = parsed["error"]["message"].as_str().unwrap_or_default();
    let code = parsed["error"]["details"]["error_code"]
        .as_str()
        .unwrap_or_default();
    let provider = "anthropic";
    match status.as_u16() {
        401 | 403 => ProviderError::Auth {
            provider: provider.into(),
        },
        402 => ProviderError::Transport(
            "Anthropic reports a billing problem: check the credit balance of your account".into(),
        ),
        429 if code == "enforced_spend_limit_reached" => ProviderError::Transport(
            "Your Anthropic spend limit is reached; raise it in the Anthropic console".into(),
        ),
        429 => ProviderError::RateLimited {
            provider: provider.into(),
            retry_after_secs,
        },
        413 => ProviderError::ContextTooLong,
        400 if message.contains("prompt is too long") || message.contains("context window") => {
            ProviderError::ContextTooLong
        }
        529 => ProviderError::Transport("Anthropic is overloaded right now".into()),
        s if s >= 500 => ProviderError::Transport(format!("Anthropic answered with status {s}")),
        s => ProviderError::Transport(if message.is_empty() {
            format!("Anthropic answered with status {s}")
        } else {
            format!("Anthropic: {message}")
        }),
    }
}

/// The JSON request body for `req`.
pub(crate) fn build_body(req: &ChatRequest) -> Result<Value, ProviderError> {
    // Cache the static prefix: mark cacheable blocks, but only the last few (a breakpoint caches
    // everything before it, so the later ones are the ones that matter).
    let cacheable: Vec<usize> = req
        .system
        .iter()
        .enumerate()
        .filter(|(_, b)| b.cacheable)
        .map(|(i, _)| i)
        .collect();
    let marked = &cacheable[cacheable.len().saturating_sub(MAX_CACHE_BREAKPOINTS)..];
    let system: Vec<Value> = req
        .system
        .iter()
        .enumerate()
        .filter(|(_, b)| !b.text.trim().is_empty())
        .map(|(i, b)| {
            let mut block = json!({ "type": "text", "text": b.text });
            if marked.contains(&i) {
                block["cache_control"] = json!({ "type": "ephemeral" });
            }
            block
        })
        .collect();

    let mut messages = Vec::new();
    for m in &req.messages {
        let role = match m.role {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => {
                return Err(ProviderError::Unsupported(
                    "tool results are not replayed: steps are stateless",
                ))
            }
        };
        messages.push(json!({ "role": role, "content": m.content }));
    }
    if !matches!(messages.first(), Some(m) if m["role"] == "user") {
        return Err(ProviderError::Unsupported(
            "the first message must be from the user",
        ));
    }
    if messages.last().is_some_and(|m| m["role"] == "assistant") {
        // Newer models reject a reply that ends on an assistant turn (no prefill).
        return Err(ProviderError::Unsupported(
            "the last message must be from the user",
        ));
    }

    let mut body = json!({
        "model": req.model,
        "max_tokens": req.max_output_tokens,
        "messages": messages,
    });
    if !system.is_empty() {
        body["system"] = Value::Array(system);
    }
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| json!({ "name": t.name, "description": t.description, "input_schema": t.input_schema }))
            .collect();
    }
    if let Some(schema) = &req.response_schema {
        body["output_config"] = json!({ "format": { "type": "json_schema", "schema": schema } });
    }
    Ok(body)
}

fn n(v: &Value) -> u32 {
    u32::try_from(v.as_u64().unwrap_or(0)).unwrap_or(u32::MAX)
}

/// Token usage. Anthropic reports uncached input, cache reads and cache writes separately.
pub(crate) fn parse_usage(usage: &Value) -> Usage {
    Usage {
        input_tokens: n(&usage["input_tokens"]),
        cached_input_tokens: n(&usage["cache_read_input_tokens"]),
        cache_write_tokens: n(&usage["cache_creation_input_tokens"]),
        output_tokens: n(&usage["output_tokens"]),
    }
}

fn check_stop(stop_reason: &str, details: &Value, wants_json: bool) -> Result<(), ProviderError> {
    match stop_reason {
        "refusal" => Err(ProviderError::Refused {
            category: details["category"].as_str().map(str::to_owned),
        }),
        // A cut-off reply is not valid against the schema, and "valid JSON" would be luck.
        "max_tokens" if wants_json => Err(ProviderError::Schema(
            "the reply was cut off at the token limit".into(),
        )),
        _ => Ok(()),
    }
}

/// Read a reply.
pub(crate) fn parse_message(body: &Value, wants_json: bool) -> Result<ChatResponse, ProviderError> {
    check_stop(
        body["stop_reason"].as_str().unwrap_or_default(),
        &body["stop_details"],
        wants_json,
    )?;
    let blocks = body["content"]
        .as_array()
        .ok_or_else(|| ProviderError::Transport("the reply had no content".into()))?;
    let text: String = blocks
        .iter()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect();
    let tool_calls: Vec<ToolCall> = blocks
        .iter()
        .filter(|b| b["type"] == "tool_use")
        .filter_map(|b| {
            Some(ToolCall {
                id: b["id"].as_str()?.to_owned(),
                name: b["name"].as_str()?.to_owned(),
                arguments: b["input"].clone(),
            })
        })
        .collect();
    if wants_json && tool_calls.is_empty() && serde_json::from_str::<Value>(&text).is_err() {
        return Err(ProviderError::Schema("the reply is not valid JSON".into()));
    }
    Ok(ChatResponse {
        text,
        tool_calls,
        usage: parse_usage(&body["usage"]),
    })
}

#[async_trait]
impl LlmProvider for Anthropic {
    fn id(&self) -> &str {
        "anthropic"
    }

    fn caps(&self) -> Caps {
        Caps {
            tools: true,
            json_schema: true,
            vision: true,
            prompt_cache: true,
            max_context_tokens: self.cfg.max_context_tokens,
        }
    }

    async fn complete(&self, req: ChatRequest) -> Result<ChatResponse, ProviderError> {
        let body = build_body(&req)?;
        let resp = self.post(&body).await?;
        let parsed: Value = resp
            .json()
            .await
            .map_err(|_| ProviderError::Transport("unreadable reply".into()))?;
        parse_message(&parsed, req.response_schema.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Message, SystemBlock, ToolSpec};

    fn block(text: &str, cacheable: bool) -> SystemBlock {
        SystemBlock {
            text: text.into(),
            cacheable,
        }
    }

    fn request() -> ChatRequest {
        ChatRequest {
            model: "claude-haiku-5-5".into(),
            system: vec![block("rules", true), block("project", false)],
            messages: vec![Message {
                role: Role::User,
                content: "topic".into(),
            }],
            max_output_tokens: 300,
            ..ChatRequest::default()
        }
    }

    #[test]
    fn the_static_prefix_is_marked_for_caching_and_nothing_else() {
        let b = build_body(&request()).expect("body");
        assert_eq!(b["system"][0]["cache_control"]["type"], "ephemeral");
        assert!(b["system"][1].get("cache_control").is_none());
        assert_eq!(b["max_tokens"], 300);
        assert_eq!(
            b["messages"][0],
            json!({ "role": "user", "content": "topic" })
        );
        assert!(b.get("temperature").is_none() && b.get("output_config").is_none());
    }

    #[test]
    fn at_most_four_breakpoints_and_the_last_ones_win() {
        let mut r = request();
        r.system = (0..6).map(|i| block(&format!("b{i}"), true)).collect();
        let b = build_body(&r).expect("body");
        let marked: Vec<bool> = (0..6)
            .map(|i| b["system"][i].get("cache_control").is_some())
            .collect();
        assert_eq!(marked, vec![false, false, true, true, true, true]);
    }

    #[test]
    fn a_schema_goes_into_output_config_and_tools_keep_their_schema() {
        let mut r = request();
        r.response_schema = Some(json!({ "type": "object" }));
        r.tools = vec![ToolSpec {
            name: "t".into(),
            description: "d".into(),
            input_schema: json!({ "type": "object" }),
        }];
        let b = build_body(&r).expect("body");
        assert_eq!(b["output_config"]["format"]["type"], "json_schema");
        assert_eq!(b["tools"][0]["input_schema"]["type"], "object");
    }

    #[test]
    fn conversations_that_the_api_would_reject_are_refused_up_front() {
        let mut r = request();
        r.messages.push(Message {
            role: Role::Assistant,
            content: "prefill".into(),
        });
        assert!(matches!(build_body(&r), Err(ProviderError::Unsupported(_))));
        r.messages = vec![Message {
            role: Role::Tool,
            content: "x".into(),
        }];
        assert!(matches!(build_body(&r), Err(ProviderError::Unsupported(_))));
    }

    #[test]
    fn usage_keeps_cache_reads_and_writes_apart() {
        let u = parse_usage(&json!({ "input_tokens": 12, "cache_read_input_tokens": 800,
            "cache_creation_input_tokens": 300, "output_tokens": 40 }));
        assert_eq!(
            (
                u.input_tokens,
                u.cached_input_tokens,
                u.cache_write_tokens,
                u.output_tokens
            ),
            (12, 800, 300, 40)
        );
        assert_eq!(u.total(), 1152);
    }

    #[test]
    fn replies_are_read_by_block_and_refusals_and_cutoffs_are_typed() {
        let ok = json!({ "stop_reason": "end_turn", "content": [
            { "type": "thinking", "thinking": "" },
            { "type": "text", "text": "{\"a\":" }, { "type": "text", "text": "1}" },
            { "type": "tool_use", "id": "toolu_1", "name": "list", "input": { "x": 1 } } ],
            "usage": { "input_tokens": 1, "output_tokens": 2 } });
        let r = parse_message(&ok, false).expect("ok");
        assert_eq!(r.text, "{\"a\":1}");
        assert_eq!(
            (r.tool_calls[0].id.as_str(), &r.tool_calls[0].arguments),
            ("toolu_1", &json!({ "x": 1 }))
        );
        let refused = json!({ "stop_reason": "refusal", "stop_details": { "category": "cyber" }, "content": [] });
        assert!(
            matches!(parse_message(&refused, false), Err(ProviderError::Refused { category: Some(c) }) if c == "cyber")
        );
        let cut = json!({ "stop_reason": "max_tokens", "content": [{ "type": "text", "text": "{\"a\"" }] });
        assert!(matches!(
            parse_message(&cut, true),
            Err(ProviderError::Schema(_))
        ));
        assert!(parse_message(&cut, false).is_ok());
    }

    #[test]
    fn errors_are_typed() {
        let m =
            |s: u16, body: &str| map_error(StatusCode::from_u16(s).expect("status"), Some(3), body);
        assert!(matches!(m(401, ""), ProviderError::Auth { .. }));
        assert!(matches!(
            m(429, ""),
            ProviderError::RateLimited {
                retry_after_secs: Some(3),
                ..
            }
        ));
        assert!(matches!(
            m(429, r#"{"error":{"details":{"error_code":"enforced_spend_limit_reached"}}}"#),
            ProviderError::Transport(t) if t.contains("spend limit")
        ));
        assert!(matches!(
            m(
                400,
                r#"{"error":{"message":"prompt is too long: 250000 tokens"}}"#
            ),
            ProviderError::ContextTooLong
        ));
        assert!(matches!(m(413, ""), ProviderError::ContextTooLong));
        assert!(matches!(m(402, ""), ProviderError::Transport(t) if t.contains("billing")));
        assert!(matches!(m(529, ""), ProviderError::Transport(t) if t.contains("overloaded")));
    }

    #[test]
    fn the_key_is_hidden_and_never_goes_over_plain_http_off_this_computer() {
        let mut c = Config::new("sk-ant-very-secret".into());
        assert!(!format!("{c:?}").contains("very-secret"));
        c.base_url = "http://example.com/v1".into();
        assert!(Anthropic::new(c.clone()).is_err());
        c.base_url = "http://127.0.0.1:9/v1".into();
        assert!(Anthropic::new(c).is_ok());
    }
}
