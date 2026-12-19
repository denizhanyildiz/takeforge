//! Contract tests of the Gemini adapter against a scripted fake server (TF-00057): the same
//! behaviours as the other adapters in Gemini's wire format, plus blocked prompts and cache-hit
//! accounting.

mod common;

use std::time::Duration;

use common::{serve, Reply};
use serde_json::{json, Value};
use takeforge_providers::gemini::{Config, Gemini};
use takeforge_providers::{
    ChatRequest, Delta, LlmProvider, Message, ProviderError, Role, SystemBlock,
};

fn adapter(base_url: String) -> Gemini {
    Gemini::new(Config {
        base_url,
        api_key: "AIza-test-123".into(),
        timeout: Duration::from_secs(10),
        retry_base: Duration::ZERO,
        max_context_tokens: 1_000_000,
    })
    .expect("adapter")
}

fn request() -> ChatRequest {
    ChatRequest {
        model: "gemini-2.5-flash".into(),
        system: vec![SystemBlock {
            text: "rules".into(),
            cacheable: true,
        }],
        messages: vec![Message {
            role: Role::User,
            content: "How to peel a pomegranate".into(),
        }],
        max_output_tokens: 100,
        ..ChatRequest::default()
    }
}

const OK: &str = r#"{"candidates":[{"finishReason":"STOP","content":{"role":"model","parts":[{"text":"Hi"}]}}],"usageMetadata":{"promptTokenCount":1000,"cachedContentTokenCount":800,"candidatesTokenCount":3,"thoughtsTokenCount":7}}"#;

fn body_of(raw: &str) -> Value {
    serde_json::from_str(raw.split("\r\n\r\n").nth(1).expect("body")).expect("json")
}

#[tokio::test]
async fn path_key_header_body_and_cache_accounting() {
    let fake = serve(vec![Reply::json(200, OK)]).await;
    let r = adapter(fake.base_url())
        .complete(request())
        .await
        .expect("reply");
    assert_eq!(r.text, "Hi");
    assert_eq!(
        (
            r.usage.input_tokens,
            r.usage.cached_input_tokens,
            r.usage.output_tokens
        ),
        (200, 800, 10)
    );
    let seen = fake.seen();
    assert!(seen[0].starts_with("POST /v1/models/gemini-2.5-flash:generateContent "));
    // The key travels in a header, never in the URL.
    assert!(!seen[0].lines().next().unwrap_or_default().contains("AIza"));
    assert!(seen[0]
        .to_ascii_lowercase()
        .contains("x-goog-api-key: aiza-test-123"));
    assert_eq!(
        body_of(&seen[0])["systemInstruction"]["parts"][0]["text"],
        "rules"
    );
}

#[tokio::test]
async fn a_tool_call_and_a_schema_request() {
    let tool = r#"{"candidates":[{"finishReason":"STOP","content":{"parts":[{"functionCall":{"name":"check_topic","args":{"topic":"x"}}}]}}],"usageMetadata":{"promptTokenCount":1,"candidatesTokenCount":1}}"#;
    let json_ok = r#"{"candidates":[{"finishReason":"STOP","content":{"parts":[{"text":"{\"title\":\"T\"}"}]}}],"usageMetadata":{"promptTokenCount":1,"candidatesTokenCount":1}}"#;
    let fake = serve(vec![Reply::json(200, tool), Reply::json(200, json_ok)]).await;
    let a = adapter(fake.base_url());
    let r = a.complete(request()).await.expect("tool");
    assert_eq!(
        (r.tool_calls[0].name.as_str(), &r.tool_calls[0].arguments),
        ("check_topic", &json!({ "topic": "x" }))
    );
    let mut req = request();
    req.response_schema = Some(json!({ "type": "object" }));
    assert_eq!(
        a.complete(req).await.expect("json").text,
        "{\"title\":\"T\"}"
    );
    let sent = body_of(&fake.seen()[1]);
    assert_eq!(
        sent["generationConfig"]["responseMimeType"],
        "application/json"
    );
    assert_eq!(
        sent["generationConfig"]["responseJsonSchema"]["type"],
        "object"
    );
}

#[tokio::test]
async fn blocked_prompts_safety_stops_and_cutoffs_are_typed() {
    let blocked = r#"{"promptFeedback":{"blockReason":"PROHIBITED_CONTENT"}}"#;
    let safety = r#"{"candidates":[{"finishReason":"SAFETY"}]}"#;
    let cut =
        r#"{"candidates":[{"finishReason":"MAX_TOKENS","content":{"parts":[{"text":"{\"a\""}]}}]}"#;
    let fake = serve(vec![
        Reply::json(200, blocked),
        Reply::json(200, safety),
        Reply::json(200, cut),
    ])
    .await;
    let a = adapter(fake.base_url());
    assert!(
        matches!(a.complete(request()).await, Err(ProviderError::Refused { category: Some(c) }) if c == "prohibited_content")
    );
    assert!(matches!(
        a.complete(request()).await,
        Err(ProviderError::Refused { .. })
    ));
    let mut req = request();
    req.response_schema = Some(json!({ "type": "object" }));
    assert!(matches!(
        a.complete(req).await,
        Err(ProviderError::Schema(_))
    ));
}

