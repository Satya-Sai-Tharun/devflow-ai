//! Each command, called the way the window calls it.

use std::collections::HashMap;
use std::process::Command as Run;
use std::sync::{Arc, Mutex};

use devflow_engine::error::Error;
use devflow_engine::paths::DataDir;
use devflow_engine::provider::{BoxFuture, ModelInfo, Provider, ProviderError, Reply, Request};
use devflow_engine::secrets::{ApiKey, KeyStore};
use devflow_engine::store::providers::Provider as Saved;
use devflow_engine::{Engine, EngineOptions, ProviderSource};
use serde_json::{Value, json};
use tauri::test::{
    INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder, mock_context, noop_assets,
};
use tauri::webview::InvokeRequest;
use tauri::{Manager, WebviewWindow, WebviewWindowBuilder};
use url::Url;

use super::closing_question;

const KEY: &str = "sk-marker-9Zr4";

struct Models;

impl Provider for Models {
    fn complete<'a>(
        &'a self,
        _: &'a Request,
        _: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<Reply, ProviderError>> {
        Box::pin(std::future::pending())
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        Box::pin(async {
            Ok(vec![ModelInfo {
                id: "m".into(),
                name: "m".into(),
                context_window: None,
            }])
        })
    }
}

/// Keys in memory.
#[derive(Default)]
struct Memory(Mutex<HashMap<String, String>>);

impl KeyStore for Memory {
    fn get(&self, id: &str, _: &Url) -> Result<Option<ApiKey>, Error> {
        let keys = self.0.lock().unwrap();
        keys.get(id).map(|key| ApiKey::new(key)).transpose()
    }

