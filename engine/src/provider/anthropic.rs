//! Anthropic's Messages API, over HTTP.
//! https://platform.claude.com/docs/en/build-with-claude/streaming, read 2026-12-22.

use std::time::Duration;

use reqwest::header::{CONTENT_TYPE, HeaderValue, RETRY_AFTER};
use reqwest::{RequestBuilder, Response, StatusCode};
use serde_json::{Map, Value, json};
use url::Url;

use super::sse::SseReader;
use super::{Block, BoxFuture, ModelInfo, Provider, ProviderError, Reply, Request, Stop, Usage};
use crate::secrets::ApiKey;

const NAME: &str = "anthropic";
const VERSION: &str = "2026-10-21";
/// The most a whole reply, or a model list, may be.
const MOST_REPLY: usize = 32 * 1024 * 1024;
const MOST_ERROR: usize = 64 * 1024;
const MOST_BLOCKS: usize = 1000;
/// For what is not a streamed reply, which may rightly take long.
const WHOLE_WAIT: Duration = Duration::from_secs(60);

pub struct Anthropic {
    client: reqwest::Client,
    base_url: Url,
    key: ApiKey,
}

impl Anthropic {
    /// `client` should be [`super::http_client`], which never follows a redirect.
    pub fn new(client: reqwest::Client, base_url: Url, key: ApiKey) -> Self {
        Self {
            client,
            base_url,
            key,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.base_url.as_str().trim_end_matches('/'))
    }

    /// Sends with the key, and turns a status that is not a success into its error.
    async fn send(&self, request: RequestBuilder) -> Result<Response, ProviderError> {
        let mut key = HeaderValue::from_str(self.key.expose()).map_err(|_| ProviderError::Auth)?;
        key.set_sensitive(true);
        let response = request
            .header("x-api-key", key)
            .header("anthropic-version", VERSION)
            .send()
            .await
            .map_err(|_| ProviderError::Unavailable)?;
        if response.status().is_success() {
            return Ok(response);
        }
        Err(self.refusal(response).await)
    }

    async fn refusal(&self, response: Response) -> ProviderError {
        let status = response.status();
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok()?.parse().ok())
            .map(Duration::from_secs);
        // The status is enough when the body cannot be read, or is a proxy's page.
        let body = tokio::time::timeout(WHOLE_WAIT, read_all(response, MOST_ERROR))
            .await
            .unwrap_or(Ok(Vec::new()))
            .unwrap_or_default();
        let body: Value = serde_json::from_slice(&body).unwrap_or_default();
        let error = &body["error"];
        match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => ProviderError::Auth,
            StatusCode::PAYMENT_REQUIRED => ProviderError::Credit,
            StatusCode::PAYLOAD_TOO_LARGE => ProviderError::TooLarge,
            // A spend limit is also 429, and waiting does not help.
            StatusCode::TOO_MANY_REQUESTS
                if error["details"]["error_code"] == "enforced_spend_limit_reached" =>
            {
                ProviderError::Credit
            }
            StatusCode::TOO_MANY_REQUESTS => ProviderError::RateLimited { retry_after },
            StatusCode::REQUEST_TIMEOUT => ProviderError::Unavailable,
            status if status.is_server_error() => ProviderError::Unavailable,
            status => match error["message"].as_str() {
                // The API has no type of its own for this.
                Some(message) if message.starts_with("prompt is too long") => {
                    ProviderError::TooLarge
                }
                Some(message) => self.rejected(message),
                None => self.rejected(&format!(
                    "The server answered with status {}.",
                    status.as_u16()
                )),
            },
        }
    }

    /// The text is from the server: it may echo the key, and may hold anything.
    fn rejected(&self, message: &str) -> ProviderError {
        // In this order: removing a character could put a split key back together.
        let clean: String = message.chars().filter(|c| !c.is_control()).collect();
        let message = clean
            .replace(self.key.expose(), "[key]")
            .chars()
            .take(500)
            .collect();
        ProviderError::Rejected { message }
    }

    async fn stream(
        &self,
        request: &Request,
        on_text: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Reply, ProviderError> {
        let post = self
            .client
            .post(self.url("v1/messages"))
            .json(&body(request));
        let mut response = self.send(post).await?;
        let page = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|kind| kind.starts_with("text/html"));
        if page {
            return Err(ProviderError::BadReply);
        }
        let mut reader = SseReader::default();
        let mut reply = Assembly::default();
        let mut size = 0;
        // A stream that stops before `message_stop` is never a short success.
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| ProviderError::Unavailable)?
        {
            size += chunk.len();
            if size > MOST_REPLY {
                return Err(ProviderError::BadReply);
            }
            for event in reader.push(&chunk)? {
                let data: Value =
                    serde_json::from_str(&event.data).map_err(|_| ProviderError::BadReply)?;
                match data["type"].as_str() {
                    Some("message_stop") => return reply.finish(),
                    Some("error") => return Err(self.stream_error(&data["error"])),
                    _ => reply.take(&data, on_text)?,
                }
            }
        }
        Err(ProviderError::Unavailable)
    }

    /// An error sent inside a stream that began with status 200.
    fn stream_error(&self, error: &Value) -> ProviderError {
        match error["type"].as_str() {
            Some("authentication_error" | "permission_error") => ProviderError::Auth,
            Some("billing_error") => ProviderError::Credit,
            Some("rate_limit_error") => ProviderError::RateLimited { retry_after: None },
            Some("request_too_large") => ProviderError::TooLarge,
            Some("invalid_request_error" | "not_found_error") => {
                self.rejected(error["message"].as_str().unwrap_or_default())
            }
            _ => ProviderError::Unavailable,
        }
    }

    async fn list(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        let get = self
            .client
            .get(self.url("v1/models?limit=1000"))
            .timeout(WHOLE_WAIT);
        let body = read_all(self.send(get).await?, MOST_REPLY).await?;
        let body: Value = serde_json::from_slice(&body).map_err(|_| ProviderError::BadReply)?;
        let models = body["data"].as_array().ok_or(ProviderError::BadReply)?;
        models
            .iter()
            .map(|model| {
                let id = model["id"].as_str().ok_or(ProviderError::BadReply)?;
                Ok(ModelInfo {
                    id: id.into(),
                    name: model["display_name"].as_str().unwrap_or(id).into(),
                    context_window: model["max_input_tokens"]
                        .as_u64()
                        .and_then(|n| n.try_into().ok()),
                })
            })
            .collect()
    }
}

