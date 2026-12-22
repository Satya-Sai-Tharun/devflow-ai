//! API keys (docs/SECURITY.md, S6 to S8). A key is in the system keychain and in memory only.

use std::fmt;
use std::time::Duration;

use keyring::{Entry, Error as KeyringError};
use url::Url;

use crate::error::{Error, ErrorCode};

const SERVICE: &str = "DevFlow";
const MOST: usize = 1000;
/// Long enough for a person to unlock a keyring.
pub(crate) const KEYCHAIN_WAIT: Duration = Duration::from_secs(60);

/// A key that cannot be printed or serialised by accident.
pub struct ApiKey(String);

impl ApiKey {
    /// Trims the text. The errors never repeat it.
    pub fn new(text: &str) -> Result<Self, Error> {
        let key = text.trim();
        if key.is_empty() || key.chars().count() > MOST || key.chars().any(char::is_control) {
            return Err(Error {
                code: ErrorCode::InvalidInput,
                message: format!("A key has 1 to {MOST} characters on one line."),
                detail: Some("api_key".into()),
            });
        }
        Ok(Self(key.into()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[key]")
    }
}

/// Where keys are kept, by provider id. A key is saved for one address (scheme, host and
/// port) and is never given out for another (S8). The calls block.
pub trait KeyStore: Send + Sync {
    /// `None` when there is no key for this address.
    fn get(&self, provider_id: &str, address: &Url) -> Result<Option<ApiKey>, Error>;
    fn set(&self, provider_id: &str, address: &Url, key: &ApiKey) -> Result<(), Error>;
    /// Deleting a key that is not there succeeds.
    fn delete(&self, provider_id: &str) -> Result<(), Error>;
}

/// The keychain of the system: Credential Manager, macOS Keychain or Secret Service.
pub struct Keychain;

impl KeyStore for Keychain {
    fn get(&self, provider_id: &str, address: &Url) -> Result<Option<ApiKey>, Error> {
        match entry(provider_id)?.get_password() {
            Ok(text) => unseal(&text, address),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(_) => Err(unavailable("The system keychain could not be read.")),
        }
    }

    fn set(&self, provider_id: &str, address: &Url, key: &ApiKey) -> Result<(), Error> {
        entry(provider_id)?
            .set_password(&seal(address, key))
            .map_err(|_| unavailable("The key could not be saved in the system keychain."))
    }

    fn delete(&self, provider_id: &str) -> Result<(), Error> {
        match entry(provider_id)?.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(_) => Err(unavailable(
                "The key could not be removed from the system keychain.",
            )),
        }
    }
}

// One secret holds both, so they cannot get out of step. Neither part has a line break.
fn seal(address: &Url, key: &ApiKey) -> String {
    format!(
        "{}\n{}",
        address.origin().ascii_serialization(),
        key.expose()
    )
}

fn unseal(secret: &str, address: &Url) -> Result<Option<ApiKey>, Error> {
    match secret.split_once('\n') {
        Some((saved, key)) if saved == address.origin().ascii_serialization() => {
            ApiKey::new(key).map(Some)
        }
        _ => Ok(None),
    }
}

/// Runs a keychain call, which blocks, off the async threads and gives up after `limit`.
/// A call that is given up on cannot be stopped, and may still finish later.
pub(crate) async fn bounded_call<T: Send + 'static>(
    limit: Duration,
    call: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    match tokio::time::timeout(limit, tokio::task::spawn_blocking(call)).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err(Error::internal("The system keychain call failed.")),
        Err(_) => Err(unavailable("The system keychain did not answer.")),
    }
}

// The keyring errors are dropped on purpose: some of their variants hold the secret.
fn entry(provider_id: &str) -> Result<Entry, Error> {
    let missing = |_| unavailable("There is no system keychain.");
    #[cfg(not(windows))]
    let entry = Entry::new(SERVICE, provider_id).map_err(missing)?;
    // The default on Windows copies a key to the user's other domain computers (S6).
    #[cfg(windows)]
    let entry = {
        // Sets up the store that the entry is built in.
        Entry::store_status()
            .as_ref()
            .map_err(|_| unavailable("There is no system keychain."))?;
        let local = std::collections::HashMap::from([("persistence", "Local")]);
        Entry {
            inner: keyring_core::Entry::new_with_modifiers(SERVICE, provider_id, &local)
                .map_err(missing)?,
        }
    };
    Ok(entry)
}

/// The key of `DEVFLOW_API_KEY`: read-only, for this process only. It is not stored, so it
/// goes to whatever address the chosen provider has.
pub struct OneKey(ApiKey);

impl OneKey {
    pub fn new(key: ApiKey) -> Self {
        Self(key)
    }
}

impl KeyStore for OneKey {
    fn get(&self, _: &str, _: &Url) -> Result<Option<ApiKey>, Error> {
        Ok(Some(ApiKey(self.0.0.clone())))
    }

    fn set(&self, _: &str, _: &Url, _: &ApiKey) -> Result<(), Error> {
        Err(read_only())
    }

    // Saying it succeeded would leave a stored key behind a changed address (S8).
    fn delete(&self, _: &str) -> Result<(), Error> {
        Err(read_only())
    }
}

fn read_only() -> Error {
    unavailable("Stored keys cannot be changed while DEVFLOW_API_KEY is used.")
}

fn unavailable(message: &str) -> Error {
    Error {
        code: ErrorCode::KeychainUnavailable,
        message: message.into(),
        detail: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_key_is_only_given_for_the_address_it_was_saved_for() {
        let url = |text| Url::parse(text).unwrap();
        let saved = seal(
            &url("https://api.example.com/v1"),
            &ApiKey::new("sk-1").unwrap(),
        );
        for same in ["https://api.example.com/v2", "https://API.example.com:443"] {
            let key = unseal(&saved, &url(same)).unwrap();
            assert_eq!(key.expect(same).expose(), "sk-1");
        }
        for other in [
            "http://api.example.com/v1",
            "https://other.example.com/v1",
            "https://api.example.com:8443/v1",
        ] {
            assert!(unseal(&saved, &url(other)).unwrap().is_none(), "{other}");
        }
        // Saved by 0.3.0 before the address was kept with it: asked for again.
        let old = unseal("sk-1", &url("https://api.example.com")).unwrap();
        assert!(old.is_none());
    }

    #[tokio::test]
    async fn a_keychain_that_never_answers_is_given_up_on() {
        let (release, held) = mpsc::channel::<()>();
        let call = move || {
            let _ = held.recv();
            Ok(())
        };
        let error = bounded_call(Duration::from_millis(20), call).await;
        assert_eq!(error.unwrap_err().code, ErrorCode::KeychainUnavailable);
        drop(release);
    }
}
