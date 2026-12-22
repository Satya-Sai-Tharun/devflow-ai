//! API keys: how they are held, stored and removed.

use std::collections::HashMap;
use std::sync::Mutex;

use devflow_engine::error::{Error, ErrorCode};
use devflow_engine::paths::DataDir;
use devflow_engine::secrets::{ApiKey, KeyStore, Keychain, OneKey};
use devflow_engine::store::providers::{Provider, ProviderKind};
use devflow_engine::store::{Store, new_id};

const MARKER: &str = "sk-marker-4f1c";

#[derive(Default)]
struct MemoryKeys(Mutex<HashMap<String, String>>);

impl KeyStore for MemoryKeys {
    fn get(&self, id: &str) -> Result<Option<ApiKey>, Error> {
        self.0
            .lock()
            .unwrap()
            .get(id)
            .map(|k| ApiKey::new(k))
            .transpose()
    }
    fn set(&self, id: &str, key: &ApiKey) -> Result<(), Error> {
        self.0
            .lock()
            .unwrap()
            .insert(id.into(), key.expose().into());
        Ok(())
    }
    fn delete(&self, id: &str) -> Result<(), Error> {
        self.0.lock().unwrap().remove(id);
        Ok(())
    }
}

/// A keychain that is locked or absent.
struct NoKeychain;

impl NoKeychain {
    fn error() -> Error {
        Error {
            code: ErrorCode::KeychainUnavailable,
            message: "no keychain".into(),
            detail: None,
        }
    }
}

impl KeyStore for NoKeychain {
    fn get(&self, _: &str) -> Result<Option<ApiKey>, Error> {
        Err(Self::error())
    }
    fn set(&self, _: &str, _: &ApiKey) -> Result<(), Error> {
        Err(Self::error())
    }
    fn delete(&self, _: &str) -> Result<(), Error> {
        Err(Self::error())
    }
}

async fn open() -> (tempfile::TempDir, DataDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = DataDir::at(tmp.path().join("data")).unwrap();
    let store = Store::open(&dir).await.unwrap();
    (tmp, dir, store)
}

fn provider(base_url: &str, needs_key: bool) -> Provider {
    Provider {
        id: String::new(),
        kind: ProviderKind::OpenAiCompatible,
        name: "p".into(),
        base_url: base_url.into(),
        needs_key,
        default_model: None,
        last_checked_at: None,
        last_check_error: None,
        created_at: 0,
    }
}

/// A saved provider with a stored key.
async fn with_key(store: &Store, keys: &MemoryKeys) -> Provider {
    let saved = store
        .save_provider(provider("https://api.example.com/v1", true), keys)
        .await
        .unwrap();
    keys.set(&saved.id, &ApiKey::new(MARKER).unwrap()).unwrap();
    saved
}

#[test]
fn a_key_never_prints() {
    #[derive(Debug)]
    #[allow(dead_code)]
    struct Holder {
        key: ApiKey,
    }
    let key = ApiKey::new(MARKER).unwrap();
    assert_eq!(format!("{key:?}"), "[key]");
    let holder = Holder { key };
    assert!(!format!("{holder:?} {holder:#?}").contains(MARKER));
}

#[test]
fn a_key_is_trimmed_and_checked() {
    assert_eq!(ApiKey::new("  abc \r\n").unwrap().expose(), "abc");
    assert!(ApiKey::new(&"k".repeat(1000)).is_ok());
    let long = "k".repeat(1001);
    for bad in ["", " \n", &long, "a\nb", "a\0b", "a\tb"] {
        let error = ApiKey::new(bad).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{bad:?}");
    }
    let error = ApiKey::new(&format!("{MARKER}\n{MARKER}")).unwrap_err();
    assert!(!format!("{error:?}").contains(MARKER));
}