    fn set(&self, id: &str, _: &Url, key: &ApiKey) -> Result<(), Error> {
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

struct Source;

impl ProviderSource for Source {
    fn build(&self, _: &Saved) -> Result<Box<dyn Provider>, Error> {
        Ok(Box::new(Models))
    }
}

struct World {
    data: tempfile::TempDir,
    repo: tempfile::TempDir,
    window: WebviewWindow<MockRuntime>,
    _app: tauri::App<MockRuntime>,
}

fn world() -> World {
    let data = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    for args in [
        &["init", "-q"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "commit",
            "-qm",
            "1",
            "--allow-empty",
        ],
    ] {
        let done = Run::new("git")
            .arg("-C")
            .arg(repo.path())
            .args(args)
            .status();
        assert!(done.unwrap().success());
    }
    let keys: Arc<dyn KeyStore> = Arc::new(Memory::default());
    let engine = tauri::async_runtime::block_on(Engine::open(EngineOptions {
        data_dir: DataDir::at(data.path().join("data")).unwrap(),
        keys,
        providers: Arc::new(Source),
    }))
    .unwrap();
    let app = super::register(mock_builder())
        .build(mock_context(noop_assets()))
        .unwrap();
    app.manage(engine);
    let window = WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    World {
        data,
        repo,
        window,
        _app: app,
    }
}

impl World {
    fn call(&self, name: &str, body: Value) -> Result<Value, Value> {
        let url = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        let request = InvokeRequest {
            cmd: name.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: url.parse().unwrap(),
            body: tauri::ipc::InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.to_string(),
        };
        get_ipc_response(&self.window, request).map(|body| body.deserialize().unwrap())
    }

    fn ok(&self, name: &str, input: Value) -> Value {
        match self.call(name, json!({ "input": input })) {
            Ok(value) => value,
            Err(error) => panic!("{name}: {error}"),
        }
    }

    /// A provider with a key, and a project for the repository.
    fn set_up(&self) -> (String, String) {
        let provider = json!({
            "id": "", "kind": "anthropic", "name": "p", "base_url": "https://example.com",
            "needs_key": true, "default_model": "m", "last_checked_at": null,
            "last_check_error": null, "created_at": 0,
        });
        let provider = self.ok("save_provider", json!({ "provider": provider, "key": KEY }));
        let project = json!({
            "id": "", "name": "r", "path": self.repo.path(), "provider_id": null, "model": null,
            "setup_command": null, "container_image": null, "created_at": 0, "last_opened_at": 0, "checks": [],
        });
        let project = self.ok("add_project", json!({ "project": project }));
        let id = |value: &Value| value["id"].as_str().unwrap().to_owned();
        (id(&provider), id(&project))
    }
}

#[test]
fn each_command_reaches_the_engine() {
    let w = world();
    let (provider, project) = w.set_up();

    assert_eq!(w.ok("app_status", json!(null))["setup_done"], true);
    assert_eq!(w.ok("list_providers", json!(null))[0]["has_key"], true);
    let models = w.ok("test_provider", json!({ "provider_id": provider }));
    assert_eq!(models[0]["id"], "m");
    let info = w.ok("inspect_folder", json!({ "path": w.repo.path() }));
    assert!(info["head"].is_string());
    let saved = w.ok("list_projects", json!(null))[0].clone();
    let mut changed = saved.clone();
    changed.as_object_mut().unwrap().remove("waiting");
    changed["name"] = "renamed".into();
    let updated = w.ok("update_project", json!({ "project": changed }));
    assert_eq!(updated["name"], "renamed");
    assert_eq!(
        w.ok("list_rules", json!({ "project_id": project })),
        json!([])
    );

    let task = w.ok(
        "create_task",
        json!({ "project_id": project, "prompt": "Do it" }),
    );
    let task = task["id"].as_str().unwrap();
    assert_eq!(w.ok("list_tasks", json!({}))[0]["id"], *task);
    assert_eq!(
        w.ok("get_task", json!({ "task_id": task }))["task"]["state"],
        "queued"
    );
    assert_eq!(w.ok("get_diff", json!({ "task_id": task })), json!([]));
    let follow = w.call(
        "follow_task",
        json!({ "input": { "task_id": task, "after_seq": 0 }, "channel": "__CHANNEL__:7" }),
    );
    w.ok("unfollow_task", json!({ "follow_id": follow.unwrap() }));
    assert_eq!(
        w.ok("cancel_task", json!({ "task_id": task }))["state"],
        "cancelled"
    );

    // Refused by the engine, which shows that they arrive there.
    for (name, input, code) in [
        ("continue_task", json!({ "task_id": task }), "conflict"),
        (
            "follow_up",
            json!({ "task_id": "no", "prompt": "x" }),
            "not_found",
        ),
        (
            "decide_approval",
            json!({ "approval_id": "no", "decision": "stop" }),
            "not_found",
        ),
        ("apply_changes", json!({ "task_id": task }), "not_found"),
        ("keep_branch", json!({ "task_id": task }), "not_found"),
        ("discard_changes", json!({ "task_id": task }), "not_found"),
        ("delete_rule", json!({ "rule_id": "no" }), "not_found"),
        (
            "open_key_page",
            json!({ "preset": "https://evil.example" }),
            "invalid_input",
        ),
    ] {
        let error = w.call(name, json!({ "input": input })).unwrap_err();
        assert_eq!(error["code"], code, "{name}: {error}");
    }

    w.ok("delete_task", json!({ "task_id": task }));
    let settings = w.ok("get_settings", json!(null));
    assert_eq!(
        w.ok("save_settings", json!({ "settings": settings })),
        settings
    );
    assert!(
        w.ok("preview_diagnostics", json!(null))
            .as_str()
            .unwrap()
            .contains("DevFlow")
    );
    let file = w.data.path().join("report.txt");
    w.ok("save_diagnostics", json!({ "path": file }));
    assert!(file.exists());
    w.ok("remove_project", json!({ "project_id": project }));
    w.ok("delete_provider", json!({ "provider_id": provider }));
    w.ok("delete_all_data", json!(null));
}

#[test]
fn an_error_keeps_its_code() {
    let w = world();
    let empty = tempfile::tempdir().unwrap();

    let error = w
        .call(
            "inspect_folder",
            json!({ "input": { "path": empty.path() } }),
        )
        .unwrap_err();

    assert_eq!(error["code"], "not_a_repository");
    assert!(error["message"].is_string());
}

#[test]
fn no_command_returns_a_key() {
    let w = world();
    let (provider, _) = w.set_up();

    let mut said = String::new();
    for name in [
        "list_providers",
        "preview_diagnostics",
        "get_settings",
        "app_status",
    ] {
        said.push_str(&w.ok(name, json!(null)).to_string());
    }
    said.push_str(
        &w.ok("test_provider", json!({ "provider_id": provider }))
            .to_string(),
    );

    assert!(!said.contains(KEY), "{said}");
}

#[test]
fn closing_with_work_running_asks() {
    assert_eq!(closing_question(0), None);
    assert_eq!(
        closing_question(1).as_deref(),
        Some("1 task is working. It will pause and you can continue it later.")
    );
    assert_eq!(
        closing_question(2).as_deref(),
        Some("2 tasks are working. They will pause and you can continue them later.")
    );
}
