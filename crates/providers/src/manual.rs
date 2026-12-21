//! The manual hand-off route (TF-00058): the user copies the prompt into their own chat app and
//! pastes the answer back.
//!
//! **Owns:** turning a [`ChatRequest`] into one copyable prompt, cleaning and validating the
//! pasted reply against the step's JSON Schema, and asking again (up to [`MAX_ATTEMPTS`]) when
//! the reply does not fit.
//! **Never:** shows a window (the UI implements [`Handoff`]), calls a network, or counts tokens
//! (usage is zero: the user's own chat app pays).
//! **Invariant:** a reply is returned only if it parsed as JSON and fit the schema, when one was
//! requested. A closed dialog is [`ProviderError::Cancelled`], never a hang.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::{Caps, ChatRequest, ChatResponse, LlmProvider, ProviderError, Role, Usage};

/// How many times the user is asked before the step fails with [`ProviderError::Schema`].
pub const MAX_ATTEMPTS: u32 = 3;

/// The screen side of the hand-off: shows the prompt, waits for the pasted reply.
#[async_trait]
pub trait Handoff: Send + Sync {
    /// Show `prompt` (with a Copy button) and return what the user pastes back. `problem` is why
    /// the previous reply was rejected, so the screen can say it. Return
    /// [`ProviderError::Cancelled`] when the user closes the dialog.
    async fn exchange(&self, prompt: &str, problem: Option<&str>) -> Result<String, ProviderError>;
}

/// The `manual` provider.
pub struct Manual {
    channel: Arc<dyn Handoff>,
}

impl Manual {
    /// A provider that asks the user through `channel`.
    pub fn new(channel: Arc<dyn Handoff>) -> Self {
        Self { channel }
    }
}

#[async_trait]
impl LlmProvider for Manual {
    fn id(&self) -> &str {
        "manual"
    }

    fn caps(&self) -> Caps {
        Caps {
            tools: false,
            // Not native, but the adapter validates, so callers can rely on it.
            json_schema: true,
            vision: false,
            prompt_cache: false,
            max_context_tokens: 200_000,
        }
    }

    async fn complete(&self, req: ChatRequest) -> Result<ChatResponse, ProviderError> {
        if !req.tools.is_empty() {
            return Err(ProviderError::Unsupported("tools"));
        }
        let prompt = build_prompt(&req);
        let mut problem: Option<String> = None;
        for _ in 0..MAX_ATTEMPTS {
            let pasted = self.channel.exchange(&prompt, problem.as_deref()).await?;
            match accept(&pasted, req.response_schema.as_ref()) {
                Ok(text) => {
                    return Ok(ChatResponse {
                        text,
                        tool_calls: Vec::new(),
                        usage: Usage::default(),
                    })
                }
                Err(why) => problem = Some(why),
            }
        }
        Err(ProviderError::Schema(problem.unwrap_or_default()))
    }
}

/// The one text the user copies: system blocks, then the messages, then the schema rule.
fn build_prompt(req: &ChatRequest) -> String {
    let mut parts: Vec<String> = req.system.iter().map(|b| b.text.clone()).collect();
    for m in &req.messages {
        parts.push(match m.role {
            Role::User => m.content.clone(),
            Role::Assistant => format!("Earlier answer:\n{}", m.content),
            Role::Tool => format!("Tool result:\n{}", m.content),
        });
    }
    if let Some(schema) = &req.response_schema {
        let pretty = serde_json::to_string_pretty(schema).unwrap_or_default();
        parts.push(format!(
            "Reply with only one JSON value that follows this JSON Schema. No other text.\n{pretty}"
        ));
    }
    parts.join("\n\n")
}

/// Check a pasted reply. Without a schema the text passes as typed; with one it must be JSON
/// that fits. Chat apps wrap JSON in a ``` fence, so that is removed first.
fn accept(pasted: &str, schema: Option<&Value>) -> Result<String, String> {
    let Some(schema) = schema else {
        let text = pasted.trim();
        return if text.is_empty() {
            Err("the reply is empty".into())
        } else {
            Ok(text.to_string())
        };
    };
    let body = strip_fence(pasted);
    let value: Value =
        serde_json::from_str(&body).map_err(|e| format!("the reply is not valid JSON ({e})"))?;
    check(schema, &value, "reply")?;
    Ok(body)
}

