//! Where keys and models come from in the programs that ship: the system's
//! keychain, or `DEVFLOW_API_KEY`, and the saved provider's server.

use std::sync::Arc;

use crate::error::Error;
use crate::provider::Provider;
use crate::provider::presets::build;
use crate::runner::ProviderSource;
use crate::secrets::{ApiKey, KeyStore, Keychain, OneKey};
use crate::store::providers::Provider as Saved;

/// Where keys are kept and models are reached.
pub type Parts = (Arc<dyn KeyStore>, Arc<dyn ProviderSource>);

struct Servers(Arc<dyn KeyStore>);

impl ProviderSource for Servers {
    fn build(&self, saved: &Saved) -> Result<Box<dyn Provider>, Error> {
        build(saved, &*self.0)
    }
}

pub fn keys_and_providers() -> Result<Parts, Error> {
    // For the programs' tests: a scripted model and no keychain.
    #[cfg(feature = "fake-provider")]
    if let Some(script) = std::env::var_os("DEVFLOW_FAKE_SCRIPT") {
        return scripted::load(std::path::Path::new(&script));
    }
    let keys: Arc<dyn KeyStore> = match std::env::var("DEVFLOW_API_KEY") {
        Ok(key) if !key.is_empty() => Arc::new(OneKey::new(ApiKey::new(&key)?)),
        _ => Arc::new(Keychain),
    };
    Ok((keys.clone(), Arc::new(Servers(keys))))
}

/// A script in a file: an array of `{"text": "..", "calls": [{"name", "input"}]}`
/// or `{"hang": true}`, or `{"error": true}` for a key that is refused.
#[cfg(feature = "fake-provider")]
mod scripted {
    use std::path::Path;
    use std::sync::Arc;

    use serde_json::Value;
    use url::Url;

    use super::*;
    use crate::provider::fake::{Fake, Step};
    use crate::provider::{
        Block, BoxFuture, ModelInfo, ProviderError, Reply, Request, Stop, Usage,
    };

    struct Shared(Arc<Fake>);

    impl Provider for Shared {
        fn complete<'a>(
            &'a self,
            request: &'a Request,
            on_text: &'a mut (dyn FnMut(&str) + Send),
        ) -> BoxFuture<'a, Result<Reply, ProviderError>> {
            self.0.complete(request, on_text)
        }

        fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
            self.0.models()
        }
    }

    struct Script(Arc<Fake>);

    impl ProviderSource for Script {
        fn build(&self, _: &Saved) -> Result<Box<dyn Provider>, Error> {
            Ok(Box::new(Shared(self.0.clone())))
        }
    }

    /// Takes a key and forgets it.
    struct Nowhere;

    impl KeyStore for Nowhere {
        fn get(&self, _: &str, _: &Url) -> Result<Option<ApiKey>, Error> {
            ApiKey::new("k").map(Some)
        }
        fn set(&self, _: &str, _: &Url, _: &ApiKey) -> Result<(), Error> {
            Ok(())
        }
        fn delete(&self, _: &str) -> Result<(), Error> {
            Ok(())
        }
    }

    pub(super) fn load(path: &Path) -> Result<Parts, Error> {
        let bad = || Error::internal("The test script could not be read.");
        let text = std::fs::read_to_string(path).map_err(|_| bad())?;
        let steps: Vec<Value> = serde_json::from_str(&text).map_err(|_| bad())?;
        let steps = steps
            .iter()
            .map(|step| {
                if step["hang"] == true {
                    return Step::Hang;
                }
                if step["error"] == true {
                    return Step::Error(ProviderError::Auth);
                }
                let mut content = Vec::new();
                if let Some(text) = step["text"].as_str() {
                    content.push(Block::Text { text: text.into() });
                }
                let calls = step["calls"].as_array().cloned().unwrap_or_default();
                let stop = if calls.is_empty() {
                    Stop::EndTurn
                } else {
                    Stop::ToolUse
                };
                content.extend(calls.iter().enumerate().map(|(n, call)| Block::ToolUse {
                    id: n.to_string(),
                    name: call["name"].as_str().unwrap_or_default().into(),
                    input: call["input"].clone(),
                }));
                Step::Reply(Reply {
                    content,
                    stop,
                    usage: Usage {
                        input: 10,
                        output: 5,
                        ..Usage::default()
                    },
                })
            })
            .collect();
        Ok((
            Arc::new(Nowhere),
            Arc::new(Script(Arc::new(Fake::new(steps)))),
        ))
    }
}