#[tokio::test]
async fn auth_is_typed_never_retried_and_never_echoes_the_key() {
    let fake = serve(vec![Reply::json(
        403,
        r#"{"error":{"code":403,"message":"denied","status":"PERMISSION_DENIED"}}"#,
    )])
    .await;
    let err = adapter(fake.base_url())
        .complete(request())
        .await
        .expect_err("403");
    assert!(matches!(err, ProviderError::Auth { .. }));
    assert!(!err.to_string().contains("AIza-test-123"));
    assert_eq!(fake.seen().len(), 1);
}

#[tokio::test]
async fn overload_and_rate_limit_are_retried_then_succeed() {
    let fake = serve(vec![
        Reply::json(
            503,
            r#"{"error":{"code":503,"message":"overloaded","status":"UNAVAILABLE"}}"#,
        ),
        Reply::json(429, "{}").with_header("retry-after", "0"),
        Reply::json(200, OK),
    ])
    .await;
    assert_eq!(
        adapter(fake.base_url())
            .complete(request())
            .await
            .expect("third time")
            .text,
        "Hi"
    );
    assert_eq!(fake.seen().len(), 3);
}

#[tokio::test]
async fn retries_stop_after_two_and_a_bad_request_is_not_retried() {
    let fake = serve(vec![
        Reply::json(500, "{}"),
        Reply::json(500, "{}"),
        Reply::json(500, "{}"),
        Reply::json(200, OK),
    ])
    .await;
    assert!(matches!(
        adapter(fake.base_url()).complete(request()).await,
        Err(ProviderError::Transport(_))
    ));
    assert_eq!(fake.seen().len(), 3);

    let fake = serve(vec![Reply::json(400, r#"{"error":{"code":400,"message":"input token count exceeds the maximum number of tokens"}}"#), Reply::json(200, OK)]).await;
    assert!(matches!(
        adapter(fake.base_url()).complete(request()).await,
        Err(ProviderError::ContextTooLong)
    ));
    assert_eq!(fake.seen().len(), 1);
}

const STREAM: &str = concat!(
    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hel\"}]}}],\"usageMetadata\":{\"promptTokenCount\":25,\"candidatesTokenCount\":1}}\r\n\r\n",
    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"lo\"},{\"functionCall\":{\"name\":\"list\",\"args\":{}}}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":25,\"cachedContentTokenCount\":10,\"candidatesTokenCount\":15}}\r\n\r\n"
);

#[tokio::test]
async fn streaming_delivers_text_tool_calls_and_final_usage() {
    let fake = serve(vec![Reply::sse(STREAM)]).await;
    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    let usage = adapter(fake.base_url())
        .stream(request(), tx)
        .await
        .expect("stream");
    let (mut text, mut calls) = (String::new(), 0);
    while let Some(d) = rx.recv().await {
        match d {
            Delta::Text(t) => text.push_str(&t),
            Delta::ToolCall(_) => calls += 1,
        }
    }
    assert_eq!((text.as_str(), calls), ("Hello", 1));
    assert_eq!(
        (
            usage.input_tokens,
            usage.cached_input_tokens,
            usage.output_tokens
        ),
        (15, 10, 15)
    );
    assert!(fake.seen()[0]
        .starts_with("POST /v1/models/gemini-2.5-flash:streamGenerateContent?alt=sse "));
}

#[tokio::test]
async fn a_mid_stream_error_and_an_empty_stream_are_errors() {
    let failing = "data: {\"error\":{\"code\":503,\"message\":\"overloaded\",\"status\":\"UNAVAILABLE\"}}\r\n\r\n";
    let fake = serve(vec![Reply::sse(failing), Reply::sse("")]).await;
    let a = adapter(fake.base_url());
    let (tx, _rx) = tokio::sync::mpsc::channel(4);
    assert!(
        matches!(a.stream(request(), tx).await, Err(ProviderError::Transport(t)) if t.contains("overloaded"))
    );
    let (tx, _rx) = tokio::sync::mpsc::channel(4);
    assert!(
        matches!(a.stream(request(), tx).await, Err(ProviderError::Transport(t)) if t.contains("ended early"))
    );
}

#[tokio::test]
async fn closing_the_receiver_cancels_the_stream() {
    let fake = serve(vec![Reply::sse(STREAM)]).await;
    let (tx, rx) = tokio::sync::mpsc::channel(1);
    drop(rx);
    assert!(matches!(
        adapter(fake.base_url()).stream(request(), tx).await,
        Err(ProviderError::Cancelled)
    ));
}

#[tokio::test]
async fn listing_models_doubles_as_the_key_test() {
    let fake = serve(vec![
        Reply::json(200, r#"{"models":[{"name":"models/gemini-2.5-flash","supportedGenerationMethods":["generateContent"]},{"name":"models/embedding-001","supportedGenerationMethods":["embedContent"]}]}"#),
        Reply::json(400, r#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","status":"INVALID_ARGUMENT"}}"#),
    ])
    .await;
    let a = adapter(fake.base_url());
    assert_eq!(
        a.list_models().await.expect("models"),
        vec!["gemini-2.5-flash".to_string()]
    );
    assert!(fake.seen()[0].starts_with("GET /v1/models?pageSize=1000"));
    assert!(matches!(
        a.list_models().await,
        Err(ProviderError::Auth { .. })
    ));
}
