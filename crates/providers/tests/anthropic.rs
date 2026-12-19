//! Contract tests of the Anthropic adapter against a scripted fake server (TF-00056). The same
//! behaviours as `openai_compat.rs` (text, tools, schema, errors, retries, streaming, key test),
//! in Anthropic's wire format, plus cache accounting and refusals.

mod common;

use std::time::Duration;

use common::{serve, Reply};
use serde_json::{json, Value};
use takeforge_providers::anthropic::{Anthropic, Config};
use takeforge_providers::{
    ChatRequest, Delta, LlmProvider, Message, ProviderError, Role, SystemBlock,
};

fn adapter(base_url: String) -> Anthropic {
    Anthropic::new(Config {
        base_url,
        api_key: "sk-ant-test-123".into(),
        timeout: Duration::from_secs(10),
        retry_base: Duration::ZERO,
        max_context_tokens: 200_000,
    })
    .expect("adapter")
}

fn request() -> ChatRequest {
    ChatRequest {
        model: "claude-haiku-5-5".into(),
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

const OK: &str = r#"{"id":"msg_1","type":"message","role":"assistant","stop_reason":"end_turn","content":[{"type":"text","text":"Hi"}],"usage":{"input_tokens":10,"cache_read_input_tokens":800,"cache_creation_input_tokens":300,"output_tokens":3}}"#;

fn body_of(raw: &str) -> Value {
    serde_json::from_str(raw.split("\r\n\r\n").nth(1).expect("body")).expect("json")
}

#[tokio::test]
async fn headers_body_and_cache_accounting() {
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
            r.usage.cache_write_tokens,
            r.usage.output_tokens
        ),
        (10, 800, 300, 3)
    );
    let seen = fake.seen();
    assert!(seen[0].starts_with("POST /v1/messages "));
    let lower = seen[0].to_ascii_lowercase();
    assert!(lower.contains("x-api-key: sk-ant-test-123"));
    assert!(lower.contains("anthropic-version: 2026-10-21"));
    let body = body_of(&seen[0]);
    assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
    assert_eq!(body["max_tokens"], 100);
}

#[tokio::test]
async fn a_tool_call_and_a_schema_request() {
    let tool = r#"{"stop_reason":"tool_use","content":[{"type":"tool_use","id":"toolu_1","name":"check_topic","input":{"topic":"x"}}],"usage":{"input_tokens":1,"output_tokens":1}}"#;
    let json_ok = r#"{"stop_reason":"end_turn","content":[{"type":"text","text":"{\"title\":\"T\"}"}],"usage":{"input_tokens":1,"output_tokens":1}}"#;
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
    assert_eq!(
        body_of(&fake.seen()[1])["output_config"]["format"]["type"],
        "json_schema"
    );
}

#[tokio::test]
async fn refusals_and_cut_off_schema_replies_are_typed() {
    let refusal = r#"{"stop_reason":"refusal","stop_details":{"type":"refusal","category":"cyber"},"content":[],"usage":{"input_tokens":1,"output_tokens":0}}"#;
    let cut = r#"{"stop_reason":"max_tokens","content":[{"type":"text","text":"{\"a\""}],"usage":{"input_tokens":1,"output_tokens":9}}"#;
    let fake = serve(vec![Reply::json(200, refusal), Reply::json(200, cut)]).await;
    let a = adapter(fake.base_url());
    assert!(
        matches!(a.complete(request()).await, Err(ProviderError::Refused { category: Some(c) }) if c == "cyber")
    );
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
        401,
        r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
    )])
    .await;
    let err = adapter(fake.base_url())
        .complete(request())
        .await
        .expect_err("401");
    assert!(matches!(err, ProviderError::Auth { .. }));
    assert!(!err.to_string().contains("sk-ant-test-123"));
    assert_eq!(fake.seen().len(), 1);
}

#[tokio::test]
async fn overload_and_rate_limit_are_retried_then_succeed() {
    let fake = serve(vec![
        Reply::json(
            529,
            r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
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
async fn retries_stop_after_two_and_x_should_retry_false_stops_at_once() {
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

    let fake = serve(vec![
        Reply::json(500, "{}").with_header("x-should-retry", "false"),
        Reply::json(200, OK),
    ])
    .await;
    assert!(adapter(fake.base_url()).complete(request()).await.is_err());
    assert_eq!(fake.seen().len(), 1);
}

#[tokio::test]
async fn a_spend_limit_429_and_a_bad_request_are_not_retried() {
    let spend = r#"{"type":"error","error":{"type":"rate_limit_error","message":"limit","details":{"error_code":"enforced_spend_limit_reached"}}}"#;
    let fake = serve(vec![Reply::json(429, spend), Reply::json(200, OK)]).await;
    let err = adapter(fake.base_url())
        .complete(request())
        .await
        .expect_err("spend");
    assert!(
        matches!(&err, ProviderError::Transport(t) if t.contains("spend limit")),
        "{err}"
    );
    assert_eq!(fake.seen().len(), 1);

    let fake = serve(vec![Reply::json(400, r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 300000 tokens > 200000 maximum"}}"#), Reply::json(200, OK)]).await;
    assert!(matches!(
        adapter(fake.base_url()).complete(request()).await,
        Err(ProviderError::ContextTooLong)
    ));
    assert_eq!(fake.seen().len(), 1);
}

const STREAM: &str = concat!(
    "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":25,\"cache_read_input_tokens\":100,\"cache_creation_input_tokens\":0,\"output_tokens\":1}}}\n\n",
    "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hel\"}}\n\n",
    "event: ping\ndata: {\"type\":\"ping\"}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"lo\"}}\n\n",
    "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"list\",\"input\":{}}}\n\n",
    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{}\"}}\n\n",
    "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":15}}\n\n",
    "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
);

#[tokio::test]
async fn streaming_delivers_text_tool_calls_and_cumulative_usage() {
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
        (25, 100, 15)
    );
    assert_eq!(body_of(&fake.seen()[0])["stream"], true);
}

#[tokio::test]
async fn a_mid_stream_error_event_and_a_truncated_stream_are_errors() {
    let overloaded = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\nevent: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n";
    let truncated = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n";
    let fake = serve(vec![Reply::sse(overloaded), Reply::sse(truncated)]).await;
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
        Reply::json(200, r#"{"data":[{"id":"claude-opus-5-5","type":"model"},{"id":"claude-haiku-5-5","type":"model"}],"has_more":false}"#),
        Reply::json(401, "{}"),
    ])
    .await;
    let a = adapter(fake.base_url());
    assert_eq!(
        a.list_models().await.expect("models"),
        vec![
            "claude-opus-5-5".to_string(),
            "claude-haiku-5-5".to_string()
        ]
    );
    let seen = fake.seen();
    assert!(seen[0].starts_with("GET /v1/models"));
    assert!(seen[0]
        .to_ascii_lowercase()
        .contains("x-api-key: sk-ant-test-123"));
    assert!(matches!(
        a.list_models().await,
        Err(ProviderError::Auth { .. })
    ));
}
