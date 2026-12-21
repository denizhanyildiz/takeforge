//! A local OpenAI-compatible server (Ollama, LM Studio) as a model route (TF-00022).
//!
//! **Owns:** finding a server on this computer, listing its models, and one chat-completion
//! round with tool calling (`/v1/chat/completions`, no streaming).
//! **Never:** leaves the machine (addresses are `127.0.0.1` only, so no TLS and no HTTP library
//! is needed), keeps a connection (one request per connection, closed after the reply), or runs
//! a tool (the caller does, behind its own permission decisions).
//! **Invariant:** every call has a deadline; a stopped server is an error, not a hang.

use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::ProviderError;

/// A server found on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// Name shown to the user.
    pub name: &'static str,
    /// Port on `127.0.0.1`.
    pub port: u16,
    /// Model ids the server offers.
    pub models: Vec<String>,
}

/// Where the known servers listen by default.
const KNOWN: [(&str, u16); 2] = [("Ollama", 11434), ("LM Studio", 1234)];

/// What the model said in one round.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Round {
    /// The text part of the reply.
    pub text: String,
    /// Tools the model wants run: `(call id, name, arguments)`.
    pub calls: Vec<(String, String, Value)>,
    /// The reply as a history entry, to send back with the tool results.
    pub message: Value,
}

fn transport(e: impl std::fmt::Display) -> ProviderError {
    ProviderError::Transport(e.to_string())
}

/// One HTTP/1.1 request to `127.0.0.1:port`; returns the status and the body.
async fn request(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&Value>,
    deadline: Duration,
) -> Result<(u16, Vec<u8>), ProviderError> {
    let payload = body.map(Value::to_string).unwrap_or_default();
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        payload.len()
    );
    let exchange = async {
        let mut socket = TcpStream::connect(("127.0.0.1", port)).await?;
        socket.write_all(head.as_bytes()).await?;
        socket.write_all(payload.as_bytes()).await?;
        let mut raw = Vec::new();
        socket.read_to_end(&mut raw).await?;
        Ok::<_, std::io::Error>(raw)
    };
    let raw = timeout(deadline, exchange)
        .await
        .map_err(|_| {
            ProviderError::Transport("the local model server did not answer in time".into())
        })?
        .map_err(transport)?;
    parse_response(&raw)
}

/// Split a raw HTTP response into status and (de-chunked) body.
fn parse_response(raw: &[u8]) -> Result<(u16, Vec<u8>), ProviderError> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| transport("incomplete reply from the local model server"))?;
    let head = String::from_utf8_lossy(&raw[..split]).to_ascii_lowercase();
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| transport("unreadable reply from the local model server"))?;
    let body = &raw[split + 4..];
    if !head.contains("transfer-encoding: chunked") {
        return Ok((status, body.to_vec()));
    }
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let line_end = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| transport("broken chunked reply"))?;
        let size = std::str::from_utf8(&rest[..line_end])
            .ok()
            .and_then(|s| usize::from_str_radix(s.split(';').next().unwrap_or("").trim(), 16).ok())
            .ok_or_else(|| transport("broken chunked reply"))?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Ok((status, out));
        }
        if rest.len() < size {
            return Err(transport("broken chunked reply"));
        }
        out.extend_from_slice(&rest[..size]);
        rest = rest.get(size + 2..).unwrap_or_default();
    }
}

