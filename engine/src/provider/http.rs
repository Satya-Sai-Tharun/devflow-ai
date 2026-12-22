//! What both protocols do with a response. Everything the server sends is untrusted.

use std::time::Duration;

use reqwest::header::{CONTENT_TYPE, HeaderValue, RETRY_AFTER};
use reqwest::{RequestBuilder, Response};
use serde_json::Value;

use super::ProviderError;
use super::sse::{SseEvent, SseReader};
use crate::secrets::ApiKey;

/// The most a whole reply, or a model list, may be.
const MOST_REPLY: usize = 32 * 1024 * 1024;
const MOST_ERROR: usize = 64 * 1024;
/// For what is not a streamed reply, which may rightly take long.
pub(super) const WHOLE_WAIT: Duration = Duration::from_secs(60);
/// The most blocks or tool calls one reply may hold: each piece looks its own up.
pub(super) const MOST_BLOCKS: usize = 1000;

/// A header value that is kept out of logs. A key that cannot be one is not a key.
pub(super) fn secret(text: &str) -> Result<HeaderValue, ProviderError> {
    let mut value = HeaderValue::from_str(text).map_err(|_| ProviderError::Auth)?;
    value.set_sensitive(true);
    Ok(value)
}

pub(super) async fn send(request: RequestBuilder) -> Result<Response, ProviderError> {
    request.send().await.map_err(|_| ProviderError::Unavailable)
}

/// The `retry-after` header, when it is a number of seconds.
pub(super) fn retry_after(response: &Response) -> Option<Duration> {
    let value = response.headers().get(RETRY_AFTER)?;
    value.to_str().ok()?.parse().ok().map(Duration::from_secs)
}

/// The body of a refused request. `Null` when it cannot be read, or is a proxy's page:
/// the status is then enough.
pub(super) async fn error_body(response: Response) -> Value {
    let body = tokio::time::timeout(WHOLE_WAIT, read_all(response, MOST_ERROR)).await;
    let body = body.unwrap_or(Ok(Vec::new())).unwrap_or_default();
    serde_json::from_slice(&body).unwrap_or_default()
}

/// The text is from the server: it may echo the key, and may hold anything.
pub(super) fn rejected(key: Option<&ApiKey>, message: &str) -> ProviderError {
    // In this order: removing a character could put a split key back together.
    let mut clean: String = message.chars().filter(|c| !c.is_control()).collect();
    if let Some(key) = key {
        clean = clean.replace(key.expose(), "[key]");
    }
    ProviderError::Rejected {
        message: clean.chars().take(500).collect(),
    }
}

/// The events of a streamed reply.
pub(super) struct Events {
    response: Response,
    reader: SseReader,
    size: usize,
}

impl Events {
    pub(super) fn new(response: Response) -> Result<Self, ProviderError> {
        let page = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|kind| kind.starts_with("text/html"));
        if page {
            return Err(ProviderError::BadReply);
        }
        Ok(Self {
            response,
            reader: SseReader::default(),
            size: 0,
        })
    }

    /// The events of the next piece of the body. A stream that ends here is cut off:
    /// each protocol returns before that, at its own last event.
    pub(super) async fn next(&mut self) -> Result<Vec<SseEvent>, ProviderError> {
        let chunk = self
            .response
            .chunk()
            .await
            .map_err(|_| ProviderError::Unavailable)?
            .ok_or(ProviderError::Unavailable)?;
        self.size += chunk.len();
        if self.size > MOST_REPLY {
            return Err(ProviderError::BadReply);
        }
        self.reader.push(&chunk)
    }
}

/// A body that is JSON as a whole, such as a model list.
pub(super) async fn json(response: Response) -> Result<Value, ProviderError> {
    let body = read_all(response, MOST_REPLY).await?;
    serde_json::from_slice(&body).map_err(|_| ProviderError::BadReply)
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
