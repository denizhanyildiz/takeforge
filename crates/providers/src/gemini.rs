//! The Gemini adapter (TF-00057, ADR-0011 §5): `generateContent` over plain HTTPS with the
//! user's own AI Studio key.
//!
//! **Owns:** mapping [`ChatRequest`] to `models/{model}:generateContent` and back, schema output
//! (`responseMimeType` + `responseJsonSchema`), streaming (`alt=sse`), usage with implicit-cache
//! hits, typed errors and the bounded retry.
//! **Never:** stores or logs the key (it travels in the `x-goog-api-key` header, never in the URL,
//! so error text and logs cannot contain it; it is hidden from `Debug` and refused over plain http
//! off this computer), or sends sampling parameters.
//! **Invariants:** every request has a deadline; at most two retries, only for 408/429/5xx,
//! honouring `retry-after` when present; a blocked prompt or a safety stop is a typed refusal.
//! **Notes:** caching is implicit (the provider caches a repeated prefix by itself), so nothing is
//! marked; keep the static text first, which the step engine already does. Gemini's
//! `promptTokenCount` *includes* cached tokens, so they are subtracted to keep [`Usage`] additive.
//! Thinking tokens are billed as output and are counted there. Free-tier keys let Google use the
//! content for product improvement; the key screen says so (ADR-0011).

use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{HeaderMap, RETRY_AFTER};
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use tokio::sync::mpsc::Sender;

use crate::{
    Caps, ChatRequest, ChatResponse, Delta, LlmProvider, ProviderError, Role, ToolCall, Usage,
};

/// Longest wait honoured from `retry-after`.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(30);
/// Retries after the first attempt.
const MAX_RETRIES: u32 = 2;

/// Settings of one endpoint.
#[derive(Clone)]
pub struct Config {
    /// Base URL including the version, e.g. `https://generativelanguage.googleapis.com/v1beta`.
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
    /// Google's API with the user's key.
    pub fn new(api_key: String) -> Self {
        Self {
            base_url: "https://generativelanguage.googleapis.com/v1beta".into(),
            api_key,
            timeout: Duration::from_secs(300),
            retry_base: Duration::from_secs(1),
            max_context_tokens: 1_000_000,
        }
    }
}

/// The adapter. Cheap to hold: one HTTP client, no background tasks, no cache.
pub struct Gemini {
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

impl Gemini {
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

    fn key(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.header("x-goog-api-key", &self.cfg.api_key)
    }