/// The model ids of an `/v1/models` reply.
pub fn parse_models(body: &Value) -> Vec<String> {
    body["data"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|m| m["id"].as_str())
                // Embedding models cannot chat.
                .filter(|id| !id.contains("embed"))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Models offered on `port`, or `None` when nothing answers there.
pub async fn models(port: u16) -> Option<Vec<String>> {
    let (status, body) = request(port, "GET", "/v1/models", None, Duration::from_secs(2))
        .await
        .ok()?;
    if status != 200 {
        return None;
    }
    Some(parse_models(&serde_json::from_slice(&body).ok()?))
}

/// The known servers that answer now. Asked on demand, never on a timer.
pub async fn detect() -> Vec<Server> {
    let mut found = Vec::new();
    for (name, port) in KNOWN {
        if let Some(models) = models(port).await {
            found.push(Server { name, port, models });
        }
    }
    found
}

/// Read a chat-completion reply.
pub fn parse_round(body: &Value) -> Result<Round, ProviderError> {
    let message = &body["choices"][0]["message"];
    if !message.is_object() {
        let why = body["error"]["message"]
            .as_str()
            .or(body["error"].as_str())
            .unwrap_or("the reply had no message");
        return Err(transport(why));
    }
    let calls = message["tool_calls"]
        .as_array()
        .map(|list| {
            list.iter()
                .enumerate()
                .filter_map(|(i, call)| {
                    let name = call["function"]["name"].as_str()?.to_string();
                    let id = call["id"]
                        .as_str()
                        .map_or(format!("call_{i}"), str::to_string);
                    // The arguments come as JSON text (OpenAI) or already as an object (some servers).
                    let args = match &call["function"]["arguments"] {
                        Value::String(text) => serde_json::from_str(text).unwrap_or(json!({})),
                        other if other.is_object() => other.clone(),
                        _ => json!({}),
                    };
                    Some((id, name, args))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Round {
        text: message["content"].as_str().unwrap_or_default().to_string(),
        calls,
        message: message.clone(),
    })
}

/// One round: send `messages` (OpenAI shape) and the tools (`functions`, OpenAI shape).
pub async fn round(
    port: u16,
    model: &str,
    messages: &[Value],
    functions: &[Value],
) -> Result<Round, ProviderError> {
    let mut body = json!({ "model": model, "messages": messages, "stream": false });
    if !functions.is_empty() {
        body["tools"] = Value::Array(functions.to_vec());
    }
    // A local model may take minutes for a long prompt on a modest computer.
    let (status, reply) = request(
        port,
        "POST",
        "/v1/chat/completions",
        Some(&body),
        Duration::from_secs(900),
    )
    .await?;
    let parsed: Value = serde_json::from_slice(&reply).map_err(transport)?;
    if status != 200 {
        let why = parsed["error"]["message"]
            .as_str()
            .or(parsed["error"].as_str())
            .map_or_else(|| format!("status {status}"), str::to_string);
        return Err(transport(why));
    }
    parse_round(&parsed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    /// Serve one canned reply, then close.
    async fn serve_once(reply: &'static str) -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            // Read the whole request (headers, then the body its Content-Length announces): closing
            // with unread bytes makes the OS reset the connection and the client sees an error.
            let mut got = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = socket.read(&mut chunk).await.unwrap_or(0);
                got.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                let done = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                    let want = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    body.len() >= want
                });
                if n == 0 || done {
                    break;
                }
            }
            socket.write_all(reply.as_bytes()).await.expect("write");
        });
        port
    }

    #[test]
    fn a_chunked_body_is_joined() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let (status, body) = parse_response(raw).expect("parse");
        assert_eq!((status, body.as_slice()), (200, b"hello world".as_slice()));
    }

    #[test]
    fn models_skip_embedding_models() {
        let body = json!({ "data": [{ "id": "qwen3:8b" }, { "id": "nomic-embed-text" }] });
        assert_eq!(parse_models(&body), vec!["qwen3:8b".to_string()]);
    }

    #[test]
    fn tool_calls_are_read_with_text_or_object_arguments() {
        let body = json!({ "choices": [{ "message": { "content": "", "tool_calls": [
            { "id": "a", "function": { "name": "list_videos", "arguments": "{}" } },
            { "function": { "name": "check_topic", "arguments": { "topic": "x" } } },
        ] } }] });
        let round = parse_round(&body).expect("round");
        assert_eq!(
            round.calls[0],
            ("a".into(), "list_videos".into(), json!({}))
        );
        assert_eq!(
            round.calls[1],
            (
                "call_1".into(),
                "check_topic".into(),
                json!({ "topic": "x" })
            )
        );
    }

    #[test]
    fn an_error_reply_is_an_error_with_its_reason() {
        let body = json!({ "error": { "message": "model not found" } });
        assert!(
            matches!(parse_round(&body), Err(ProviderError::Transport(m)) if m == "model not found")
        );
    }

    #[tokio::test]
    async fn a_round_talks_to_a_server_and_reads_the_answer() {
        let port = serve_once(
            "HTTP/1.1 200 OK\r\nContent-Length: 50\r\nConnection: close\r\n\r\n{\"choices\":[{\"message\":{\"content\":\"Hi there\"}}]}   ",
        )
        .await;
        let round = round(
            port,
            "m",
            &[json!({ "role": "user", "content": "hi" })],
            &[],
        )
        .await
        .expect("round");
        assert_eq!(round.text, "Hi there");
    }

    #[tokio::test]
    async fn nothing_listening_means_no_models() {
        let port = {
            let l = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
            l.local_addr().expect("addr").port()
        };
        assert_eq!(models(port).await, None);
    }
}
