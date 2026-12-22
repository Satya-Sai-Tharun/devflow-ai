//! What DevFlow keeps, shows and deletes (docs/SECURITY.md, S7; ADR 0022).

mod common;

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use common::world::*;
use devflow_engine::error::Error;
use devflow_engine::secrets::{ApiKey, KeyStore, OneKey};
use devflow_engine::store::ChangeStatus;
use devflow_engine::store::settings::Settings;
use devflow_engine::task::State;
use devflow_engine::{Engine, EngineOptions, Scope};
use serde_json::json;
use url::Url;

const KEY: &str = "sk-marker-key-7f3a";

/// The text of every file under `folder`.
fn all_text(folder: &Path) -> String {
    let mut text = String::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            text.push_str(&all_text(&entry.path()));
        } else if let Ok(bytes) = std::fs::read(entry.path()) {
            text.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    text
}

#[tokio::test]
async fn a_marker_key_is_nowhere() {
    let show = if cfg!(windows) { "set" } else { "env" };
    let script = vec![
        tools(vec![call("1", "run_command", json!({ "command": show }))]),
        finish("ok"),
    ];
    let w = world(&[("a.txt", "one\n")], script, None).await;
    w.store.add_rule(&w.project.id, show).await.unwrap();
    let mut options = w.options();
    options.keys = Arc::new(OneKey::new(ApiKey::new(KEY).unwrap()));
    let engine = Engine::open(options).await.unwrap();

    let id = w.store.create_task(w.new_task()).await.unwrap().id;
    engine.start(Scope::All);
    let task = w.ended(&id).await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    let mut kept = all_text(&w.tmp.path().join("data"));
    kept.push_str(&engine.preview_diagnostics("1.0").await.unwrap());
    kept.push_str(&format!("{:?}", w.fake.requests()));
    kept.push_str(&format!(
        "{:?}",
        w.store.events_after(&id, 0).await.unwrap()
    ));
    assert!(!kept.contains(KEY));
}

#[tokio::test]
async fn diagnostics_hold_no_content() {
    let script = vec![
        tools(vec![
            write_call("1", "marker-path.txt", "MARKER-FILE\n"),
            call(
                "2",
                "run_command",
                json!({ "command": "echo MARKER-COMMAND" }),
            ),
        ]),
        finish("MARKER-SUMMARY"),
    ];
    let w = world(&[("a.txt", "one\n")], script, None).await;
    w.store
        .add_rule(&w.project.id, "echo MARKER-COMMAND")
        .await
        .unwrap();
    let mut new = w.new_task();
    new.prompt = "MARKER-PROMPT".into();
    let id = w.store.create_task(new).await.unwrap().id;
    w.engine.start(Scope::All);
    w.ended(&id).await;

    let report = w.engine.preview_diagnostics("1.0").await.unwrap();

    assert!(report.contains("DevFlow 1.0"));
    for marker in ["MARKER", "marker-path", "example.com"] {
        assert!(!report.contains(marker), "{marker} in {report}");
    }
    assert!(
        !report.contains(w.user.path().to_str().unwrap()),
        "{report}"
    );
}

#[tokio::test]
async fn the_preview_is_what_is_saved() {
    let w = world(&[("a.txt", "one\n")], Vec::new(), None).await;
    let file = w.tmp.path().join("report.txt");
    // Nothing to save before it was shown.
    assert!(w.engine.save_diagnostics(&file).await.is_err());

    let shown = w.engine.preview_diagnostics("1.0").await.unwrap();
    w.store.delete_project(&w.project.id).await.unwrap();
    w.engine.save_diagnostics(&file).await.unwrap();

    assert_eq!(std::fs::read_to_string(file).unwrap(), shown);
}

