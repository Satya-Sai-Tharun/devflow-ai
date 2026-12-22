//! The providers that can be set up with one choice, and how a saved one is used.

use url::Url;

use super::anthropic::Anthropic;
use super::openai::{OpenAi, Quirks};
use super::{Provider, http_client};
use crate::error::{Error, ErrorCode};
use crate::secrets::KeyStore;
use crate::store::providers::{self, ProviderKind, check_base_url};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: ProviderKind,
    pub base_url: &'static str,
    pub needs_key: bool,
    /// Where the user makes a key.
    pub key_page: Option<&'static str>,
}

const fn hosted(
    id: &'static str,
    name: &'static str,
    kind: ProviderKind,
    base_url: &'static str,
    key_page: &'static str,
) -> Preset {
    Preset {
        id,
        name,
        kind,
        base_url,
        needs_key: true,
        key_page: Some(key_page),
    }
}

const fn local(id: &'static str, name: &'static str, base_url: &'static str) -> Preset {
    Preset {
        id,
        name,
        kind: ProviderKind::OpenAiCompatible,
        base_url,
        needs_key: false,
        key_page: None,
    }
}

// Each address answered, or is documented, on 2026-12-22.
const PRESETS: &[Preset] = &[
    hosted(
        "anthropic",
        "Anthropic",
        ProviderKind::Anthropic,
        "https://api.anthropic.com",
        "https://platform.claude.com/settings/keys",
    ),
    hosted(
        "openai",
        "OpenAI",
        ProviderKind::OpenAiCompatible,
        "https://api.openai.com/v1",
        "https://platform.openai.com/api-keys",
    ),
    hosted(
        "gemini",
        "Google Gemini",
        ProviderKind::OpenAiCompatible,
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "https://aistudio.google.com/apikey",
    ),
    hosted(
        "openrouter",
        "OpenRouter",
        ProviderKind::OpenAiCompatible,
        "https://openrouter.ai/api/v1",
        "https://openrouter.ai/settings/keys",
    ),
    local("ollama", "Ollama", "http://localhost:11434/v1"),
    local("lmstudio", "LM Studio", "http://localhost:1234/v1"),
];

pub fn presets() -> &'static [Preset] {
    PRESETS
}

/// Where the server at `url` differs from the others.
fn quirks(url: &Url) -> Quirks {
    Quirks {
        max_completion_tokens: url.host_str() == Some("api.openai.com"),
    }
}

/// The client for a saved provider. It reads the keychain, which blocks: call it off the
/// async threads, with a time limit.
pub fn build(
    provider: &providers::Provider,
    keys: &dyn KeyStore,
) -> Result<Box<dyn Provider>, Error> {
    let url = check_base_url(&provider.base_url)?;
    // The key saved for this address, so one saved for another counts as missing (S8).
    let key = if provider.needs_key {
        let key = keys.get(&provider.id, &url)?.ok_or_else(|| Error {
            code: ErrorCode::ProviderAuth,
            message: "There is no key for this provider. Add one in its settings.".into(),
            detail: None,
        })?;
        Some(key)
    } else {
        None
    };
    let client = http_client(&url);
    Ok(match provider.kind {
        ProviderKind::Anthropic => {
            let key = key.ok_or_else(|| Error {
                code: ErrorCode::InvalidInput,
                message: "Anthropic needs a key.".into(),
                detail: Some("needs_key".into()),
            })?;
            Box::new(Anthropic::new(client, url, key))
        }
        ProviderKind::OpenAiCompatible => {
            let quirks = quirks(&url);
            Box::new(OpenAi::new(client, url, key, quirks))
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use url::Url;

    use super::*;
    use crate::error::ErrorCode;
    use crate::secrets::ApiKey;

    /// Holds one key for one address, and notes what it was asked.
    #[derive(Default)]
    struct Keys {
        saved: Option<&'static str>,
        asked: Mutex<Vec<String>>,
    }

    impl KeyStore for Keys {
        fn get(&self, _: &str, address: &Url) -> Result<Option<ApiKey>, Error> {
            self.asked.lock().unwrap().push(address.to_string());
            let key = self.saved.filter(|saved| address.as_str() == *saved);
            key.map(|_| ApiKey::new("sk-1")).transpose()
        }
        fn set(&self, _: &str, _: &Url, _: &ApiKey) -> Result<(), Error> {
            unreachable!()
        }
        fn delete(&self, _: &str) -> Result<(), Error> {
            unreachable!()
        }
    }

    fn saved(preset: &Preset) -> providers::Provider {
        providers::Provider {
            id: "p".into(),
            kind: preset.kind,
            name: preset.name.into(),
            base_url: preset.base_url.into(),
            needs_key: preset.needs_key,
            default_model: None,
            last_checked_at: None,
            last_check_error: None,
            created_at: 0,
        }
    }

    #[test]
    fn a_missing_key_is_provider_auth() {
        for preset in presets().iter().filter(|p| p.needs_key) {
            // Nothing saved, and saved for another address.
            for stored in [None, Some("https://other.example.com/")] {
                let keys = Keys {
                    saved: stored,
                    ..Keys::default()
                };
                let error = build(&saved(preset), &keys).err().unwrap();
                assert_eq!(error.code, ErrorCode::ProviderAuth, "{}", preset.id);
                let asked = keys.asked.lock().unwrap();
                assert_eq!(asked[0], check_base_url(preset.base_url).unwrap().as_str());
            }
        }
    }

    /// Written out again: a wrong address would send a key to the wrong place.
    #[test]
    fn each_preset_is_what_it_says() {
        use ProviderKind::{Anthropic as A, OpenAiCompatible as O};
        let got: Vec<_> = presets()
            .iter()
            .map(|p| {
                let url = check_base_url(p.base_url).unwrap();
                (p.id, p.kind, p.base_url, quirks(&url).max_completion_tokens)
            })
            .collect();
        let gemini = "https://generativelanguage.googleapis.com/v1beta/openai";
        assert_eq!(
            got,
            [
                ("anthropic", A, "https://api.anthropic.com", false),
                ("openai", O, "https://api.openai.com/v1", true),
                ("gemini", O, gemini, false),
                ("openrouter", O, "https://openrouter.ai/api/v1", false),
                ("ollama", O, "http://localhost:11434/v1", false),
                ("lmstudio", O, "http://localhost:1234/v1", false),
            ]
        );
    }

    #[test]
    fn every_preset_builds() {
        for preset in presets() {
            // A preset's address is one a key may be sent to.
            check_base_url(preset.base_url).unwrap();
            assert_eq!(preset.needs_key, preset.key_page.is_some(), "{}", preset.id);
            let keys = Keys {
                saved: preset.needs_key.then_some(match preset.id {
                    "anthropic" => "https://api.anthropic.com/",
                    _ => preset.base_url,
                }),
                ..Keys::default()
            };
            assert!(build(&saved(preset), &keys).is_ok(), "{}", preset.id);
            // Without a key, the keychain is left alone: there may be none.
            assert_eq!(
                keys.asked.lock().unwrap().len(),
                usize::from(preset.needs_key)
            );
        }
        let ids: Vec<_> = presets().iter().map(|p| p.id).collect();
        assert_eq!(
            ids,
            [
                "anthropic",
                "openai",
                "gemini",
                "openrouter",
                "ollama",
                "lmstudio"
            ]
        );
    }
}
