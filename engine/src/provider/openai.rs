//! Chat completions, as OpenAI and compatible servers speak them.
//! https://developers.openai.com/api/reference, https://docs.ollama.com/api/openai-compatibility
//! and https://openrouter.ai/docs/api-reference/errors, read 2026-12-22.

use std::time::Duration;

use reqwest::header::AUTHORIZATION;
use reqwest::{RequestBuilder, Response, StatusCode};
use serde_json::{Map, Value, json};
use url::Url;

use super::http::{self, Events, MOST_BLOCKS, WHOLE_WAIT};
use super::{
    Block, BoxFuture, Message, ModelInfo, Provider, ProviderError, Reply, Request, Role, Stop,
    Usage,
};
use crate::secrets::ApiKey;
use crate::store::new_id;

/// Where a server differs from the others.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Quirks {
    /// OpenAI's reasoning models refuse `max_tokens`.
    pub max_completion_tokens: bool,
}

pub struct OpenAi {
    client: reqwest::Client,
    base_url: Url,
    key: Option<ApiKey>,
    quirks: Quirks,
}

impl OpenAi {
    /// `base_url` is the one that `chat/completions` follows, such as `.../v1`.
    /// `client` should be [`super::http_client`].
    pub fn new(
        client: reqwest::Client,
        base_url: Url,
        key: Option<ApiKey>,
        quirks: Quirks,
    ) -> Self {
        Self {
            client,
            base_url,
            key,
            quirks,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.base_url.as_str().trim_end_matches('/'))
    }

    /// Opaque blocks go back only to the server they came from.
    fn name(&self) -> String {
        format!(
            "openai_compatible:{}",
            self.base_url.origin().ascii_serialization()
        )
    }

    /// The response, whatever its status.
    async fn answer(&self, mut request: RequestBuilder) -> Result<Response, ProviderError> {
        if let Some(key) = &self.key {
            let value = http::secret(&format!("Bearer {}", key.expose()))?;
            request = request.header(AUTHORIZATION, value);
        }
        http::send(request).await
    }

    /// Turns a status that is not a success into its error.
    async fn send(&self, request: RequestBuilder) -> Result<Response, ProviderError> {
        let response = self.answer(request).await?;
        self.checked(response).await
    }

    async fn checked(&self, response: Response) -> Result<Response, ProviderError> {
        if response.status().is_success() {
            return Ok(response);
        }
        let status = response.status();
        let retry_after = http::retry_after(&response);
        let body = http::error_body(response).await;
        Err(self.failure(Some(status), error_of(&body), retry_after))
    }

    /// What a refused request, or an `error` inside a stream, amounts to.
    fn failure(
        &self,
        status: Option<StatusCode>,
        error: &Value,
        retry_after: Option<Duration>,
    ) -> ProviderError {
        // Servers put the code in `code` or `type`, as a word or as a status number.
        let word = error["code"]
            .as_str()
            .or(error["type"].as_str())
            .unwrap_or_default();
        let number = error["code"]
            .as_u64()
            .and_then(|n| StatusCode::from_u16(n.try_into().ok()?).ok());
        let message = error.as_str().or(error["message"].as_str());
        // A spent account is also 429, and waiting does not help.
        if word == "insufficient_quota" {
            return ProviderError::Credit;
        }
        if word == "context_length_exceeded"
            || message.is_some_and(|m| m.contains("maximum context length"))
        {
            return ProviderError::TooLarge;
        }
        // Gemini answers a wrong key with 400 and no code of its own. Under another status
        // the words may be quoted from the request.
        let status = status.or(number);
        if matches!(status.map(|status| status.as_u16()), Some(400) | None)
            && message
                .is_some_and(|m| m.contains("valid API key") || m.contains("API key not valid"))
        {
            return ProviderError::Auth;
        }
        match status.map(|status| status.as_u16()) {
            Some(401 | 403) => ProviderError::Auth,
            Some(402) => ProviderError::Credit,
            Some(413) => ProviderError::TooLarge,
            Some(429) => ProviderError::RateLimited { retry_after },
            Some(408 | 500..) => ProviderError::Unavailable,
            // Retrying cannot mend a refused key.
            None if matches!(
                word,
                "authentication_error" | "permission_error" | "invalid_api_key"
            ) =>
            {
                ProviderError::Auth
            }
            None if word.starts_with("rate_limit") => ProviderError::RateLimited { retry_after },
            None if word != "invalid_request_error" => ProviderError::Unavailable,
            status => match (message, status) {
                (Some(message), _) => http::rejected(self.key.as_ref(), message),
                (None, status) => http::rejected(
                    None,
                    &format!("The server answered with status {}.", status.unwrap_or(400)),
                ),
            },
        }
    }

