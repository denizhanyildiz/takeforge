//! The OpenAI-compatible adapter (TF-00055, ADR-0011 §5): OpenAI with a key, and any local server
//! that speaks `/v1/chat/completions` (Ollama, LM Studio, llama.cpp, mlx-lm).
//!
//! **Owns:** mapping [`ChatRequest`] to the wire format and back, streaming, usage with cached
//! tokens, typed errors, and the bounded retry on rate limits and server errors.
//! **Never:** stores or logs a key (it is held only in memory for the `Authorization` header and
//! hidden from `Debug`), sends a key over plain HTTP to a non-loopback host, or keeps history.
//! **Invariants:** every request has a deadline; at most two retries, only for 429 / 5xx /
//! connection errors, honouring `retry-after` (capped); auth and schema errors are never retried.
//! **Not here:** full JSON-Schema validation of a reply (the step engine does it, TF-00064); this
//! adapter only guarantees the text parses as JSON when a schema was requested.

use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{HeaderMap, AUTHORIZATION, RETRY_AFTER};
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use tokio::sync::mpsc::Sender;

use crate::{
    Caps, ChatRequest, ChatResponse, Delta, LlmProvider, ProviderError, Role, ToolCall, Usage,
};

/// How the output-token cap is named on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenParam {
    /// `max_completion_tokens` — current OpenAI models.
    MaxCompletionTokens,
    /// `max_tokens` — local servers and older models.
    MaxTokens,
}

/// Settings of one endpoint.
#[derive(Clone)]
pub struct Config {
    /// Provider id reported by [`LlmProvider::id`], e.g. `openai` or `local:ollama`.
    pub id: String,
    /// Base URL including the version path, e.g. `https://api.openai.com/v1`.
    pub base_url: String,
    /// API key; `None` for local servers.
    pub api_key: Option<String>,
    /// Name of the output-token cap.
    pub token_param: TokenParam,
    /// Deadline for one request (a local model may need minutes).
    pub timeout: Duration,
    /// Base wait between retries when the server gives no `retry-after`.
    pub retry_base: Duration,
    /// Context window reported through [`Caps`].
    pub max_context_tokens: u32,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("id", &self.id)
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .finish_non_exhaustive()
    }
}

impl Config {
    /// OpenAI itself.
    pub fn openai(api_key: String) -> Self {
        Self {
            id: "openai".into(),
            base_url: "https://api.openai.com/v1".into(),
            api_key: Some(api_key),
            token_param: TokenParam::MaxCompletionTokens,
            timeout: Duration::from_secs(120),
            retry_base: Duration::from_secs(1),
            max_context_tokens: 128_000,
        }
    }

    /// A server on this computer (no key, long deadline).
    pub fn local(name: &str, port: u16) -> Self {
        Self {
            id: format!("local:{name}"),
            base_url: format!("http://127.0.0.1:{port}/v1"),
            api_key: None,
            token_param: TokenParam::MaxTokens,
            timeout: Duration::from_secs(900),
            retry_base: Duration::from_secs(1),
            max_context_tokens: 8_192,
        }
    }
}

/// The adapter. Cheap to hold: one HTTP client, no background tasks, no cache.
pub struct OpenAiCompat {
    cfg: Config,
    http: Client,
}

/// Longest wait honoured from a `retry-after` header.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(30);
/// Retries after the first attempt.
const MAX_RETRIES: u32 = 2;

