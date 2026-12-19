//! Contract tests of the OpenAI-compatible adapter against a scripted fake server (TF-00055).

mod common;

use std::time::Duration;

use common::{serve, Reply};
use serde_json::{json, Value};
use takeforge_providers::openai::{Config, OpenAiCompat, TokenParam};
use takeforge_providers::{
    ChatRequest, Delta, LlmProvider, Message, ProviderError, Role, SystemBlock,
};

fn adapter(base_url: String, key: Option<&str>) -> OpenAiCompat {
    OpenAiCompat::new(Config {
        id: "fake".into(),
        base_url,
        api_key: key.map(str::to_owned),
        token_param: TokenParam::MaxTokens,
        timeout: Duration::from_secs(10),
        // No real waiting between retries in tests.
        retry_base: Duration::ZERO,
        max_context_tokens: 4096,
    })
    .expect("adapter")
}

fn request() -> ChatRequest {
    ChatRequest {
        model: "m".into(),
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

const OK: &str = r#"{"choices":[{"message":{"content":"Hi"}}],"usage":{"prompt_tokens":50,"completion_tokens":3,"prompt_tokens_details":{"cached_tokens":40}}}"#;

#[tokio::test]
async fn plain_text_with_usage_and_the_key_in_the_header() {
    let fake = serve(vec![Reply::json(200, OK)]).await;
    let a = adapter(fake.base_url(), Some("sk-test-123"));
    let r = a.complete(request()).await.expect("reply");
    assert_eq!(r.text, "Hi");
    assert_eq!(
        (
            r.usage.input_tokens,
            r.usage.cached_input_tokens,
            r.usage.output_tokens
        ),
        (10, 40, 3)
    );
    let seen = fake.seen();
    assert!(seen[0].starts_with("POST /v1/chat/completions"));
    assert!(seen[0]
        .to_ascii_lowercase()
        .contains("authorization: bearer sk-test-123"));
    let body: Value =
        serde_json::from_str(seen[0].split("\r\n\r\n").nth(1).expect("body")).expect("json");
    assert_eq!(body["max_tokens"], 100);
    assert_eq!(body["messages"][0]["content"], "rules");
}

#[tokio::test]
async fn a_local_server_gets_no_authorization_header() {
    let fake = serve(vec![Reply::json(200, OK)]).await;
    adapter(fake.base_url(), None)
        .complete(request())
        .await
        .expect("reply");
    assert!(!fake.seen()[0]
        .to_ascii_lowercase()
        .contains("authorization"));
}

#[tokio::test]
async fn a_tool_call_comes_back_parsed() {
    let body = r#"{"choices":[{"message":{"content":"","tool_calls":[{"id":"c1","function":{"name":"check_topic","arguments":"{\"topic\":\"x\"}"}}]}}]}"#;
    let fake = serve(vec![Reply::json(200, body)]).await;
    let r = adapter(fake.base_url(), None)
        .complete(request())
        .await
        .expect("reply");
    assert_eq!(r.tool_calls[0].name, "check_topic");
    assert_eq!(r.tool_calls[0].arguments, json!({ "topic": "x" }));
}

#[tokio::test]
async fn schema_json_is_requested_and_prose_is_rejected() {
    let good = r#"{"choices":[{"message":{"content":"{\"title\":\"T\"}"}}]}"#;
    let prose = r#"{"choices":[{"message":{"content":"Sure, here it is"}}]}"#;
    let fake = serve(vec![Reply::json(200, good), Reply::json(200, prose)]).await;
    let a = adapter(fake.base_url(), None);
    let mut req = request();
    req.response_schema = Some(json!({ "type": "object" }));
    assert_eq!(
        a.complete(req.clone()).await.expect("json").text,
        "{\"title\":\"T\"}"
    );
    assert!(fake.seen()[0].contains("json_schema"));
    assert!(matches!(
        a.complete(req).await,
        Err(ProviderError::Schema(_))
    ));
}

#[tokio::test]
async fn auth_errors_are_typed_and_not_retried() {
    let fake = serve(vec![Reply::json(
        401,
        r#"{"error":{"message":"bad key sk-test-123"}}"#,
    )])
    .await;
    let err = adapter(fake.base_url(), Some("sk-test-123"))
        .complete(request())
        .await
        .expect_err("401");
    assert!(matches!(err, ProviderError::Auth { .. }));
    assert!(
        !err.to_string().contains("sk-test-123"),
        "errors never echo a key"
    );
    assert_eq!(fake.seen().len(), 1);
}

#[tokio::test]
async fn a_rate_limit_is_retried_then_succeeds() {
    let fake = serve(vec![
        Reply::json(429, "{}").with_header("retry-after", "0"),
        Reply::json(503, "{}"),
        Reply::json(200, OK),
    ])
    .await;
    let r = adapter(fake.base_url(), None)
        .complete(request())
        .await
        .expect("third time");
    assert_eq!(r.text, "Hi");
    assert_eq!(fake.seen().len(), 3);
}

#[tokio::test]
async fn retries_stop_after_two() {
    let fake = serve(vec![
        Reply::json(429, "{}").with_header("retry-after", "0"),
        Reply::json(429, "{}").with_header("retry-after", "0"),
        Reply::json(429, "{}").with_header("retry-after", "9"),
        Reply::json(200, OK),
    ])
    .await;
    let err = adapter(fake.base_url(), None)
        .complete(request())
        .await
        .expect_err("limited");
    assert!(matches!(
        err,
        ProviderError::RateLimited {
            retry_after_secs: Some(9),
            ..
        }
    ));
    assert_eq!(fake.seen().len(), 3, "first try plus two retries");
}

#[tokio::test]
async fn a_too_long_request_is_its_own_error() {
    let fake = serve(vec![Reply::json(
        400,
        r#"{"error":{"code":"context_length_exceeded","message":"too long"}}"#,
    )])
    .await;
    let err = adapter(fake.base_url(), None)
        .complete(request())
        .await
        .expect_err("400");
    assert!(matches!(err, ProviderError::ContextTooLong));
    assert_eq!(fake.seen().len(), 1);
}

#[tokio::test]
async fn nothing_listening_is_a_transport_error() {
    let port = {
        let l = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        l.local_addr().expect("addr").port()
    };
    let err = adapter(format!("http://127.0.0.1:{port}/v1"), None)
        .complete(request())
        .await
        .expect_err("down");
    assert!(matches!(err, ProviderError::Transport(_)));
}

#[tokio::test]
async fn streaming_delivers_text_tool_calls_and_usage() {
    let sse = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"list\",\"arguments\":\"{}\"}}]}}]}\n\n",
        "data: {\"usage\":{\"prompt_tokens\":9,\"completion_tokens\":2}}\n\n",
        "data: [DONE]\n\n"
    );
    let fake = serve(vec![Reply::sse(sse)]).await;
    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    let usage = adapter(fake.base_url(), None)
        .stream(request(), tx)
        .await
        .expect("stream");
    let mut text = String::new();
    let mut calls = 0;
    while let Some(d) = rx.recv().await {
        match d {
            Delta::Text(t) => text.push_str(&t),
            Delta::ToolCall(_) => calls += 1,
        }
    }
    assert_eq!((text.as_str(), calls), ("Hello", 1));
    assert_eq!((usage.input_tokens, usage.output_tokens), (9, 2));
    assert!(fake.seen()[0].contains("\"stream\":true"));
}

#[tokio::test]
async fn closing_the_receiver_cancels_the_stream() {
    let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"x\"}}]}\n\ndata: [DONE]\n\n";
    let fake = serve(vec![Reply::sse(sse)]).await;
    let (tx, rx) = tokio::sync::mpsc::channel(1);
    drop(rx);
    let err = adapter(fake.base_url(), None)
        .stream(request(), tx)
        .await
        .expect_err("cancelled");
    assert!(matches!(err, ProviderError::Cancelled));
}

#[tokio::test]
async fn listing_models_doubles_as_the_key_test() {
    let ok = r#"{"data":[{"id":"gpt-x"},{"id":"text-embedding-3"}]}"#;
    let fake = serve(vec![Reply::json(200, ok), Reply::json(401, "{}")]).await;
    let a = adapter(fake.base_url(), Some("sk-test-123"));
    assert_eq!(
        a.list_models().await.expect("models"),
        vec!["gpt-x".to_string()]
    );
    assert!(fake.seen()[0].starts_with("GET /v1/models"));
    assert!(matches!(
        a.list_models().await,
        Err(ProviderError::Auth { .. })
    ));
}
