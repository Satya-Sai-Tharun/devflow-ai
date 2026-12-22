//! A provider that replays a script and records what it was asked.

use std::collections::VecDeque;
use std::sync::Mutex;

use super::{Block, BoxFuture, ModelInfo, Provider, ProviderError, Reply, Request};

pub struct Fake {
    script: Mutex<VecDeque<Step>>,
    requests: Mutex<Vec<Request>>,
}

pub enum Step {
    Reply(Reply),
    Error(ProviderError),
    /// Never answers.
    Hang,
}

impl Fake {
    pub fn new(script: Vec<Step>) -> Self {
        Self {
            script: Mutex::new(script.into()),
            requests: Mutex::default(),
        }
    }

    /// Adds a step for a test that only knows it after the engine is set up.
    pub fn push(&self, step: Step) {
        self.script.lock().unwrap().push_back(step);
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
}

impl Provider for Fake {
    fn complete<'a>(
        &'a self,
        request: &'a Request,
        on_text: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<Reply, ProviderError>> {
        Box::pin(async move {
            self.requests.lock().unwrap().push(request.clone());
            let step = self.script.lock().unwrap().pop_front();
            match step.expect("the fake provider's script is over") {
                Step::Reply(reply) => {
                    for block in &reply.content {
                        if let Block::Text { text } = block {
                            on_text(text);
                        }
                    }
                    Ok(reply)
                }
                Step::Error(error) => Err(error),
                Step::Hang => std::future::pending().await,
            }
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{Block, Provider, ProviderError, Reply, Request, Stop, Usage};
    use std::time::Duration;

    fn request() -> Request {
        Request {
            model: "m".into(),
            system: String::new(),
            messages: Vec::new(),
            tools: Vec::new(),
            max_output_tokens: 1,
        }
    }

    fn reply() -> Reply {
        let text = |text: &str| Block::Text { text: text.into() };
        Reply {
            content: vec![text("Hel"), text("lo")],
            stop: Stop::EndTurn,
            usage: Usage::default(),
        }
    }

    #[tokio::test]
    async fn the_fake_streams_text_then_returns_the_reply() {
        let fake = Fake::new(vec![Step::Reply(reply()), Step::Error(ProviderError::Auth)]);
        let mut seen = String::new();
        let got = fake.complete(&request(), &mut |t| seen.push_str(t)).await;
        assert_eq!(got, Ok(reply()));
        assert_eq!(seen, "Hello");
        let got = fake.complete(&request(), &mut |_| {}).await;
        assert_eq!(got, Err(ProviderError::Auth));
        assert_eq!(fake.requests(), [request(), request()]);
    }

    #[tokio::test]
    #[should_panic(expected = "script is over")]
    async fn the_fake_fails_the_test_when_the_script_is_over() {
        let _ = Fake::new(Vec::new())
            .complete(&request(), &mut |_| {})
            .await;
    }

    #[tokio::test]
    async fn dropping_a_hanging_call_ends_it() {
        let fake = Fake::new(vec![Step::Hang, Step::Reply(reply())]);
        let limit = Duration::from_millis(20);
        let mut ignore = |_: &str| {};
        let request = request();
        let hung = tokio::time::timeout(limit, fake.complete(&request, &mut ignore)).await;
        assert!(hung.is_err());
        assert_eq!(fake.complete(&request, &mut ignore).await, Ok(reply()));
    }
}
