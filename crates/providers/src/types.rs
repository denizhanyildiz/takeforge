//! Provider-neutral request/response types. Each adapter maps these to its own wire format.

use serde::{Deserialize, Serialize};

/// Who authored a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// The end user / recipe input.
    User,
    /// The model.
    Assistant,
    /// A tool result returned to the model.
    Tool,
}

/// A block of system instructions.
///
/// Put static, versioned pack rules first and mark them `cacheable`: adapters translate this to
/// Anthropic `cache_control` and rely on OpenAI/Gemini automatic prefix caching (ARCHITECTURE §6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemBlock {
    /// Instruction text.
    pub text: String,
    /// Whether this block is a stable prefix worth caching.
    #[serde(default)]
    pub cacheable: bool,
}

/// One conversation message. Recipes send only the inputs a step needs — never full history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Author.
    pub role: Role,
    /// Text content.
    pub content: String,
}

/// A tool the model may call (bridged from MCP by `takeforge-mcp-host`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    /// Unique tool name, namespaced as `server__tool`.
    pub name: String,
    /// One-line description (kept short: tool schemas cost tokens on every call).
    pub description: String,
    /// JSON Schema of the arguments.
    pub input_schema: serde_json::Value,
}

/// A tool invocation requested by the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    /// Provider-issued call id, echoed back with the result.
    pub id: String,
    /// Tool name as given in [`ToolSpec::name`].
    pub name: String,
    /// Arguments as JSON.
    pub arguments: serde_json::Value,
}

/// A complete, stateless model request.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ChatRequest {
    /// Model id as the provider names it.
    pub model: String,
    /// System blocks, static ones first.
    pub system: Vec<SystemBlock>,
    /// Step inputs.
    pub messages: Vec<Message>,
    /// Tools exposed for this step only (empty = none).
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
    /// JSON Schema the reply must follow; enables structured output / grammar mode.
    #[serde(default)]
    pub response_schema: Option<serde_json::Value>,
    /// Hard output cap for this step.
    pub max_output_tokens: u32,
}

/// Token accounting for one call; feeds the per-run budget and ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Usage {
    /// Uncached input tokens.
    pub input_tokens: u32,
    /// Input tokens served from the provider's prompt cache.
    pub cached_input_tokens: u32,
    /// Input tokens written to the provider's prompt cache (billed above plain input by
    /// Anthropic; 0 for providers that cache automatically).
    #[serde(default)]
    pub cache_write_tokens: u32,
    /// Generated tokens.
    pub output_tokens: u32,
}

impl Usage {
    /// All tokens that count against a budget.
    pub fn total(&self) -> u64 {
        u64::from(self.input_tokens)
            + u64::from(self.cached_input_tokens)
            + u64::from(self.cache_write_tokens)
            + u64::from(self.output_tokens)
    }
}

/// A finished model reply.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ChatResponse {
    /// Text output (JSON text when a schema was requested).
    pub text: String,
    /// Tool calls the model wants executed.
    #[serde(default)]
    pub tool_calls: Vec<ToolCall>,
    /// Token usage.
    pub usage: Usage,
}

/// A streamed piece of output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Delta {
    /// More text.
    Text(String),
    /// A tool call has been fully received.
    ToolCall(ToolCall),
}

/// What a provider/model can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Caps {
    /// Native tool calling.
    pub tools: bool,
    /// Structured output constrained by a JSON Schema.
    pub json_schema: bool,
    /// Image input.
    pub vision: bool,
    /// Explicit or automatic prompt caching.
    pub prompt_cache: bool,
    /// Context window in tokens.
    pub max_context_tokens: u32,
}
