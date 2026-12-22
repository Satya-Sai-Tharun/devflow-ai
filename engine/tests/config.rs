//! Providers, projects, command rules and settings.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use devflow_engine::error::{Error, ErrorCode};
use devflow_engine::paths::DataDir;
use devflow_engine::secrets::{ApiKey, KeyStore};
use devflow_engine::store::Store;
use devflow_engine::store::projects::{Check, Project};
use devflow_engine::store::providers::{Provider, ProviderKind, check_base_url};
use devflow_engine::store::settings::{Settings, Theme};
use sqlx::Connection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use url::Url;

/// These tests are not about keys; `secrets.rs` is.
struct NoKeys;

impl KeyStore for NoKeys {
    fn get(&self, _: &str, _: &Url) -> Result<Option<ApiKey>, Error> {
        Ok(None)
    }
    fn set(&self, _: &str, _: &Url, _: &ApiKey) -> Result<(), Error> {
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), Error> {
        Ok(())
    }
}

async fn open() -> (tempfile::TempDir, DataDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = DataDir::at(tmp.path().join("data")).unwrap();
    let store = Store::open(&dir).await.unwrap();
    (tmp, dir, store)
}

/// A connection that is not the store's, for rows the store cannot make yet.
async fn raw(dir: &DataDir) -> SqliteConnection {
    let options = SqliteConnectOptions::new()
        .filename(dir.database())
        .foreign_keys(true);
    SqliteConnection::connect_with(&options).await.unwrap()
}

fn folder(tmp: &tempfile::TempDir, name: &str) -> PathBuf {
    let path = tmp.path().join(name);
    fs::create_dir(&path).unwrap();
    path
}

fn provider(name: &str) -> Provider {
    Provider {
        id: String::new(),
        kind: ProviderKind::Anthropic,
        name: name.into(),
        base_url: "https://api.example.com".into(),
        needs_key: true,
        default_model: Some("model-a".into()),
        last_checked_at: None,
        last_check_error: None,
        created_at: 0,
    }
}

fn project(path: &Path) -> Project {
    Project {
        id: String::new(),
        name: "app".into(),
        path: path.to_owned(),
        provider_id: None,
        model: None,
        setup_command: None,
        container_image: None,
        container_network: false,
        created_at: 0,
        last_opened_at: 0,
        checks: Vec::new(),
    }
}

fn check(name: &str) -> Check {
    Check {
        name: name.into(),
        command: format!("run {name}"),
        timeout_s: 600,
    }
}

#[tokio::test]
async fn settings_have_the_specified_defaults() {
    let (_tmp, _dir, store) = open().await;
    assert_eq!(
        store.settings().await.unwrap(),
        Settings {
            token_limit: 2_000_000,
            cost_limit_microusd: Some(2_000_000),
            max_running: 2,
            theme: Theme::System,
            check_for_updates: false,
            command_notice_seen: false,
        }
    );
}

#[tokio::test]
async fn saved_settings_come_back() {
    let (_tmp, _dir, store) = open().await;
    let changed = Settings {
        token_limit: 5,
        cost_limit_microusd: None,
        max_running: 3,
        theme: Theme::Dark,
        check_for_updates: true,
        command_notice_seen: true,
    };
    store.save_settings(&changed).await.unwrap();
    assert_eq!(store.settings().await.unwrap(), changed);

    for wrong in [
        Settings {
            token_limit: 0,
            ..changed.clone()
        },
        Settings {
            cost_limit_microusd: Some(0),
            ..changed.clone()
        },
        Settings {
            max_running: 0,
            ..changed.clone()
        },
    ] {
        let error = store.save_settings(&wrong).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{wrong:?}");
    }
    assert_eq!(store.settings().await.unwrap(), changed);
}

#[tokio::test]
async fn an_unknown_setting_is_ignored_and_kept() {
    let (_tmp, dir, store) = open().await;
    let mut db = raw(&dir).await;
    sqlx::query("INSERT INTO settings VALUES ('from_a_newer_app', '[1]'), ('theme', '7')")
        .execute(&mut db)
        .await
        .unwrap();

    // A value that cannot be read gives the default too.
    let settings = store.settings().await.unwrap();
    assert_eq!(settings.theme, Theme::System);
    store.save_settings(&settings).await.unwrap();

    let kept: String =
        sqlx::query_scalar("SELECT value FROM settings WHERE key = 'from_a_newer_app'")
            .fetch_one(&mut db)
            .await
            .unwrap();
    assert_eq!(kept, "[1]");
}