impl Provider for Anthropic {
    fn complete<'a>(
        &'a self,
        request: &'a Request,
        on_text: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<Reply, ProviderError>> {
        Box::pin(self.stream(request, on_text))
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(self.list())
    }
}

async fn read_all(mut response: Response, most: usize) -> Result<Vec<u8>, ProviderError> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| ProviderError::Unavailable)?
    {
        if body.len() + chunk.len() > most {
            return Err(ProviderError::BadReply);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The request. The beginning that does not change is marked for caching: the instructions
/// with the tools before them, and the conversation up to the last message.
fn body(request: &Request) -> Value {
    let mark = json!({"type": "ephemeral"});
    let mut messages: Vec<(&str, Vec<Value>)> = request
        .messages
        .iter()
        .map(|m| {
            (
                m.role.as_str(),
                m.content.iter().filter_map(block).collect(),
            )
        })
        .collect();
    // Nothing may be left of a message that held only another provider's blocks.
    messages.retain(|(_, content)| !content.is_empty());
    if let Some((_, content)) = messages.last_mut() {
        let markable = content.iter_mut().rev().find(|block| {
            !matches!(
                block["type"].as_str(),
                Some("thinking" | "redacted_thinking")
            )
        });
        if let Some(block) = markable {
            block["cache_control"] = mark.clone();
        }
    }
    let messages: Vec<Value> = messages
        .into_iter()
        .map(|(role, content)| json!({"role": role, "content": content}))
        .collect();
    let mut tools: Vec<Value> = request
        .tools
        .iter()
        .map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.input_schema}))
        .collect();
    let mut body = json!({
        "model": request.model,
        "max_tokens": request.max_output_tokens,
        "stream": true,
        "messages": messages,
    });
    if !request.system.is_empty() {
        body["system"] = json!([{"type": "text", "text": request.system, "cache_control": mark}]);
    } else if let Some(tool) = tools.last_mut() {
        tool["cache_control"] = mark;
    }
    if !tools.is_empty() {
        body["tools"] = tools.into();
    }
    body
}

fn block(block: &Block) -> Option<Value> {
    match block {
        // The API refuses empty text.
        Block::Text { text } => (!text.is_empty()).then(|| json!({"type": "text", "text": text})),
        Block::ToolUse { id, name, input } => {
            Some(json!({"type": "tool_use", "id": id, "name": name, "input": input}))
        }
        Block::ToolResult {
            id,
            output,
            is_error,
        } => {
            // The API refuses an error result with nothing in it.
            let output = match output.as_str() {
                "" if *is_error => "(no output)",
                output => output,
            };
            Some(json!({
                "type": "tool_result", "tool_use_id": id, "content": output,
                "is_error": is_error,
            }))
        }
        Block::Opaque { provider, value } => (provider == NAME).then(|| value.clone()),
    }
}