#[tokio::test]
async fn deleting_a_task_leaves_nothing() {
    let script = vec![
        tools(vec![write_call("1", "b.txt", "MARKER-CONTENT\n")]),
        finish("MARKER-SUMMARY"),
    ];
    let w = world(&[("a.txt", "one\n")], script, None).await;
    let mut new = w.new_task();
    new.prompt = "MARKER-PROMPT".into();
    let id = w.store.create_task(new).await.unwrap().id;
    w.engine.start(Scope::All);
    let task = w.ended(&id).await;
    let database = w.tmp.path().join("data");
    assert!(all_text(&database).contains("MARKER-PROMPT"));

    w.engine.delete_task(&id).await.unwrap();

    assert!(w.store.task(&id).await.is_err());
    assert!(!Path::new(&task.worktree_path.unwrap()).exists());
    let branch = task.branch.unwrap();
    assert_eq!(
        git_output(w.user.path(), &["branch", "--list", &branch]),
        ""
    );
    for name in ["devflow.db", "devflow.db-wal"] {
        let bytes = std::fs::read(database.join(name)).unwrap_or_default();
        assert!(
            !String::from_utf8_lossy(&bytes).contains("MARKER"),
            "{name}"
        );
    }
}

/// A keychain the test can look into.
#[derive(Default)]
struct Keys(Mutex<HashSet<String>>);

impl KeyStore for Keys {
    fn get(&self, _: &str, _: &Url) -> Result<Option<ApiKey>, Error> {
        ApiKey::new("k").map(Some)
    }

    fn set(&self, provider: &str, _: &Url, _: &ApiKey) -> Result<(), Error> {
        self.0.lock().unwrap().insert(provider.into());
        Ok(())
    }

    fn delete(&self, provider: &str) -> Result<(), Error> {
        self.0.lock().unwrap().remove(provider);
        Ok(())
    }
}

#[tokio::test]
async fn delete_all_removes_keys_worktrees_and_branches() {
    let script = vec![
        tools(vec![write_call("1", "b.txt", "b\n")]),
        finish("one"),
        tools(vec![write_call("2", "c.txt", "c\n")]),
        finish("two"),
        tools(vec![write_call("3", "d.txt", "d\n")]),
        finish("three"),
    ];
    let w = world(&[("a.txt", "one\n")], script, None).await;
    let keys = Arc::new(Keys::default());
    keys.0.lock().unwrap().insert(w.provider.clone());
    let options = EngineOptions {
        keys: keys.clone(),
        ..w.options()
    };
    let engine = Engine::open(options).await.unwrap();
    // Work with a follow-up, and work whose branch the user kept.
    let first = w.run().await;
    let next = w.engine.follow_up(&first.id, "more").await.unwrap();
    w.ended(&next.id).await;
    let kept = w.store.create_task(w.new_task()).await.unwrap().id;
    let kept = w.ended(&kept).await;
    w.store
        .decide_change_set(&kept.id, ChangeStatus::BranchKept)
        .await
        .unwrap();
    let mut settings = w.store.settings().await.unwrap();
    settings.token_limit = 12_345;
    w.store.save_settings(&settings).await.unwrap();
    let data = w.tmp.path().join("data");
    std::fs::write(data.join("logs/devflow.old.log"), "old").unwrap();
    std::fs::write(data.join("backups/devflow-1.db"), "old").unwrap();

    engine.delete_all_data().await.unwrap();

    assert!(keys.0.lock().unwrap().is_empty());
    assert!(w.store.providers().await.unwrap().is_empty());
    assert!(w.store.projects().await.unwrap().is_empty());
    assert!(w.store.task(&first.id).await.is_err());
    assert_eq!(w.store.settings().await.unwrap(), Settings::default());
    for folder in ["worktrees", "logs", "backups"] {
        assert_eq!(std::fs::read_dir(data.join(folder)).unwrap().count(), 0);
    }
    // The user's folder and the branch they kept stay.
    assert!(w.user.path().join("a.txt").exists());
    let branches = git_output(w.user.path(), &["branch", "--list", "devflow/*"]);
    assert_eq!(branches.lines().count(), 1, "{branches}");
    assert!(branches.contains(&kept.branch.unwrap()), "{branches}");
}
