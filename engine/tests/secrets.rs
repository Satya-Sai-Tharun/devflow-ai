//! API keys: how they are held, stored and removed.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use devflow_engine::error::{Error, ErrorCode};
use devflow_engine::paths::DataDir;
use devflow_engine::secrets::{ApiKey, KeyStore, Keychain, OneKey};
use devflow_engine::store::providers::{Provider, ProviderKind};
use devflow_engine::store::{Store, new_id};
use tokio::runtime::Handle;
use url::{Origin, Url};

const MARKER: &str = "sk-marker-4f1c";

#[derive(Default)]
struct MemoryKeys(Mutex<HashMap<String, (Origin, String)>>);

impl MemoryKeys {
    /// Whether anything is stored, for any address.
    fn holds(&self, id: &str) -> bool {
        self.0.lock().unwrap().contains_key(id)
    }
}

impl KeyStore for MemoryKeys {
    fn get(&self, id: &str, address: &Url) -> Result<Option<ApiKey>, Error> {
        let keys = self.0.lock().unwrap();
        let saved = keys
            .get(id)
            .filter(|(origin, _)| *origin == address.origin());
        saved.map(|(_, key)| ApiKey::new(key)).transpose()
    }
    fn set(&self, id: &str, address: &Url, key: &ApiKey) -> Result<(), Error> {
        let saved = (address.origin(), key.expose().into());
        self.0.lock().unwrap().insert(id.into(), saved);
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
    fn get(&self, _: &str, _: &Url) -> Result<Option<ApiKey>, Error> {
        Err(Self::error())
    }
    fn set(&self, _: &str, _: &Url, _: &ApiKey) -> Result<(), Error> {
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

fn url(text: &str) -> Url {
    Url::parse(text).unwrap()
}

/// A saved provider with a stored key.
async fn with_key(store: &Store, keys: &Arc<MemoryKeys>) -> Provider {
    let saved = store
        .save_provider(provider("https://api.example.com/v1", true), keys.clone())
        .await
        .unwrap();
    keys.set(
        &saved.id,
        &url(&saved.base_url),
        &ApiKey::new(MARKER).unwrap(),
    )
    .unwrap();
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
    let keys = Arc::new(MemoryKeys::default());
    let saved = with_key(&store, &keys).await;

    // The same scheme, host and port, written another way.
    for same in [
        "https://api.example.com/v2",
        "https://API.example.com:443/v1",
    ] {
        let mut edit = saved.clone();
        edit.base_url = same.into();
        store.save_provider(edit, keys.clone()).await.unwrap();
        assert!(keys.holds(&saved.id), "{same}");
    }

    for other in [
        "http://localhost/v1",
        "https://other.example.com/v1",
        "https://api.example.com:8443/v1",
    ] {
        store
            .save_provider(saved.clone(), keys.clone())
            .await
            .unwrap();
        keys.set(
            &saved.id,
            &url(&saved.base_url),
            &ApiKey::new(MARKER).unwrap(),
        )
        .unwrap();
        let mut edit = saved.clone();
        edit.base_url = other.into();
        store.save_provider(edit, keys.clone()).await.unwrap();
        assert!(!keys.holds(&saved.id), "{other}");
    }
}

/// A `set` for the old address can finish after the address was changed (issue #17).
#[tokio::test]
async fn a_late_save_of_a_key_does_not_follow_the_provider() {
    let (_tmp, _dir, store) = open().await;
    let keys = Arc::new(MemoryKeys::default());
    let saved = with_key(&store, &keys).await;
    let mut moved = saved.clone();
    moved.base_url = "https://other.example.com".into();
    let moved = store.save_provider(moved, keys.clone()).await.unwrap();

    let old = url(&saved.base_url);
    keys.set(&saved.id, &old, &ApiKey::new(MARKER).unwrap())
        .unwrap();
    assert!(
        keys.get(&saved.id, &url(&moved.base_url))
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn deleting_a_provider_deletes_its_key() {
    let (_tmp, _dir, store) = open().await;
    let keys = Arc::new(MemoryKeys::default());
    let saved = with_key(&store, &keys).await;
    store
        .delete_provider(&saved.id, keys.clone())
        .await
        .unwrap();
    assert!(!keys.holds(&saved.id));
}

#[tokio::test]
async fn a_missing_keychain_is_a_clear_error() {
    let (_tmp, _dir, store) = open().await;
    let saved = with_key(&store, &Arc::new(MemoryKeys::default())).await;

    let mut edit = saved.clone();
    edit.base_url = "https://other.example.com".into();
    let error = store
        .save_provider(edit, Arc::new(NoKeychain))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::KeychainUnavailable);
    let error = store
        .delete_provider(&saved.id, Arc::new(NoKeychain))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::KeychainUnavailable);

    // The old address stays, so the old key is never sent anywhere else.
    assert_eq!(store.provider(&saved.id).await.unwrap(), saved);
}

/// Without this, a key kept while unused could follow the provider to another address.
#[tokio::test]
async fn turning_the_key_off_removes_it() {
    let (_tmp, _dir, store) = open().await;
    let keys = Arc::new(MemoryKeys::default());
    let saved = with_key(&store, &keys).await;
    let mut off = saved.clone();
    off.needs_key = false;

    let locked = store.save_provider(off.clone(), Arc::new(NoKeychain)).await;
    assert_eq!(locked.unwrap_err().code, ErrorCode::KeychainUnavailable);
    assert_eq!(store.provider(&saved.id).await.unwrap(), saved);

    store.save_provider(off, keys.clone()).await.unwrap();
    assert!(!keys.holds(&saved.id));
}

#[tokio::test]
async fn a_refused_name_keeps_the_key() {
    let (_tmp, _dir, store) = open().await;
    let keys = Arc::new(MemoryKeys::default());
    let saved = with_key(&store, &keys).await;
    let mut other = provider("https://api.example.com", true);
    other.name = "taken".into();
    store.save_provider(other, keys.clone()).await.unwrap();

    let mut edit = saved.clone();
    edit.name = "taken".into();
    edit.base_url = "https://other.example.com".into();
    let error = store.save_provider(edit, keys.clone()).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(keys.holds(&saved.id));
}

/// A keychain that lets something happen while a key is being removed.
struct During<F>(F);

impl<F: Fn() + Send + Sync> KeyStore for During<F> {
    fn get(&self, _: &str, _: &Url) -> Result<Option<ApiKey>, Error> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &Url, _: &ApiKey) -> Result<(), Error> {
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), Error> {
        (self.0)();
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_changed_meanwhile_is_a_conflict() {
    let (_tmp, _dir, store) = open().await;
    let saved = with_key(&store, &Arc::new(MemoryKeys::default())).await;

    // Another save moves the provider between this one reading and writing it.
    let (second, runtime) = (store.clone(), Handle::current());
    let mut theirs = saved.clone();
    theirs.base_url = "https://second.example.com".into();
    let keys = During(move || {
        let save = second.save_provider(theirs.clone(), Arc::new(MemoryKeys::default()));
        runtime.block_on(save).unwrap();
    });
    let mut mine = saved.clone();
    mine.base_url = "https://first.example.com".into();
    let error = store.save_provider(mine, Arc::new(keys)).await.unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
    let row = store.provider(&saved.id).await.unwrap();
    assert_eq!(row.base_url, "https://second.example.com/");
}

/// The keychain blocks, so it must not run on a thread the runtime needs.
#[tokio::test]
async fn the_keychain_is_called_off_the_async_thread() {
    let (_tmp, _dir, store) = open().await;
    let saved = with_key(&store, &Arc::new(MemoryKeys::default())).await;
    let caller = std::thread::current().id();
    let keys = During(move || assert_ne!(std::thread::current().id(), caller));
    store
        .delete_provider(&saved.id, Arc::new(keys))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_provider_without_a_key_needs_no_keychain() {
    let (_tmp, _dir, store) = open().await;
    let local = provider("http://localhost:11434", false);
    let mut saved = store
        .save_provider(local, Arc::new(NoKeychain))
        .await
        .unwrap();
    saved.base_url = "http://localhost:8080".into();
    store
        .save_provider(saved.clone(), Arc::new(NoKeychain))
        .await
        .unwrap();
    store
        .delete_provider(&saved.id, Arc::new(NoKeychain))
        .await
        .unwrap();
}

#[tokio::test]
async fn the_key_from_the_environment_cannot_be_changed() {
    let keys = OneKey::new(ApiKey::new(MARKER).unwrap());
    assert_eq!(
        keys.get("any", &url("https://any.example.com"))
            .unwrap()
            .unwrap()
            .expose(),
        MARKER
    );
    let other = ApiKey::new("other").unwrap();
    for result in [
        keys.set("any", &url("https://any.example.com"), &other),
        keys.delete("any"),
    ] {
        assert_eq!(result.unwrap_err().code, ErrorCode::KeychainUnavailable);
    }

    // So it cannot leave a stored key behind a changed address.
    let (_tmp, _dir, store) = open().await;
    let saved = with_key(&store, &Arc::new(MemoryKeys::default())).await;
    let mut edit = saved.clone();
    edit.base_url = "https://other.example.com".into();
    assert!(store.save_provider(edit, Arc::new(keys)).await.is_err());
}

#[test]
#[ignore = "writes to the keychain of this computer"]
fn the_real_keychain_round_trips() {
    let id = format!("test-{}", new_id());
    // The longest key with a long host, to stay inside what Windows can hold.
    let host = format!(
        "https://{}.example.com:8443",
        vec!["h".repeat(60); 3].join(".")
    );
    let (address, other) = (url(&host), url("https://other.example.com"));
    let key = ApiKey::new(&"k".repeat(1000)).unwrap();
    assert!(Keychain.get(&id, &address).unwrap().is_none());
    Keychain.set(&id, &address, &key).unwrap();
    // Windows would otherwise copy the key to the user's other domain computers.
    #[cfg(windows)]
    let persistence = keyring::Entry::new("DevFlow", &id)
        .and_then(|entry| entry.inner.get_attributes())
        .map(|attributes| attributes.get("persistence").cloned());
    let stored = Keychain.get(&id, &address);
    let elsewhere = Keychain.get(&id, &other);
    Keychain.delete(&id).unwrap();
    assert_eq!(stored.unwrap().unwrap().expose(), key.expose());
    assert!(elsewhere.unwrap().is_none());
    assert!(Keychain.get(&id, &address).unwrap().is_none());
    #[cfg(windows)]
    assert_eq!(persistence.unwrap().as_deref(), Some("Local"));
    // Deleting what is not there is not an error.
    Keychain.delete(&id).unwrap();
}
