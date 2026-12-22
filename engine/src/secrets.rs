//! API keys (docs/SECURITY.md, S6 to S8). A key is in the system keychain and in memory only.

use std::fmt;

use keyring::{Entry, Error as KeyringError};

use crate::error::{Error, ErrorCode};

const SERVICE: &str = "DevFlow";
const MOST: usize = 1000;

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

/// Where keys are kept, by provider id. The calls block.
pub trait KeyStore: Send + Sync {
    fn get(&self, provider_id: &str) -> Result<Option<ApiKey>, Error>;
    fn set(&self, provider_id: &str, key: &ApiKey) -> Result<(), Error>;
    /// Deleting a key that is not there succeeds.
    fn delete(&self, provider_id: &str) -> Result<(), Error>;
}

/// The keychain of the system: Credential Manager, macOS Keychain or Secret Service.
pub struct Keychain;

impl KeyStore for Keychain {
    fn get(&self, provider_id: &str) -> Result<Option<ApiKey>, Error> {
        match entry(provider_id)?.get_password() {
            Ok(text) => ApiKey::new(&text).map(Some),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(_) => Err(unavailable("The system keychain could not be read.")),
        }
    }

    fn set(&self, provider_id: &str, key: &ApiKey) -> Result<(), Error> {
        entry(provider_id)?
            .set_password(key.expose())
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

// The keyring error is dropped on purpose: some of its variants hold the secret.
fn entry(provider_id: &str) -> Result<Entry, Error> {
    Entry::new(SERVICE, provider_id).map_err(|_| unavailable("There is no system keychain."))
}

/// The key of `DEVFLOW_API_KEY`: read-only, for this process only.
pub struct OneKey(ApiKey);

impl OneKey {
    pub fn new(key: ApiKey) -> Self {
        Self(key)
    }
}

impl KeyStore for OneKey {
    fn get(&self, _: &str) -> Result<Option<ApiKey>, Error> {
        Ok(Some(ApiKey(self.0.0.clone())))
    }

    fn set(&self, _: &str, _: &ApiKey) -> Result<(), Error> {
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