fn is_loopback(url: &str) -> bool {
    let host = url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("");
    let host = host.rsplit_once(':').map_or(host, |(h, _)| h);
    matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

impl OpenAiCompat {
    /// Build the adapter. Refuses to send a key over plain HTTP to a non-loopback host.
    pub fn new(cfg: Config) -> Result<Self, ProviderError> {
        if cfg.api_key.is_some()
            && cfg.base_url.starts_with("http://")
            && !is_loopback(&cfg.base_url)
        {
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

    fn authorised(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.cfg.api_key {
            Some(key) => req.header(AUTHORIZATION, format!("Bearer {key}")),
            None => req,
        }
    }

    /// POST with the bounded retry; returns the successful response.
    async fn post(&self, body: &Value) -> Result<reqwest::Response, ProviderError> {
        let mut attempt = 0;
        loop {
            let sent = self
                .authorised(self.http.post(self.url("/chat/completions")))
                .json(body)
                .send()
                .await;
            let (err, wait) = match sent {
                Ok(resp) if resp.status().is_success() => return Ok(resp),
                Ok(resp) => {
                    let status = resp.status();
                    let retry_after = retry_after(resp.headers());
                    let text = resp.text().await.unwrap_or_default();
                    let err = map_error(&self.cfg.id, status, retry_after, &text);
                    // By status, not by error kind: a 404 or a 400 is a Transport error too, but
                    // asking again cannot change the answer.
                    if !(status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error()) {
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
                    ProviderError::Transport(format!("cannot reach {}", self.cfg.id)),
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

    /// Models the endpoint offers; also the cheapest way to test a key (one authenticated GET).
    pub async fn list_models(&self) -> Result<Vec<String>, ProviderError> {
        let resp = self
            .authorised(self.http.get(self.url("/models")))
            .send()
            .await
            .map_err(|e| ProviderError::Transport(e.without_url().to_string()))?;
        let status = resp.status();
        let retry = retry_after(resp.headers());
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(map_error(&self.cfg.id, status, retry, &text));
        }
        let body: Value = serde_json::from_str(&text)
            .map_err(|_| ProviderError::Transport("unreadable model list".into()))?;
        Ok(crate::local::parse_models(&body))
    }
}

fn retry_after(headers: &HeaderMap) -> Option<u64> {
    headers.get(RETRY_AFTER)?.to_str().ok()?.trim().parse().ok()
}

/// Map an error reply to a typed error. The server's message is used only for context-length
/// detection and as transport detail; it never contains our key.
pub(crate) fn map_error(
    provider: &str,
    status: StatusCode,
    retry_after_secs: Option<u64>,
    body: &str,
) -> ProviderError {
    let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let code = parsed["error"]["code"].as_str().unwrap_or_default();
    let message = parsed["error"]["message"]
        .as_str()
        .or(parsed["error"].as_str())
        .unwrap_or_default();
    match status.as_u16() {
        401 | 403 => ProviderError::Auth {
            provider: provider.into(),
        },
        429 => ProviderError::RateLimited {
            provider: provider.into(),
            retry_after_secs,
        },
        413 => ProviderError::ContextTooLong,
        400 if code == "context_length_exceeded"
            || message.contains("context length")
            || message.contains("context window") =>
        {
            ProviderError::ContextTooLong
        }
        s if s >= 500 => ProviderError::Transport(format!("{provider} answered with status {s}")),
        s => ProviderError::Transport(if message.is_empty() {
            format!("{provider} answered with status {s}")
        } else {
            format!("{provider}: {message}")
        }),
    }
}

/// The JSON request body for `req`.
pub(crate) fn build_body(cfg: &Config, req: &ChatRequest, stream: bool) -> Value {
    let mut messages: Vec<Value> = req
        .system
        .iter()
        .map(|b| json!({ "role": "system", "content": b.text }))
        .collect();
    messages.extend(req.messages.iter().map(|m| {
        let role = match m.role {
            Role::User => "user",
            Role::Assistant => "assistant",
            // Stateless steps never replay tool results; kept so a caller's history still maps.
            Role::Tool => "tool",
        };
        json!({ "role": role, "content": m.content })
    }));
    let mut body = json!({ "model": req.model, "messages": messages, "stream": stream });
    let cap = match cfg.token_param {
        TokenParam::MaxCompletionTokens => "max_completion_tokens",
        TokenParam::MaxTokens => "max_tokens",
    };
    body[cap] = json!(req.max_output_tokens);
    if !req.tools.is_empty() {
        body["tools"] = req
            .tools
            .iter()
            .map(|t| {
                json!({ "type": "function", "function": {
                    "name": t.name, "description": t.description, "parameters": t.input_schema } })
            })
            .collect();
    }
    if let Some(schema) = &req.response_schema {
        body["response_format"] = json!({ "type": "json_schema", "json_schema": {
            "name": "reply", "schema": schema } });
    }
    if stream {
        body["stream_options"] = json!({ "include_usage": true });
    }
    body
}

/// Token usage of a reply or of the last streamed chunk. Cached tokens are split out of the
/// prompt count so the ledger can price them separately.
pub(crate) fn parse_usage(usage: &Value) -> Usage {
    let n = |v: &Value| u32::try_from(v.as_u64().unwrap_or(0)).unwrap_or(u32::MAX);
    let prompt = n(&usage["prompt_tokens"]);
    let cached = n(&usage["prompt_tokens_details"]["cached_tokens"]).min(prompt);
    Usage {
        input_tokens: prompt - cached,
        cached_input_tokens: cached,
        output_tokens: n(&usage["completion_tokens"]),
        cache_write_tokens: 0,
    }
}

fn parse_tool_call(call: &Value, index: usize) -> Option<ToolCall> {
    let name = call["function"]["name"].as_str()?.to_string();
    let arguments = match &call["function"]["arguments"] {
        Value::String(text) if text.trim().is_empty() => json!({}),
        Value::String(text) => serde_json::from_str(text).unwrap_or(json!({})),
        other if other.is_object() => other.clone(),
        _ => json!({}),
    };
    Some(ToolCall {
        id: call["id"]
            .as_str()
            .map_or_else(|| format!("call_{index}"), str::to_string),
        name,
        arguments,
    })
}

/// Read a non-streamed reply.
pub(crate) fn parse_completion(
    body: &Value,
    wants_json: bool,
) -> Result<ChatResponse, ProviderError> {
    let message = &body["choices"][0]["message"];
    if !message.is_object() {
        return Err(ProviderError::Transport("the reply had no message".into()));
    }
    let text = message["content"].as_str().unwrap_or_default().to_string();
    let tool_calls: Vec<ToolCall> = message["tool_calls"]
        .as_array()
        .map(|l| {
            l.iter()
                .enumerate()
                .filter_map(|(i, c)| parse_tool_call(c, i))
                .collect()
        })
        .unwrap_or_default();
    if wants_json && tool_calls.is_empty() && serde_json::from_str::<Value>(&text).is_err() {
        return Err(ProviderError::Schema("the reply is not valid JSON".into()));
    }
    Ok(ChatResponse {
        text,
        tool_calls,
        usage: parse_usage(&body["usage"]),
    })
}

/// Collects the pieces of a streamed reply.
#[derive(Default)]
pub(crate) struct StreamState {
    buffer: String,
    calls: Vec<(String, String, String)>,
    /// Usage from the final chunk.
    pub usage: Usage,
}

/// What one chunk of the stream produced.
#[derive(Default)]
pub(crate) struct StreamEvents {
    /// Text to show now.
    pub text: Vec<String>,
    /// Tool calls complete at the end of the stream.
    pub done: bool,
}

impl StreamState {
    /// Feed raw bytes; returns text deltas and whether `[DONE]` was seen.
    pub fn push(&mut self, bytes: &[u8]) -> StreamEvents {
        self.buffer.push_str(&String::from_utf8_lossy(bytes));
        let mut events = StreamEvents::default();
        while let Some(end) = self.buffer.find('\n') {
            let line: String = self.buffer.drain(..=end).collect();
            let Some(data) = line.trim().strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                events.done = true;
                continue;
            }
            let Ok(chunk) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if chunk["usage"].is_object() {
                self.usage = parse_usage(&chunk["usage"]);
            }
            let delta = &chunk["choices"][0]["delta"];
            if let Some(t) = delta["content"].as_str().filter(|t| !t.is_empty()) {
                events.text.push(t.to_string());
            }
            for call in delta["tool_calls"].as_array().into_iter().flatten() {
                let i = call["index"].as_u64().unwrap_or(0) as usize;
                while self.calls.len() <= i {
                    self.calls.push(Default::default());
                }
                if let Some(id) = call["id"].as_str() {
                    self.calls[i].0 = id.to_string();
                }
                if let Some(n) = call["function"]["name"].as_str() {
                    self.calls[i].1.push_str(n);
                }
                if let Some(a) = call["function"]["arguments"].as_str() {
                    self.calls[i].2.push_str(a);
                }
            }
        }
        events
    }

    /// The tool calls assembled from the stream.
    pub fn tool_calls(&self) -> Vec<ToolCall> {
        self.calls
            .iter()
            .enumerate()
            .filter_map(|(i, (id, name, args))| {
                parse_tool_call(
                    &json!({ "id": (!id.is_empty()).then_some(id),
                             "function": { "name": name, "arguments": args } }),
                    i,
                )
            })
            .collect()
    }
}

#[async_trait]
impl LlmProvider for OpenAiCompat {
    fn id(&self) -> &str {
        &self.cfg.id
    }

    fn caps(&self) -> Caps {
        Caps {
            tools: true,
            json_schema: true,
            vision: false,
            prompt_cache: self.cfg.api_key.is_some(),
            max_context_tokens: self.cfg.max_context_tokens,
        }
    }

    async fn complete(&self, req: ChatRequest) -> Result<ChatResponse, ProviderError> {
        let body = build_body(&self.cfg, &req, false);
        let resp = self.post(&body).await?;
        let parsed: Value = resp
            .json()
            .await
            .map_err(|_| ProviderError::Transport("unreadable reply".into()))?;
        parse_completion(&parsed, req.response_schema.is_some())
    }

    async fn stream(&self, req: ChatRequest, tx: Sender<Delta>) -> Result<Usage, ProviderError> {
        let body = build_body(&self.cfg, &req, true);
        let mut resp = self.post(&body).await?;
        let mut state = StreamState::default();
        let mut done = false;
        while !done {
            let chunk = resp
                .chunk()
                .await
                .map_err(|e| ProviderError::Transport(e.without_url().to_string()))?;
            let Some(chunk) = chunk else { break };
            let events = state.push(&chunk);
            done = events.done;
            for text in events.text {
                if tx.send(Delta::Text(text)).await.is_err() {
                    // The receiver is gone: the user stopped. Dropping `resp` closes the connection.
                    return Err(ProviderError::Cancelled);
                }
            }
        }
        for call in state.tool_calls() {
            let _ = tx.send(Delta::ToolCall(call)).await;
        }
        Ok(state.usage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Message, SystemBlock, ToolSpec};

    fn cfg(param: TokenParam) -> Config {
        Config {
            token_param: param,
            ..Config::local("ollama", 11434)
        }
    }

    #[test]
    fn body_maps_system_tools_schema_and_the_token_cap() {
        let req = ChatRequest {
            model: "m".into(),
            system: vec![SystemBlock {
                text: "rules".into(),
                cacheable: true,
            }],
            messages: vec![Message {
                role: Role::User,
                content: "topic".into(),
            }],
            tools: vec![ToolSpec {
                name: "t".into(),
                description: "d".into(),
                input_schema: json!({ "type": "object" }),
            }],
            response_schema: Some(json!({ "type": "object" })),
            max_output_tokens: 300,
        };
        let b = build_body(&cfg(TokenParam::MaxCompletionTokens), &req, false);
        assert_eq!(
            b["messages"][0],
            json!({ "role": "system", "content": "rules" })
        );
        assert_eq!(b["messages"][1]["role"], "user");
        assert_eq!(b["max_completion_tokens"], 300);
        assert!(b.get("max_tokens").is_none());
        assert_eq!(b["tools"][0]["function"]["name"], "t");
        assert_eq!(b["response_format"]["type"], "json_schema");
        assert!(b.get("stream_options").is_none());
        let s = build_body(&cfg(TokenParam::MaxTokens), &req, true);
        assert_eq!(s["max_tokens"], 300);
        assert_eq!(s["stream_options"]["include_usage"], true);
    }

    #[test]
    fn usage_splits_cached_tokens_out_of_the_prompt() {
        let u = parse_usage(&json!({ "prompt_tokens": 100, "completion_tokens": 7,
            "prompt_tokens_details": { "cached_tokens": 80 } }));
        assert_eq!(
            (u.input_tokens, u.cached_input_tokens, u.output_tokens),
            (20, 80, 7)
        );
        assert_eq!(parse_usage(&Value::Null), Usage::default());
    }

    #[test]
    fn errors_are_typed() {
        let m = |s: u16, ra, body: &str| {
            map_error("p", StatusCode::from_u16(s).expect("status"), ra, body)
        };
        assert!(matches!(m(401, None, ""), ProviderError::Auth { .. }));
        assert!(matches!(
            m(429, Some(7), ""),
            ProviderError::RateLimited {
                retry_after_secs: Some(7),
                ..
            }
        ));
        assert!(matches!(
            m(400, None, r#"{"error":{"code":"context_length_exceeded"}}"#),
            ProviderError::ContextTooLong
        ));
        assert!(matches!(m(503, None, ""), ProviderError::Transport(_)));
        assert!(
            matches!(m(404, None, r#"{"error":{"message":"no such model"}}"#),
            ProviderError::Transport(t) if t.contains("no such model"))
        );
    }

    #[test]
    fn a_json_request_rejects_prose() {
        let prose = json!({ "choices": [{ "message": { "content": "Sure! Here you go" } }] });
        assert!(matches!(
            parse_completion(&prose, true),
            Err(ProviderError::Schema(_))
        ));
        let ok = json!({ "choices": [{ "message": { "content": "{\"a\":1}" } }] });
        assert_eq!(parse_completion(&ok, true).expect("ok").text, "{\"a\":1}");
        assert!(parse_completion(&prose, false).is_ok());
    }

    #[test]
    fn the_stream_is_assembled_across_chunk_boundaries() {
        let mut s = StreamState::default();
        let mut text = Vec::new();
        let sse = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"list\",\"arguments\":\"{\\\"a\\\"\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\":1}\"}}]}}]}\n\n",
            "data: {\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":2}}\n\n",
            "data: [DONE]\n\n"
        );
        let bytes = sse.as_bytes();
        let mut done = false;
        // Awkward 7-byte chunks split lines and UTF-8 alike.
        for piece in bytes.chunks(7) {
            let ev = s.push(piece);
            text.extend(ev.text);
            done |= ev.done;
        }
        assert!(done);
        assert_eq!(text.concat(), "Hello");
        let calls = s.tool_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            (calls[0].id.as_str(), calls[0].name.as_str()),
            ("c1", "list")
        );
        assert_eq!(calls[0].arguments, json!({ "a": 1 }));
        assert_eq!((s.usage.input_tokens, s.usage.output_tokens), (9, 2));
    }

    #[test]
    fn a_key_is_never_sent_over_plain_http_off_this_computer() {
        let mut c = Config::openai("sk-x".into());
        c.base_url = "http://example.com/v1".into();
        assert!(OpenAiCompat::new(c.clone()).is_err());
        c.base_url = "http://127.0.0.1:1234/v1".into();
        assert!(OpenAiCompat::new(c).is_ok());
    }

    #[test]
    fn debug_hides_the_key() {
        let c = Config::openai("sk-very-secret".into());
        assert!(!format!("{c:?}").contains("sk-very-secret"));
    }
}