#[tokio::test]
async fn changing_the_address_removes_the_key() {
    let (_tmp, _dir, store) = open().await;
    let keys = MemoryKeys::default();
    let saved = with_key(&store, &keys).await;

    // The same scheme, host and port, written another way.
    for same in [
        "https://api.example.com/v2",
        "https://API.example.com:443/v1",
    ] {
        let mut edit = saved.clone();
        edit.base_url = same.into();
        store.save_provider(edit, &keys).await.unwrap();
        assert!(keys.get(&saved.id).unwrap().is_some(), "{same}");
    }

    for other in [
        "http://localhost/v1",
        "https://other.example.com/v1",
        "https://api.example.com:8443/v1",
    ] {
        store.save_provider(saved.clone(), &keys).await.unwrap();
        keys.set(&saved.id, &ApiKey::new(MARKER).unwrap()).unwrap();
        let mut edit = saved.clone();
        edit.base_url = other.into();
        store.save_provider(edit, &keys).await.unwrap();
        assert!(keys.get(&saved.id).unwrap().is_none(), "{other}");
    }
}

#[tokio::test]
async fn deleting_a_provider_deletes_its_key() {
    let (_tmp, _dir, store) = open().await;
    let keys = MemoryKeys::default();
    let saved = with_key(&store, &keys).await;
    store.delete_provider(&saved.id, &keys).await.unwrap();
    assert!(keys.get(&saved.id).unwrap().is_none());
}

#[tokio::test]
async fn a_missing_keychain_is_a_clear_error() {
    let (_tmp, dir, store) = open().await;
    let saved = with_key(&store, &MemoryKeys::default()).await;

    let mut edit = saved.clone();
    edit.base_url = "https://other.example.com".into();
    let error = store.save_provider(edit, &NoKeychain).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::KeychainUnavailable);
    let error = store
        .delete_provider(&saved.id, &NoKeychain)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::KeychainUnavailable);

    // The old address stays, so the old key is never sent anywhere else.
    assert_eq!(store.provider(&saved.id).await.unwrap(), saved);
    for entry in std::fs::read_dir(dir.database().parent().unwrap()).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            let bytes = std::fs::read(&path).unwrap_or_default();
            let found = bytes.windows(MARKER.len()).any(|w| w == MARKER.as_bytes());
            assert!(!found, "the key is in {path:?}");
        }
    }
}

#[tokio::test]
async fn a_provider_without_a_key_needs_no_keychain() {
    let (_tmp, _dir, store) = open().await;
    let local = provider("http://localhost:11434", false);
    let mut saved = store.save_provider(local, &NoKeychain).await.unwrap();
    saved.base_url = "http://localhost:8080".into();
    store
        .save_provider(saved.clone(), &NoKeychain)
        .await
        .unwrap();
    store.delete_provider(&saved.id, &NoKeychain).await.unwrap();
}

#[tokio::test]
async fn the_key_from_the_environment_cannot_be_changed() {
    let keys = OneKey::new(ApiKey::new(MARKER).unwrap());
    assert_eq!(keys.get("any").unwrap().unwrap().expose(), MARKER);
    let other = ApiKey::new("other").unwrap();
    for result in [keys.set("any", &other), keys.delete("any")] {
        assert_eq!(result.unwrap_err().code, ErrorCode::KeychainUnavailable);
    }

    // So it cannot leave a stored key behind a changed address.
    let (_tmp, _dir, store) = open().await;
    let saved = with_key(&store, &MemoryKeys::default()).await;
    let mut edit = saved.clone();
    edit.base_url = "https://other.example.com".into();
    assert!(store.save_provider(edit, &keys).await.is_err());
}

#[test]
#[ignore = "writes to the keychain of this computer"]
fn the_real_keychain_round_trips() {
    let id = format!("test-{}", new_id());
    assert!(Keychain.get(&id).unwrap().is_none());
    Keychain.set(&id, &ApiKey::new(MARKER).unwrap()).unwrap();
    let stored = Keychain.get(&id);
    Keychain.delete(&id).unwrap();
    assert_eq!(stored.unwrap().unwrap().expose(), MARKER);
    assert!(Keychain.get(&id).unwrap().is_none());
    // Deleting what is not there is not an error.
    Keychain.delete(&id).unwrap();
}
