//! What every model provider speaks (docs/AGENT_RUNTIME.md, section 2).

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

pub mod anthropic;
#[cfg(feature = "fake-provider")]
pub mod fake;
mod http;
pub mod openai;
pub mod presets;
pub mod prices;
pub mod retry;
pub mod sse;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait Provider: Send + Sync {
    /// Streams one reply. Dropping the future cancels the request.
    fn complete<'a>(
        &'a self,
        request: &'a Request,
        on_text: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<Reply, ProviderError>>;

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub model: String,
    pub system: String,
    pub messages: Vec<Message>,
    pub tools: Vec<ToolSpec>,
    pub max_output_tokens: u32,
}

const CONNECT_WAIT: Duration = Duration::from_secs(10);
const SILENCE: Duration = Duration::from_secs(120);

/// The client for the provider at `base_url`: no redirects, so that a key never follows one,
/// and no limit on a whole reply, only on connecting and on silence. Plain `http` is only for
/// this computer (S8), so it never goes through a proxy.
pub fn http_client(base_url: &Url) -> reqwest::Client {
    let builder = builder(SILENCE);
    let builder = if base_url.scheme() == "http" {
        builder.no_proxy()
    } else {
        builder
    };
    build(builder)
}

fn builder(silence: Duration) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_WAIT)
        .read_timeout(silence)
}

fn build(builder: reqwest::ClientBuilder) -> reqwest::Client {
    // Fails only when the system's TLS cannot start, as `reqwest::Client::new` would.
    builder.build().expect("the HTTP client")
}

words!(Role {
    User = "user",
    Assistant = "assistant",
});

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub role: Role,
    pub content: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// A JSON Schema for the arguments.
    pub input_schema: Value,
}

/// Saved in `messages.content` in this form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Text {
        text: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        id: String,
        output: String,
        is_error: bool,
    },
    /// Returned unchanged to the provider that sent it, and to no other.
    Opaque {
        provider: String,
        value: Value,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub content: Vec<Block>,
    pub stop: Stop,
    pub usage: Usage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    EndTurn,
    ToolUse,
    MaxTokens,
    Refused,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    /// Without the two cache counts.
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// The server sent no counts.
    pub estimated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub context_window: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    Auth,
    Credit,
    RateLimited { retry_after: Option<Duration> },
    Unavailable,
    TooLarge,
    Rejected { message: String },
    BadReply,
}

/// What a person is told.
impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Auth => f.write_str("The provider refused the key."),
            Self::Credit => f.write_str("The provider account has no credit left."),
            Self::RateLimited { .. } => f.write_str("The provider asks to slow down."),
            Self::Unavailable => f.write_str("The provider is not answering."),
            Self::TooLarge => f.write_str("The conversation is too long for this model."),
            Self::Rejected { message } => write!(f, "The provider refused: {message}"),
            Self::BadReply => f.write_str("The provider sent a reply that cannot be read."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn a_server_that_says_nothing_is_given_up_on() {
        // The system accepts the connection, and nobody answers it.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", silent.local_addr().unwrap());
        let get = build(builder(Duration::from_millis(100)).no_proxy())
            .get(url)
            .send();
        let got = tokio::time::timeout(Duration::from_secs(10), get).await;
        assert!(got.expect("no limit on silence").unwrap_err().is_timeout());
    }

    /// The stored form: changing it breaks saved conversations.
    #[test]
    fn blocks_round_trip_through_json() {
        let cases = [
            (
                Block::Text { text: "hi".into() },
                json!({"type": "text", "text": "hi"}),
            ),
            (
                Block::ToolUse {
                    id: "t1".into(),
                    name: "read_file".into(),
                    input: json!({"path": "a"}),
                },
                json!({"type": "tool_use", "id": "t1", "name": "read_file", "input": {"path": "a"}}),
            ),
            (
                Block::ToolResult {
                    id: "t1".into(),
                    output: "no".into(),
                    is_error: true,
                },
                json!({"type": "tool_result", "id": "t1", "output": "no", "is_error": true}),
            ),
            (
                Block::Opaque {
                    provider: "anthropic".into(),
                    value: json!({"signature": "x"}),
                },
                json!({"type": "opaque", "provider": "anthropic", "value": {"signature": "x"}}),
            ),
        ];
        for (block, stored) in cases {
            assert_eq!(serde_json::to_value(&block).unwrap(), stored);
            assert_eq!(serde_json::from_value::<Block>(stored).unwrap(), block);
        }
    }
}