#[test]
fn http_is_only_allowed_for_this_computer() {
    for url in [
        "http://localhost",
        "http://localhost:11434/v1",
        "http://127.0.0.1",
        "http://[::1]",
        "https://example.com/v1",
    ] {
        assert!(check_base_url(url).is_ok(), "{url}");
    }
    for url in [
        "http://example.com",
        "http://127.0.0.1.example.com",
        "http://localhost@example.com",
        "https://user@example.com",
        "https://:secret@example.com",
        "http://user@localhost",
        "https://example.com/v1?key=secret",
        "https://example.com/v1?",
        "http://localhost?key=secret",
        "https://example.com/v1#key=secret",
        "file:///x",
        "ftp://localhost",
        "localhost:11434",
        "",
    ] {
        let error = check_base_url(url).expect_err(url);
        assert_eq!(error.code, ErrorCode::InvalidInput, "{url}");
        assert_eq!(error.detail.as_deref(), Some("base_url"), "{url}");
    }
}

#[tokio::test]
async fn a_provider_is_saved_listed_and_changed() {
    let (_tmp, _dir, store) = open().await;
    let saved = store
        .save_provider(provider("b"), Arc::new(NoKeys))
        .await
        .unwrap();
    assert!(!saved.id.is_empty());
    assert!(saved.created_at > 0);
    assert_eq!(saved.base_url, "https://api.example.com/");
    assert_eq!(store.provider(&saved.id).await.unwrap(), saved);

    let mut changed = saved.clone();
    changed.kind = ProviderKind::OpenAiCompatible;
    changed.needs_key = false;
    changed.created_at = 1;
    let changed = store
        .save_provider(changed, Arc::new(NoKeys))
        .await
        .unwrap();
    assert_eq!(changed.created_at, saved.created_at);
    assert_eq!(changed.kind, ProviderKind::OpenAiCompatible);

    store
        .save_provider(provider("a"), Arc::new(NoKeys))
        .await
        .unwrap();
    let names: Vec<_> = store
        .providers()
        .await
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["a", "b"]);
}