/// The inside of the first ``` fence if there is one, else the trimmed text.
fn strip_fence(s: &str) -> String {
    let s = s.trim();
    if let Some(start) = s.find("```") {
        let after = &s[start + 3..];
        // Skip the language tag (`json`) up to the end of that line.
        let after = after.split_once('\n').map_or(after, |(_, rest)| rest);
        if let Some(end) = after.find("```") {
            return after[..end].trim().to_string();
        }
    }
    s.to_string()
}

/// Validate `v` against the JSON Schema subset Takeforge's packs use: `type`, `enum`,
/// `properties`, `required`, `additionalProperties: false`, `items`, `minItems`, `maxItems`.
// shortcut: other keywords (oneOf, $ref, pattern, ...) are ignored, so they pass; switch to the
// `jsonschema` crate when a pack schema needs them.
pub fn validate_schema(schema: &Value, v: &Value) -> Result<(), String> {
    check(schema, v, "reply")
}

fn check(schema: &Value, v: &Value, at: &str) -> Result<(), String> {
    if let Some(t) = schema.get("type") {
        let names: Vec<&str> = match t {
            Value::String(s) => vec![s.as_str()],
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        if !names.is_empty() && !names.iter().any(|n| is_type(n, v)) {
            return Err(format!("`{at}` should be {}", names.join(" or ")));
        }
    }
    if let Some(Value::Array(options)) = schema.get("enum") {
        if !options.contains(v) {
            return Err(format!("`{at}` is not one of the allowed values"));
        }
    }
    if let Some(obj) = v.as_object() {
        if let Some(Value::Array(req)) = schema.get("required") {
            for key in req.iter().filter_map(Value::as_str) {
                if !obj.contains_key(key) {
                    return Err(format!("`{at}` is missing `{key}`"));
                }
            }
        }
        let props = schema.get("properties").and_then(Value::as_object);
        for (key, val) in obj {
            match props.and_then(|p| p.get(key)) {
                Some(sub) => check(sub, val, &format!("{at}.{key}"))?,
                None if schema.get("additionalProperties") == Some(&Value::Bool(false)) => {
                    return Err(format!("`{at}` has an unexpected `{key}`"))
                }
                None => {}
            }
        }
    }
    if let Some(items) = v.as_array() {
        let len = items.len() as u64;
        if schema
            .get("minItems")
            .and_then(Value::as_u64)
            .is_some_and(|m| len < m)
        {
            return Err(format!("`{at}` has too few items"));
        }
        if schema
            .get("maxItems")
            .and_then(Value::as_u64)
            .is_some_and(|m| len > m)
        {
            return Err(format!("`{at}` has too many items"));
        }
        if let Some(sub) = schema.get("items") {
            for (i, item) in items.iter().enumerate() {
                check(sub, item, &format!("{at}[{i}]"))?;
            }
        }
    }
    Ok(())
}

fn is_type(name: &str, v: &Value) -> bool {
    match name {
        "string" => v.is_string(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|f| f.fract() == 0.0),
        "boolean" => v.is_boolean(),
        "object" => v.is_object(),
        "array" => v.is_array(),
        "null" => v.is_null(),
        _ => true,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;
    use crate::{Message, SystemBlock};

    /// Replies from a script; records the prompt and the problems it was shown.
    struct Script {
        replies: Mutex<Vec<Result<String, ProviderError>>>,
        seen: Mutex<Vec<(String, Option<String>)>>,
    }

    impl Script {
        fn new(replies: Vec<Result<String, ProviderError>>) -> Arc<Self> {
            Arc::new(Self {
                replies: Mutex::new(replies.into_iter().rev().collect()),
                seen: Mutex::default(),
            })
        }
    }

    #[async_trait]
    impl Handoff for Script {
        async fn exchange(
            &self,
            prompt: &str,
            problem: Option<&str>,
        ) -> Result<String, ProviderError> {
            self.seen
                .lock()
                .unwrap()
                .push((prompt.into(), problem.map(Into::into)));
            self.replies
                .lock()
                .unwrap()
                .pop()
                .unwrap_or(Err(ProviderError::Cancelled))
        }
    }

    fn request(schema: Option<Value>) -> ChatRequest {
        ChatRequest {
            system: vec![SystemBlock {
                text: "rules".into(),
                cacheable: true,
            }],
            messages: vec![Message {
                role: Role::User,
                content: "topic".into(),
            }],
            response_schema: schema,
            max_output_tokens: 100,
            ..ChatRequest::default()
        }
    }

    fn schema() -> Value {
        json!({"type":"object","required":["title","steps"],"additionalProperties":false,
            "properties":{"title":{"type":"string"},
                "steps":{"type":"array","minItems":1,"items":{"type":"string"}}}})
    }

    #[tokio::test]
    async fn fenced_reply_that_fits_is_accepted_and_prompt_has_rules_and_schema() {
        let ch = Script::new(vec![Ok(
            "Sure!\n```json\n{\"title\":\"a\",\"steps\":[\"b\"]}\n```".into(),
        )]);
        let r = Manual::new(ch.clone())
            .complete(request(Some(schema())))
            .await
            .unwrap();
        assert_eq!(r.text, "{\"title\":\"a\",\"steps\":[\"b\"]}");
        assert_eq!(r.usage.total(), 0);
        let seen = ch.seen.lock().unwrap();
        assert!(seen[0].0.starts_with("rules\n\ntopic"));
        assert!(seen[0].0.contains("\"required\""));
    }

    #[tokio::test]
    async fn bad_reply_is_rejected_then_the_user_is_asked_again_with_the_reason() {
        let ch = Script::new(vec![
            Ok("{\"title\":\"a\"}".into()),
            Ok("{\"title\":\"a\",\"steps\":[\"b\"]}".into()),
        ]);
        Manual::new(ch.clone())
            .complete(request(Some(schema())))
            .await
            .unwrap();
        let seen = ch.seen.lock().unwrap();
        assert_eq!(seen[0].1, None);
        assert_eq!(seen[1].1.as_deref(), Some("`reply` is missing `steps`"));
    }

    #[tokio::test]
    async fn three_bad_replies_fail_with_a_schema_error() {
        let bad = || Ok("{\"title\":1,\"steps\":[\"b\"]}".to_string());
        let ch = Script::new(vec![bad(), bad(), bad(), bad()]);
        let err = Manual::new(ch.clone())
            .complete(request(Some(schema())))
            .await
            .unwrap_err();
        assert!(
            matches!(err, ProviderError::Schema(m) if m.contains("`reply.title` should be string"))
        );
        assert_eq!(ch.seen.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn closed_dialog_is_cancelled_and_tools_are_unsupported() {
        let ch = Script::new(vec![Err(ProviderError::Cancelled)]);
        let err = Manual::new(ch).complete(request(None)).await.unwrap_err();
        assert!(matches!(err, ProviderError::Cancelled));
        let mut req = request(None);
        req.tools.push(crate::ToolSpec {
            name: "a__b".into(),
            description: String::new(),
            input_schema: json!({}),
        });
        let err = Manual::new(Script::new(vec![]))
            .complete(req)
            .await
            .unwrap_err();
        assert!(matches!(err, ProviderError::Unsupported("tools")));
    }

    #[test]
    fn validator_checks_extra_keys_enums_and_nested_items() {
        let s = schema();
        assert!(check(&s, &json!({"title":"a","steps":["b"],"x":1}), "r")
            .unwrap_err()
            .contains("unexpected `x`"));
        assert!(check(&s, &json!({"title":"a","steps":[]}), "r")
            .unwrap_err()
            .contains("too few"));
        assert!(check(&s, &json!({"title":"a","steps":["b",2]}), "r")
            .unwrap_err()
            .contains("steps[1]"));
        assert!(check(&json!({"enum":["x","y"]}), &json!("z"), "r").is_err());
        assert!(check(&json!({"type":"integer"}), &json!(3.0), "r").is_ok());
    }
}
