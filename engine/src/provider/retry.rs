//! Trying again after a failure that may pass (docs/AGENT_RUNTIME.md, section 2).

use std::time::Duration;

use super::{Provider, ProviderError, Reply, Request};

/// Before each retry, in seconds. Their number is the number of retries.
const WAITS: [u64; 5] = [1, 2, 4, 8, 16];
const LONGEST: Duration = Duration::from_secs(60);

/// Retries what waiting can mend. `on_restart` withdraws the text of the try that failed.
/// An unreadable reply is not retried here: the agent asks again (section 2).
pub async fn with_retry(
    provider: &dyn Provider,
    request: &Request,
    on_text: &mut (dyn FnMut(&str) + Send),
    on_restart: &mut (dyn FnMut() + Send),
) -> Result<Reply, ProviderError> {
    let mut waits = WAITS.into_iter();
    loop {
        let mut shown = false;
        let result = provider
            .complete(request, &mut |text| {
                shown = true;
                on_text(text);
            })
            .await;
        let asked = match &result {
            Err(ProviderError::RateLimited { retry_after }) => retry_after.unwrap_or_default(),
            Err(ProviderError::Unavailable) => Duration::ZERO,
            _ => return result,
        };
        let Some(seconds) = waits.next() else {
            return result;
        };
        tokio::time::sleep(with_jitter(Duration::from_secs(seconds).max(asked))).await;
        if shown {
            on_restart();
        }
    }
}

/// Up to a quarter longer, so that tasks that failed together do not return together.
fn with_jitter(wait: Duration) -> Duration {
    // The end of a version 7 UUID is random, and jitter needs no better than that.
    let random = uuid::Uuid::now_v7().as_bytes()[15];
    let wait = wait.min(LONGEST);
    (wait + wait * u32::from(random) / 1024).min(LONGEST)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use tokio::time::Instant;

    use super::*;
    use crate::provider::fake::{Fake, Step};
    use crate::provider::{Block, BoxFuture, ModelInfo, Stop, Usage};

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
        Reply {
            content: vec![Block::Text { text: "new".into() }],
            stop: Stop::EndTurn,
            usage: Usage::default(),
        }
    }

    fn limited(seconds: u64) -> ProviderError {
        ProviderError::RateLimited {
            retry_after: Some(Duration::from_secs(seconds)),
        }
    }

    async fn run(provider: &dyn Provider) -> Result<Reply, ProviderError> {
        with_retry(provider, &request(), &mut |_| {}, &mut || {}).await
    }

    /// How long the retries of these failures took, one by one.
    async fn waits(errors: Vec<ProviderError>) -> Vec<Duration> {
        let mut waits = Vec::new();
        let mut script: Vec<Step> = errors.into_iter().map(Step::Error).collect();
        script.push(Step::Reply(reply()));
        let fake = Fake::new(script);
        let times = Mutex::new(vec![Instant::now()]);
        let timed = Timed(&fake, &times);
        run(&timed).await.unwrap();
        for pair in times.lock().unwrap().windows(2) {
            waits.push(pair[1] - pair[0]);
        }
        // The first is the first try, which waits for nothing.
        waits.remove(0);
        waits
    }

    /// Notes when each try starts.
    struct Timed<'a>(&'a Fake, &'a Mutex<Vec<Instant>>);

    impl Provider for Timed<'_> {
        fn complete<'a>(
            &'a self,
            request: &'a Request,
            on_text: &'a mut (dyn FnMut(&str) + Send),
        ) -> BoxFuture<'a, Result<Reply, ProviderError>> {
            self.1.lock().unwrap().push(Instant::now());
            self.0.complete(request, on_text)
        }

        fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
            self.0.models()
        }
    }

    /// Jitter adds up to a quarter; the timer counts in milliseconds.
    fn near(wait: Duration, seconds: u64) -> bool {
        let base = Duration::from_secs(seconds);
        wait >= base
            && wait <= (base + base / 4).min(Duration::from_secs(60)) + Duration::from_millis(2)
    }

    #[tokio::test(start_paused = true)]
    async fn waits_follow_the_specified_series() {
        let got = waits(vec![ProviderError::Unavailable; 5]).await;
        assert_eq!(got.len(), 5);
        for (wait, seconds) in got.iter().zip([1, 2, 4, 8, 16]) {
            assert!(near(*wait, seconds), "{wait:?} for {seconds}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn retry_after_is_respected_up_to_60_seconds() {
        // Longer than the series, shorter than the series, and too long.
        let got = waits(vec![limited(30), limited(1), limited(3600)]).await;
        assert!(near(got[0], 30), "{got:?}");
        assert!(near(got[1], 2), "{got:?}");
        assert!(near(got[2], 60), "{got:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn auth_and_credit_are_not_retried() {
        for error in [
            ProviderError::Auth,
            ProviderError::Credit,
            ProviderError::TooLarge,
            ProviderError::BadReply,
            ProviderError::Rejected {
                message: "x".into(),
            },
        ] {
            let fake = Fake::new(vec![Step::Error(error.clone())]);
            assert_eq!(run(&fake).await, Err(error));
            assert_eq!(fake.requests().len(), 1);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_sixth_failure_is_returned() {
        let mut script = vec![ProviderError::Unavailable; 5];
        script.push(limited(1));
        let fake = Fake::new(script.into_iter().map(Step::Error).collect());
        assert_eq!(run(&fake).await, Err(limited(1)));
        assert_eq!(fake.requests().len(), 6);
    }

    /// Says something and then fails, then answers.
    struct Stutter(Mutex<VecDeque<bool>>);

    impl Provider for Stutter {
        fn complete<'a>(
            &'a self,
            _: &'a Request,
            on_text: &'a mut (dyn FnMut(&str) + Send),
        ) -> BoxFuture<'a, Result<Reply, ProviderError>> {
            let fails = self.0.lock().unwrap().pop_front().unwrap();
            Box::pin(async move {
                on_text(if fails { "old" } else { "new" });
                if fails {
                    Err(ProviderError::Unavailable)
                } else {
                    Ok(reply())
                }
            })
        }

        fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
            unreachable!()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn text_from_a_failed_try_is_withdrawn() {
        let provider = Stutter(Mutex::new([true, false].into()));
        let seen = Mutex::new(Vec::new());
        let got = with_retry(
            &provider,
            &request(),
            &mut |text| seen.lock().unwrap().push(text.to_owned()),
            &mut || seen.lock().unwrap().push("restart".into()),
        )
        .await;
        assert_eq!(got, Ok(reply()));
        assert_eq!(*seen.lock().unwrap(), ["old", "restart", "new"]);

        // Nothing was shown, so there is nothing to withdraw.
        let fake = Fake::new(vec![
            Step::Error(ProviderError::Unavailable),
            Step::Reply(reply()),
        ]);
        let mut restarts = 0;
        with_retry(&fake, &request(), &mut |_| {}, &mut || restarts += 1)
            .await
            .unwrap();
        assert_eq!(restarts, 0);
    }
}