#[tokio::test]
async fn a_wrong_provider_is_refused() {
    let (_tmp, _dir, store) = open().await;
    store
        .save_provider(provider("a"), Arc::new(NoKeys))
        .await
        .unwrap();

    let taken = store
        .save_provider(provider("a"), Arc::new(NoKeys))
        .await
        .unwrap_err();
    assert_eq!(taken.code, ErrorCode::Conflict);
    for name in ["".to_owned(), "n".repeat(101)] {
        let error = store
            .save_provider(provider(&name), Arc::new(NoKeys))
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
    let mut plain = provider("b");
    plain.base_url = "http://example.com".into();
    let error = store
        .save_provider(plain, Arc::new(NoKeys))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);

    let mut gone = provider("c");
    gone.id = "no-such-id".into();
    let error = store
        .save_provider(gone, Arc::new(NoKeys))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = store
        .delete_provider("no-such-id", Arc::new(NoKeys))
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert_eq!(store.providers().await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_provider_in_use_can_be_deleted() {
    let (tmp, dir, store) = open().await;
    let used = store
        .save_provider(provider("a"), Arc::new(NoKeys))
        .await
        .unwrap();
    let mut new = project(&folder(&tmp, "repo"));
    new.provider_id = Some(used.id.clone());
    let saved = store.save_project(new).await.unwrap();
    let mut db = raw(&dir).await;
    sqlx::query(
        "INSERT INTO tasks (id, project_id, title, prompt, provider_id, model, token_limit,
                            created_at, updated_at)
         VALUES ('t', ?, 't', 't', ?, 'm', 1, 0, 0)",
    )
    .bind(&saved.id)
    .bind(&used.id)
    .execute(&mut db)
    .await
    .unwrap();

    store
        .delete_provider(&used.id, Arc::new(NoKeys))
        .await
        .unwrap();

    assert_eq!(store.project(&saved.id).await.unwrap().provider_id, None);
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM tasks WHERE id = 't' AND provider_id IS NULL")
            .fetch_one(&mut db)
            .await
            .unwrap();
    assert_eq!(left, 1);
}

#[tokio::test]
async fn one_folder_is_one_project() {
    let (tmp, _dir, store) = open().await;
    let repo = folder(&tmp, "Repo");
    let first = store.save_project(project(&repo)).await.unwrap();
    assert!(!first.path.to_str().unwrap().starts_with(r"\\?\"));

    let link = tmp.path().join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&repo, &link).unwrap();
    // A junction needs no special right, unlike a Windows symlink.
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([&link, &repo])
            .output()
            .unwrap()
            .status
            .success()
    );

    let mut others = vec![repo.join("."), link];
    if cfg!(windows) {
        others.push(tmp.path().join("REPO"));
    }
    for other in others {
        let mut again = project(&other);
        again.name = "another name".into();
        let found = store.save_project(again).await.unwrap();
        assert_eq!(found, first, "{other:?}");
    }
    assert_eq!(
        store.projects().await.unwrap(),
        std::slice::from_ref(&first)
    );

    // Another project cannot be moved onto it.
    let mut second = store
        .save_project(project(&folder(&tmp, "second")))
        .await
        .unwrap();
    second.path = repo;
    let error = store.save_project(second).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
}

#[tokio::test]
async fn saving_a_project_replaces_its_checks_in_order() {
    let (tmp, _dir, store) = open().await;
    let mut new = project(&folder(&tmp, "repo"));
    new.checks = vec![check("test"), check("lint")];
    let mut saved = store.save_project(new).await.unwrap();
    assert_eq!(saved.checks, [check("test"), check("lint")]);

    saved.checks = vec![check("build"), check("test")];
    saved.setup_command = Some("npm ci".into());
    saved.model = Some("m".into());
    let changed = store.save_project(saved.clone()).await.unwrap();
    assert_eq!(changed, saved);
    assert_eq!(store.project(&saved.id).await.unwrap(), saved);

    // A refused save changes nothing.
    let mut wrong = saved.clone();
    wrong.name = "renamed".into();
    wrong.checks = vec![check("a"), check("")];
    let error = store.save_project(wrong).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(store.project(&saved.id).await.unwrap(), saved);
}

#[tokio::test]
async fn a_wrong_project_is_refused() {
    let (tmp, _dir, store) = open().await;
    let repo = folder(&tmp, "repo");
    let file = tmp.path().join("file");
    fs::write(&file, "").unwrap();

    let mut long_check = check("c");
    long_check.timeout_s = 3601;
    let wrong = [
        project(&tmp.path().join("missing")),
        project(&file),
        Project {
            name: String::new(),
            ..project(&repo)
        },
        Project {
            setup_command: Some(String::new()),
            container_image: None,
            container_network: false,
            ..project(&repo)
        },
        Project {
            provider_id: Some("no-such-id".into()),
            ..project(&repo)
        },
        Project {
            checks: vec![long_check],
            ..project(&repo)
        },
    ];
    for wrong in wrong {
        let error = store.save_project(wrong.clone()).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{wrong:?}");
    }
    assert_eq!(store.projects().await.unwrap(), []);
}

#[tokio::test]
async fn rules_keep_the_exact_text_and_go_with_their_project() {
    let (tmp, _dir, store) = open().await;
    let saved = store
        .save_project(project(&folder(&tmp, "repo")))
        .await
        .unwrap();

    let rule = store.add_rule(&saved.id, "npm test ").await.unwrap();
    assert_eq!(rule.command, "npm test ");
    // Always allow for the same text twice is one rule.
    assert_eq!(store.add_rule(&saved.id, "npm test ").await.unwrap(), rule);
    let other = store.add_rule(&saved.id, "npm test").await.unwrap();
    assert_eq!(
        store.rules(&saved.id).await.unwrap(),
        [rule.clone(), other.clone()]
    );

    let empty = store.add_rule(&saved.id, "").await.unwrap_err();
    assert_eq!(empty.code, ErrorCode::InvalidInput);
    let nowhere = store.add_rule("no-such-id", "ls").await.unwrap_err();
    assert_eq!(nowhere.code, ErrorCode::NotFound);

    store.delete_rule(&other.id).await.unwrap();
    assert_eq!(store.rules(&saved.id).await.unwrap(), [rule]);
    let gone = store.delete_rule(&other.id).await.unwrap_err();
    assert_eq!(gone.code, ErrorCode::NotFound);

    store.delete_project(&saved.id).await.unwrap();
    assert_eq!(store.rules(&saved.id).await.unwrap(), []);
    let error = store.project(&saved.id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = store.delete_project(&saved.id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn the_image_is_saved_with_the_project() {
    let (_tmp, _dir, store) = open().await;
    let folder = tempfile::tempdir().unwrap();
    let mut wanted = project(folder.path());
    wanted.container_image = Some("node:24".into());

    let saved = store.save_project(wanted).await.unwrap();

    assert_eq!(saved.container_image.as_deref(), Some("node:24"));
    let listed = store.projects().await.unwrap();
    assert_eq!(listed[0].container_image.as_deref(), Some("node:24"));
    // No network for checks and agent commands, unless the project says so.
    assert!(!listed[0].container_network);
    let mut open = saved;
    open.container_network = true;
    assert!(store.save_project(open).await.unwrap().container_network);
    assert!(store.projects().await.unwrap()[0].container_network);
}

#[tokio::test]
async fn an_empty_image_means_no_container() {
    let (_tmp, _dir, store) = open().await;
    let folder = tempfile::tempdir().unwrap();
    let mut wanted = project(folder.path());
    wanted.container_image = Some("  ".into());

    let saved = store.save_project(wanted).await.unwrap();

    assert_eq!(saved.container_image, None);
}

#[tokio::test]
async fn an_image_name_cannot_be_an_option() {
    let (_tmp, _dir, store) = open().await;
    let folder = tempfile::tempdir().unwrap();
    for name in ["--privileged", "-v", "node:24 --privileged", "node\n24"] {
        let mut wanted = project(folder.path());
        wanted.container_image = Some(name.into());

        let refused = store.save_project(wanted).await.unwrap_err();

        assert_eq!(refused.code, ErrorCode::InvalidInput, "{name:?}");
    }
}