    /// POST with the bounded retry; returns the successful response.
    async fn post(&self, path: &str, body: &Value) -> Result<reqwest::Response, ProviderError> {
        let mut attempt = 0;
        loop {
            let sent = self
                .key(self.http.post(self.url(path)))
                .json(body)
                .send()
                .await;
            let (err, wait) = match sent {
                Ok(resp) if resp.status().is_success() => return Ok(resp),
                Ok(resp) => {
                    let status = resp.status();
                    let retry_after = retry_after(resp.headers());
                    let text = resp.text().await.unwrap_or_default();
                    let err = map_error(status, retry_after, &text);
                    if !(matches!(status.as_u16(), 408 | 429) || status.is_server_error()) {
                        return Err(err);
                    }
                    (err, retry_after.map(Duration::from_secs))
                }
                Err(e) if e.is_timeout() => {
                    return Err(ProviderError::Transport(
                        "the model did not answer in time".into(),
                    ))
                }
                Err(e) if e.is_connect() => {
                    (ProviderError::Transport("cannot reach Google".into()), None)
                }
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

    /// Models the key can generate with; also the cheapest key test (one authenticated GET).
    /// A 200 here does not prove billing or inference is enabled for the project.
    pub async fn list_models(&self) -> Result<Vec<String>, ProviderError> {
        let resp = self
            .key(self.http.get(self.url("/models?pageSize=1000")))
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
        Ok(body["models"]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter(|m| can_generate(m))
                    .filter_map(|m| m["name"].as_str())
                    .map(|n| n.strip_prefix("models/").unwrap_or(n).to_owned())
                    .collect()
            })
            .unwrap_or_default())
    }
}

/// A model is usable when it lists `generateContent` (or lists nothing at all).
fn can_generate(model: &Value) -> bool {
    model["supportedGenerationMethods"]
        .as_array()
        .map_or(true, |l| {
            l.is_empty() || l.iter().any(|v| v == "generateContent")
        })
}

fn retry_after(headers: &HeaderMap) -> Option<u64> {
    headers.get(RETRY_AFTER)?.to_str().ok()?.trim().parse().ok()
}

/// Map an error reply to a typed error. Messages never contain the key (it is not in the URL).
pub(crate) fn map_error(
    status: StatusCode,
    retry_after_secs: Option<u64>,
    body: &str,
) -> ProviderError {
    let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let message = parsed["error"]["message"].as_str().unwrap_or_default();
    let provider = "gemini";
    match status.as_u16() {
        401 => ProviderError::Auth {
            provider: provider.into(),
        },
        // Google uses 400 for an invalid key, and 403 for a missing permission or billing setup.
        400 if message.contains("API key not valid") || message.contains("API_KEY_INVALID") => {
            ProviderError::Auth {
                provider: provider.into(),
            }
        }
        403 => ProviderError::Auth {
            provider: provider.into(),
        },
        429 => ProviderError::RateLimited {
            provider: provider.into(),
            retry_after_secs,
        },
        400 if message.contains("token count") || message.contains("exceeds the maximum") => {
            ProviderError::ContextTooLong
        }
        413 => ProviderError::ContextTooLong,
        503 => ProviderError::Transport("Gemini is overloaded right now".into()),
        s if s >= 500 => ProviderError::Transport(format!("Gemini answered with status {s}")),
        s => ProviderError::Transport(if message.is_empty() {
            format!("Gemini answered with status {s}")
        } else {
            format!("Gemini: {message}")
        }),
    }
}

/// The JSON request body for `req`.
pub(crate) fn build_body(req: &ChatRequest) -> Result<Value, ProviderError> {
    let system: Vec<Value> = req
        .system
        .iter()
        .filter(|b| !b.text.trim().is_empty())
        .map(|b| json!({ "text": b.text }))
        .collect();

    let mut contents = Vec::new();
    for m in &req.messages {
        let role = match m.role {
            Role::User => "user",
            Role::Assistant => "model",
            Role::Tool => {
                return Err(ProviderError::Unsupported(
                    "tool results are not replayed: steps are stateless",
                ))
            }
        };
        contents.push(json!({ "role": role, "parts": [{ "text": m.content }] }));
    }
    if !matches!(contents.first(), Some(m) if m["role"] == "user") {
        return Err(ProviderError::Unsupported(
            "the first message must be from the user",
        ));
    }

    let mut generation = json!({ "maxOutputTokens": req.max_output_tokens });
    if let Some(schema) = &req.response_schema {
        generation["responseMimeType"] = json!("application/json");
        generation["responseJsonSchema"] = schema.clone();
    }
    let mut body = json!({ "contents": contents, "generationConfig": generation });
    if !system.is_empty() {
        body["systemInstruction"] = json!({ "parts": system });
    }
    if !req.tools.is_empty() {
        body["tools"] = json!([{
            "functionDeclarations": req.tools.iter().map(|t| json!({
                "name": t.name,
                "description": t.description,
                "parametersJsonSchema": t.input_schema,
            })).collect::<Vec<_>>()
        }]);
    }
    Ok(body)
}

fn n(v: &Value) -> u32 {
    u32::try_from(v.as_u64().unwrap_or(0)).unwrap_or(u32::MAX)
}

/// Token usage. `promptTokenCount` includes cached tokens; thinking tokens are billed as output.
pub(crate) fn parse_usage(meta: &Value) -> Usage {
    let prompt = n(&meta["promptTokenCount"]);
    let cached = n(&meta["cachedContentTokenCount"]).min(prompt);
    Usage {
        input_tokens: prompt - cached,
        cached_input_tokens: cached,
        cache_write_tokens: 0,
        output_tokens: n(&meta["candidatesTokenCount"])
            .saturating_add(n(&meta["thoughtsTokenCount"])),
    }
}

/// Why a reply, or a prompt, was not answered; `None` for a normal stop.
fn refusal(body: &Value) -> Option<ProviderError> {
    if let Some(reason) = body["promptFeedback"]["blockReason"].as_str() {
        return Some(ProviderError::Refused {
            category: Some(reason.to_ascii_lowercase()),
        });
    }
    let finish = body["candidates"][0]["finishReason"]
        .as_str()
        .unwrap_or_default();
    match finish {
        "SAFETY" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII" | "RECITATION" | "LANGUAGE" => {
            Some(ProviderError::Refused {
                category: Some(finish.to_ascii_lowercase()),
            })
        }
        _ => None,
    }
}

/// Text and tool calls of one response object (also one stream chunk).
fn parts_of(body: &Value) -> (String, Vec<ToolCall>) {
    let mut text = String::new();
    let mut calls = Vec::new();
    for part in body["candidates"][0]["content"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
    {
        // Thought summaries are not output.
        if part["thought"] == true {
            continue;
        }
        if let Some(t) = part["text"].as_str() {
            text.push_str(t);
        }
        if let Some(call) = part.get("functionCall") {
            if let Some(name) = call["name"].as_str() {
                calls.push(ToolCall {
                    id: call["id"]
                        .as_str()
                        .map_or_else(|| format!("call_{}", calls.len()), str::to_owned),
                    name: name.to_owned(),
                    arguments: call.get("args").cloned().unwrap_or_else(|| json!({})),
                });
            }
        }
    }
    (text, calls)
}

fn check_finish(body: &Value, wants_json: bool) -> Result<(), ProviderError> {
    if let Some(err) = refusal(body) {
        return Err(err);
    }
    let finish = body["candidates"][0]["finishReason"]
        .as_str()
        .unwrap_or_default();
    match finish {
        "MAX_TOKENS" if wants_json => Err(ProviderError::Schema(
            "the reply was cut off at the token limit".into(),
        )),
        "MALFORMED_FUNCTION_CALL" | "MALFORMED_RESPONSE" => Err(ProviderError::Schema(
            "the model produced a malformed reply".into(),
        )),
        _ => Ok(()),
    }
}

/// Read a non-streamed reply.
pub(crate) fn parse_response(
    body: &Value,
    wants_json: bool,
) -> Result<ChatResponse, ProviderError> {
    check_finish(body, wants_json)?;
    if body["candidates"].as_array().map_or(true, Vec::is_empty) {
        return Err(ProviderError::Transport(
            "the reply had no candidates".into(),
        ));
    }
    let (text, tool_calls) = parts_of(body);
    if wants_json && tool_calls.is_empty() && serde_json::from_str::<Value>(&text).is_err() {
        return Err(ProviderError::Schema("the reply is not valid JSON".into()));
    }
    Ok(ChatResponse {
        text,
        tool_calls,
        usage: parse_usage(&body["usageMetadata"]),
    })
}

/// Collects the pieces of a streamed reply. Each SSE event is a whole response object.
#[derive(Default)]
pub(crate) struct StreamState {
    buffer: String,
    calls: Vec<ToolCall>,
    /// Usage so far (each chunk that carries it replaces the earlier value).
    pub usage: Usage,
    last: Value,
    any: bool,
}

/// What a chunk of the stream produced.
#[derive(Default)]
pub(crate) struct StreamEvents {
    /// Text to show now.
    pub text: Vec<String>,
    /// An error object in the stream.
    pub error: Option<ProviderError>,
}

impl StreamState {
    /// Feed raw bytes; returns text deltas and any error event.
    pub fn push(&mut self, bytes: &[u8]) -> StreamEvents {
        self.buffer.push_str(&String::from_utf8_lossy(bytes));
        let mut events = StreamEvents::default();
        while let Some(end) = self.buffer.find('\n') {
            let line: String = self.buffer.drain(..=end).collect();
            let Some(data) = line.trim().strip_prefix("data:") else {
                continue;
            };
            let Ok(ev) = serde_json::from_str::<Value>(data.trim()) else {
                continue;
            };
            if ev.get("error").is_some() {
                let code = ev["error"]["code"].as_u64().unwrap_or(500);
                events.error = Some(map_error(
                    StatusCode::from_u16(u16::try_from(code).unwrap_or(500))
                        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                    None,
                    &ev.to_string(),
                ));
                continue;
            }
            self.any = true;
            let (text, calls) = parts_of(&ev);
            if !text.is_empty() {
                events.text.push(text);
            }
            self.calls.extend(calls);
            if ev.get("usageMetadata").is_some() {
                self.usage = parse_usage(&ev["usageMetadata"]);
            }
            // Keep the verdict-bearing fields of the latest chunk (finish reason, block reason).
            if ev["candidates"][0]["finishReason"].is_string() || ev.get("promptFeedback").is_some()
            {
                self.last = ev;
            }
        }
        events
    }

    /// Tool calls assembled from the stream.
    pub fn tool_calls(&self) -> Vec<ToolCall> {
        self.calls.clone()
    }

    /// The refusal or cut-off the stream ended with, if any; an empty stream is an error.
    pub fn finish(&self, wants_json: bool) -> Result<(), ProviderError> {
        if !self.any && refusal(&self.last).is_none() {
            return Err(ProviderError::Transport("the stream ended early".into()));
        }
        check_finish(&self.last, wants_json)
    }
}

#[async_trait]
impl LlmProvider for Gemini {
    fn id(&self) -> &str {
        "gemini"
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
        let resp = self
            .post(&format!("/models/{}:generateContent", req.model), &body)
            .await?;
        let parsed: Value = resp
            .json()
            .await
            .map_err(|_| ProviderError::Transport("unreadable reply".into()))?;
        parse_response(&parsed, req.response_schema.is_some())
    }

    async fn stream(&self, req: ChatRequest, tx: Sender<Delta>) -> Result<Usage, ProviderError> {
        let body = build_body(&req)?;
        let mut resp = self
            .post(
                &format!("/models/{}:streamGenerateContent?alt=sse", req.model),
                &body,
            )
            .await?;
        let mut state = StreamState::default();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| ProviderError::Transport(e.without_url().to_string()))?
        {
            let events = state.push(&chunk);
            if let Some(err) = events.error {
                return Err(err);
            }
            for text in events.text {
                if tx.send(Delta::Text(text)).await.is_err() {
                    // The receiver is gone: the user stopped. Dropping `resp` closes the connection.
                    return Err(ProviderError::Cancelled);
                }
            }
        }
        state.finish(req.response_schema.is_some())?;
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

    fn request() -> ChatRequest {
        ChatRequest {
            model: "gemini-2.5-flash".into(),
            system: vec![
                SystemBlock {
                    text: "rules".into(),
                    cacheable: true,
                },
                SystemBlock {
                    text: "project".into(),
                    cacheable: false,
                },
            ],
            messages: vec![Message {
                role: Role::User,
                content: "topic".into(),
            }],
            max_output_tokens: 300,
            ..ChatRequest::default()
        }
    }

    #[test]
    fn the_body_keeps_system_order_and_sends_no_sampling_or_cache_markers() {
        let b = build_body(&request()).expect("body");
        assert_eq!(b["systemInstruction"]["parts"][0]["text"], "rules");
        assert_eq!(b["systemInstruction"]["parts"][1]["text"], "project");
        assert_eq!(
            b["contents"][0],
            json!({ "role": "user", "parts": [{ "text": "topic" }] })
        );
        assert_eq!(b["generationConfig"]["maxOutputTokens"], 300);
        assert!(b["generationConfig"].get("temperature").is_none());
        assert!(b.get("cachedContent").is_none());
    }

    #[test]
    fn schema_and_tools_use_the_json_schema_fields() {
        let mut r = request();
        r.response_schema = Some(json!({ "type": "object" }));
        r.tools = vec![ToolSpec {
            name: "t".into(),
            description: "d".into(),
            input_schema: json!({ "type": "object" }),
        }];
        r.messages.push(Message {
            role: Role::Assistant,
            content: "a".into(),
        });
        let b = build_body(&r).expect("body");
        assert_eq!(
            b["generationConfig"]["responseMimeType"],
            "application/json"
        );
        assert_eq!(
            b["generationConfig"]["responseJsonSchema"]["type"],
            "object"
        );
        assert_eq!(
            b["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"]["type"],
            "object"
        );
        assert_eq!(b["contents"][1]["role"], "model");
    }

    #[test]
    fn tool_messages_and_a_leading_assistant_turn_are_refused() {
        let mut r = request();
        r.messages = vec![Message {
            role: Role::Tool,
            content: "x".into(),
        }];
        assert!(matches!(build_body(&r), Err(ProviderError::Unsupported(_))));
        r.messages = vec![Message {
            role: Role::Assistant,
            content: "x".into(),
        }];
        assert!(matches!(build_body(&r), Err(ProviderError::Unsupported(_))));
    }

    #[test]
    fn usage_subtracts_cached_tokens_and_counts_thinking_as_output() {
        let u = parse_usage(
            &json!({ "promptTokenCount": 1000, "cachedContentTokenCount": 800,
            "candidatesTokenCount": 40, "thoughtsTokenCount": 60, "totalTokenCount": 1100 }),
        );
        assert_eq!(
            (u.input_tokens, u.cached_input_tokens, u.output_tokens),
            (200, 800, 100)
        );
        assert_eq!(u.total(), 1100);
    }

    #[test]
    fn replies_skip_thoughts_and_read_tool_calls() {
        let ok = json!({ "candidates": [{ "finishReason": "STOP", "content": { "parts": [
            { "text": "plan", "thought": true },
            { "text": "{\"a\":" }, { "text": "1}" },
            { "functionCall": { "name": "list", "args": { "x": 1 } } } ] } }],
            "usageMetadata": { "promptTokenCount": 5, "candidatesTokenCount": 2 } });
        let r = parse_response(&ok, false).expect("ok");
        assert_eq!(r.text, "{\"a\":1}");
        assert_eq!(
            (r.tool_calls[0].name.as_str(), &r.tool_calls[0].arguments),
            ("list", &json!({ "x": 1 }))
        );
    }

    #[test]
    fn blocks_and_cutoffs_are_typed() {
        let blocked = json!({ "promptFeedback": { "blockReason": "SAFETY" } });
        assert!(
            matches!(parse_response(&blocked, false), Err(ProviderError::Refused { category: Some(c) }) if c == "safety")
        );
        let stopped = json!({ "candidates": [{ "finishReason": "PROHIBITED_CONTENT" }] });
        assert!(matches!(
            parse_response(&stopped, false),
            Err(ProviderError::Refused { .. })
        ));
        let cut = json!({ "candidates": [{ "finishReason": "MAX_TOKENS", "content": { "parts": [{ "text": "{\"a\"" }] } }] });
        assert!(matches!(
            parse_response(&cut, true),
            Err(ProviderError::Schema(_))
        ));
        assert!(parse_response(&cut, false).is_ok());
        assert!(matches!(
            parse_response(&json!({}), false),
            Err(ProviderError::Transport(_))
        ));
    }

    #[test]
    fn errors_are_typed() {
        let m =
            |s: u16, body: &str| map_error(StatusCode::from_u16(s).expect("status"), Some(3), body);
        assert!(matches!(m(401, ""), ProviderError::Auth { .. }));
        assert!(matches!(m(403, ""), ProviderError::Auth { .. }));
        assert!(matches!(
            m(
                400,
                r#"{"error":{"message":"API key not valid. Please pass a valid API key."}}"#
            ),
            ProviderError::Auth { .. }
        ));
        assert!(matches!(
            m(429, ""),
            ProviderError::RateLimited {
                retry_after_secs: Some(3),
                ..
            }
        ));
        assert!(matches!(
            m(
                400,
                r#"{"error":{"message":"input token count exceeds the maximum"}}"#
            ),
            ProviderError::ContextTooLong
        ));
        assert!(matches!(m(503, ""), ProviderError::Transport(t) if t.contains("overloaded")));
    }

    #[test]
    fn the_stream_is_assembled_across_arbitrary_chunk_boundaries() {
        let sse = concat!(
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hel\"}]}}],\"usageMetadata\":{\"promptTokenCount\":25,\"candidatesTokenCount\":1}}\r\n\r\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"lo\"},{\"functionCall\":{\"name\":\"list\",\"args\":{\"a\":1}}}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":25,\"cachedContentTokenCount\":10,\"candidatesTokenCount\":15}}\r\n\r\n"
        );
        let mut s = StreamState::default();
        let mut text = String::new();
        for piece in sse.as_bytes().chunks(13) {
            text.extend(s.push(piece).text);
        }
        assert_eq!(text, "Hello");
        assert_eq!(s.tool_calls()[0].arguments, json!({ "a": 1 }));
        assert_eq!(
            (
                s.usage.input_tokens,
                s.usage.cached_input_tokens,
                s.usage.output_tokens
            ),
            (15, 10, 15)
        );
        assert!(s.finish(false).is_ok());
        assert!(StreamState::default().finish(false).is_err());
    }

    #[test]
    fn the_key_is_hidden_and_never_goes_over_plain_http_off_this_computer() {
        let mut c = Config::new("AIza-very-secret".into());
        assert!(!format!("{c:?}").contains("very-secret"));
        c.base_url = "http://example.com/v1beta".into();
        assert!(Gemini::new(c.clone()).is_err());
        c.base_url = "http://127.0.0.1:9/v1beta".into();
        assert!(Gemini::new(c).is_ok());
    }
}