/// A reply being put together from the events of its stream.
#[derive(Default)]
struct Assembly {
    /// Blocks by their index: what has arrived, and the pieces of a tool's input.
    open: Vec<(u64, Value, String)>,
    content: Vec<Block>,
    blocks: usize,
    /// A tool's input could not be read. Whether that matters depends on why it stopped.
    broken: bool,
    stop: Option<String>,
    usage: Usage,
    counted: bool,
}

impl Assembly {
    fn take(
        &mut self,
        data: &Value,
        on_text: &mut (dyn FnMut(&str) + Send),
    ) -> Result<(), ProviderError> {
        let index = data["index"].as_u64();
        match data["type"].as_str() {
            Some("message_start") => self.count(&data["message"]["usage"]),
            Some("content_block_start") => {
                let index = index.ok_or(ProviderError::BadReply)?;
                // Each delta looks its block up, so their number is bounded.
                self.blocks += 1;
                if self.blocks > MOST_BLOCKS {
                    return Err(ProviderError::BadReply);
                }
                let start = data["content_block"].clone();
                self.open.push((index, start, String::new()));
            }
            Some("content_block_delta") => {
                let (_, block, input) = self
                    .open
                    .iter_mut()
                    .find(|(i, ..)| Some(*i) == index)
                    .ok_or(ProviderError::BadReply)?;
                let delta = &data["delta"];
                let field = match delta["type"].as_str() {
                    Some("text_delta") => "text",
                    Some("thinking_delta") => "thinking",
                    Some("signature_delta") => "signature",
                    Some("input_json_delta") => {
                        input.push_str(delta["partial_json"].as_str().unwrap_or_default());
                        return Ok(());
                    }
                    _ => return Ok(()),
                };
                let piece = delta[field].as_str().ok_or(ProviderError::BadReply)?;
                if field == "text" {
                    on_text(piece);
                }
                match block.get_mut(field) {
                    Some(Value::String(text)) => text.push_str(piece),
                    _ => block[field] = piece.into(),
                }
            }
            Some("content_block_stop") => {
                let at = self
                    .open
                    .iter()
                    .position(|(i, ..)| Some(*i) == index)
                    .ok_or(ProviderError::BadReply)?;
                let (_, block, input) = self.open.remove(at);
                self.close(block, &input)?;
            }
            Some("message_delta") => {
                if let Some(stop) = data["delta"]["stop_reason"].as_str() {
                    self.stop = Some(stop.into());
                }
                self.count(&data["usage"]);
            }
            // `ping`, and events added later.
            _ => {}
        }
        Ok(())
    }

    fn close(&mut self, block: Value, input: &str) -> Result<(), ProviderError> {
        let text = |field: &str| {
            let value = block[field].as_str().ok_or(ProviderError::BadReply);
            value.map(String::from)
        };
        match block["type"].as_str() {
            Some("text") => self.content.push(Block::Text {
                text: text("text")?,
            }),
            Some("tool_use") => {
                let input = if input.is_empty() {
                    Map::new()
                } else {
                    match serde_json::from_str(input) {
                        Ok(input) => input,
                        Err(_) => {
                            self.broken = true;
                            return Ok(());
                        }
                    }
                };
                self.content.push(Block::ToolUse {
                    id: text("id")?,
                    name: text("name")?,
                    input: input.into(),
                });
            }
            Some("thinking" | "redacted_thinking") => self.content.push(Block::Opaque {
                provider: NAME.into(),
                value: block,
            }),
            // Kinds that are only sent when asked for.
            _ => {}
        }
        Ok(())
    }

    /// The counts in `message_delta` are totals so far, so they replace.
    fn count(&mut self, usage: &Value) {
        let fields = [
            ("input_tokens", &mut self.usage.input),
            ("output_tokens", &mut self.usage.output),
            ("cache_read_input_tokens", &mut self.usage.cache_read),
            ("cache_creation_input_tokens", &mut self.usage.cache_write),
        ];
        for (name, count) in fields {
            if let Some(n) = usage[name].as_u64() {
                *count = n;
                self.counted = true;
            }
        }
    }

    fn finish(mut self) -> Result<Reply, ProviderError> {
        let stop = match self.stop.as_deref() {
            Some("end_turn" | "stop_sequence") => Stop::EndTurn,
            Some("tool_use") => Stop::ToolUse,
            Some("max_tokens") => Stop::MaxTokens,
            Some("refusal") => Stop::Refused,
            Some("model_context_window_exceeded") => return Err(ProviderError::TooLarge),
            _ => return Err(ProviderError::BadReply),
        };
        // The token limit or a refusal may cut a block off: what is whole is kept.
        let cut = matches!(stop, Stop::MaxTokens | Stop::Refused);
        if !cut && (self.broken || !self.open.is_empty()) {
            return Err(ProviderError::BadReply);
        }
        self.usage.estimated = !self.counted;
        Ok(Reply {
            content: self.content,
            stop,
            usage: self.usage,
        })
    }
}