    fn body(&self, request: &Request) -> Value {
        let name = self.name();
        let mut messages = Vec::new();
        if !request.system.is_empty() {
            messages.push(json!({"role": "system", "content": request.system}));
        }
        for message in &request.messages {
            push(&mut messages, message, &name);
        }
        let mut body = json!({
            "model": request.model,
            "stream": true,
            "stream_options": {"include_usage": true},
            "messages": messages,
        });
        let limit = if self.quirks.max_completion_tokens {
            "max_completion_tokens"
        } else {
            "max_tokens"
        };
        body[limit] = request.max_output_tokens.into();
        if !request.tools.is_empty() {
            body["tools"] = request
                .tools
                .iter()
                .map(|t| {
                    json!({"type": "function", "function": {
                        "name": t.name, "description": t.description, "parameters": t.input_schema,
                    }})
                })
                .collect();
        }
        body
    }

    async fn stream(
        &self,
        request: &Request,
        on_text: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Reply, ProviderError> {
        let body = self.body(request);
        let sent = body.to_string().chars().count();
        let post = self.client.post(self.url("chat/completions")).json(&body);
        let mut events = Events::new(self.send(post).await?)?;
        let mut reply = Assembly::default();
        // A stream that stops before `[DONE]` is never a short success.
        loop {
            for event in events.next().await? {
                if event.data == "[DONE]" {
                    return reply.finish(sent, &self.name());
                }
                let data: Value =
                    serde_json::from_str(&event.data).map_err(|_| ProviderError::BadReply)?;
                if !data["error"].is_null() {
                    return Err(self.failure(None, &data["error"], None));
                }
                reply.take(&data, on_text)?;
            }
        }
    }

    async fn list(&self) -> Result<Vec<ModelInfo>, ProviderError> {
        let get = self.client.get(self.url("models")).timeout(WHOLE_WAIT);
        let response = self.answer(get).await?;
        // Some compatible servers have no list: the user then types a model's name.
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        let body = http::json(self.checked(response).await?).await?;
        let models = body["data"].as_array().ok_or(ProviderError::BadReply)?;
        models
            .iter()
            .map(|model| {
                let id = model["id"].as_str().ok_or(ProviderError::BadReply)?;
                Ok(ModelInfo {
                    id: id.into(),
                    name: model["name"].as_str().unwrap_or(id).into(),
                    context_window: model["context_length"]
                        .as_u64()
                        .and_then(|n| n.try_into().ok()),
                })
            })
            .collect()
    }
}

impl Provider for OpenAi {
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

/// The `error` of a refused request. Some servers send a list, or only a word.
fn error_of(body: &Value) -> &Value {
    match body.as_array() {
        Some(list) => list.first().map_or(&Value::Null, |first| &first["error"]),
        None => &body["error"],
    }
}

/// One neutral message: each tool result is a message of its own.
fn push(messages: &mut Vec<Value>, message: &Message, name: &str) {
    let mut text = String::new();
    let mut calls: Vec<Value> = Vec::new();
    let mut extras = Vec::new();
    for block in &message.content {
        match block {
            Block::Text { text: piece } => text.push_str(piece),
            Block::ToolUse { id, name, input } => calls.push(json!({
                "id": id, "type": "function",
                "function": {"name": name, "arguments": input.to_string()},
            })),
            Block::ToolResult {
                id,
                output,
                is_error,
            } => {
                // There is no field that says a call failed.
                let content = match (is_error, output.as_str()) {
                    (false, output) => output.into(),
                    (true, "") => "Error: (no output)".into(),
                    (true, output) => format!("Error: {output}"),
                };
                messages.push(json!({"role": "tool", "tool_call_id": id, "content": content}));
            }
            Block::Opaque { provider, value } => {
                if provider == name {
                    extras.push(value);
                }
            }
        }
    }
    for extra in extras {
        if let Some(call) = calls.iter_mut().find(|c| c["id"] == extra["tool_call_id"]) {
            call["extra_content"] = extra["extra_content"].clone();
        }
    }
    if text.is_empty() && calls.is_empty() {
        return;
    }
    let mut sent = json!({"role": message.role.as_str(), "content": text});
    if message.role == Role::Assistant && !calls.is_empty() {
        if text.is_empty() {
            sent["content"] = Value::Null;
        }
        sent["tool_calls"] = calls.into();
    }
    messages.push(sent);
}

#[derive(Default)]
struct Call {
    index: Option<u64>,
    id: String,
    name: String,
    arguments: String,
    extra: Value,
}

/// A reply being put together from the chunks of its stream.
#[derive(Default)]
struct Assembly {
    text: String,
    calls: Vec<Call>,
    finish: Option<String>,
    refused: bool,
    usage: Option<Usage>,
}

impl Assembly {
    fn take(
        &mut self,
        data: &Value,
        on_text: &mut (dyn FnMut(&str) + Send),
    ) -> Result<(), ProviderError> {
        let usage = &data["usage"];
        if let Some(prompt) = usage["prompt_tokens"].as_u64() {
            let cached = usage["prompt_tokens_details"]["cached_tokens"]
                .as_u64()
                .unwrap_or(0);
            self.usage = Some(Usage {
                input: prompt.saturating_sub(cached),
                output: usage["completion_tokens"].as_u64().unwrap_or(0),
                cache_read: cached,
                cache_write: 0,
                estimated: false,
            });
        }
        let choice = &data["choices"][0];
        if let Some(finish) = choice["finish_reason"].as_str() {
            self.finish = Some(finish.into());
        }
        let delta = &choice["delta"];
        for field in ["content", "refusal"] {
            if let Some(piece) = delta[field].as_str().filter(|p| !p.is_empty()) {
                self.refused |= field == "refusal";
                self.text.push_str(piece);
                on_text(piece);
            }
        }
        for piece in delta["tool_calls"].as_array().into_iter().flatten() {
            self.take_call(piece)?;
        }
        Ok(())
    }

    fn take_call(&mut self, piece: &Value) -> Result<(), ProviderError> {
        let index = piece["index"].as_u64();
        let id = piece["id"].as_str().unwrap_or_default();
        let name = piece["function"]["name"].as_str().unwrap_or_default();
        // Without an index, a piece that names itself starts a call.
        let at = match index {
            Some(_) => self.calls.iter().position(|call| call.index == index),
            None if id.is_empty() && name.is_empty() => self.calls.len().checked_sub(1),
            None => None,
        };
        let at = match at {
            Some(at) => at,
            None if self.calls.len() < MOST_BLOCKS => {
                self.calls.push(Call {
                    index,
                    ..Call::default()
                });
                self.calls.len() - 1
            }
            None => return Err(ProviderError::BadReply),
        };
        let call = &mut self.calls[at];
        if call.id.is_empty() {
            call.id = id.into();
        }
        if call.name.is_empty() {
            call.name = name.into();
        }
        if let Some(arguments) = piece["function"]["arguments"].as_str() {
            call.arguments.push_str(arguments);
        }
        if !piece["extra_content"].is_null() {
            call.extra = piece["extra_content"].clone();
        }
        Ok(())
    }

    /// `sent` is the length of the request in characters, for a server that counts nothing.
    fn finish(self, sent: usize, provider: &str) -> Result<Reply, ProviderError> {
        let mut stop = match self.finish.as_deref() {
            Some("stop") => Stop::EndTurn,
            Some("tool_calls" | "function_call") => Stop::ToolUse,
            Some("length") => Stop::MaxTokens,
            Some("content_filter") => Stop::Refused,
            _ => return Err(ProviderError::BadReply),
        };
        if self.refused {
            stop = Stop::Refused;
        }
        // The token limit or a refusal may cut a call off: what is whole is kept.
        let cut = matches!(stop, Stop::MaxTokens | Stop::Refused);
        let received = self.text.chars().count()
            + self
                .calls
                .iter()
                .map(|c| c.name.chars().count() + c.arguments.chars().count())
                .sum::<usize>();
        let mut content = Vec::new();
        if !self.text.is_empty() {
            content.push(Block::Text { text: self.text });
        }
        let mut ids: Vec<String> = Vec::new();
        for call in self.calls {
            let input = if call.arguments.is_empty() {
                Ok(Map::new())
            } else {
                serde_json::from_str(&call.arguments)
            };
            let input = match input {
                Ok(input) if !call.name.is_empty() => input,
                _ if cut => continue,
                _ => return Err(ProviderError::BadReply),
            };
            // Results are matched to calls by id, so each needs its own.
            let id = if call.id.is_empty() || ids.contains(&call.id) {
                format!("call_{}", new_id())
            } else {
                call.id
            };
            ids.push(id.clone());
            if !call.extra.is_null() {
                content.push(Block::Opaque {
                    provider: provider.into(),
                    value: json!({"tool_call_id": id, "extra_content": call.extra}),
                });
            }
            content.push(Block::ToolUse {
                id,
                name: call.name,
                input: input.into(),
            });
        }
        // Some servers say `stop` although they asked for a tool.
        if stop == Stop::EndTurn && !ids.is_empty() {
            stop = Stop::ToolUse;
        }
        let tokens = |characters: usize| (characters as u64).div_ceil(3);
        let usage = self.usage.unwrap_or_else(|| Usage {
            input: tokens(sent),
            output: tokens(received),
            estimated: true,
            ..Usage::default()
        });
        Ok(Reply {
            content,
            stop,
            usage,
        })
    }
}
