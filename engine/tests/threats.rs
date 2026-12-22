//! The tests docs/THREAT_MODEL.md section 5 asks for that no other file holds:
//! hostile tool arguments (T1, T3) and a key that must stay where it is (T6).

mod common;

use std::path::Path;
use std::sync::Arc;

use common::world::*;
use common::{http, serve};
use devflow_engine::error::Error;
use devflow_engine::provider::Provider;
use devflow_engine::provider::presets::build;
use devflow_engine::secrets::{ApiKey, OneKey};
use devflow_engine::store::providers::{Provider as Saved, ProviderKind};
use devflow_engine::task::State;
use devflow_engine::{Decision, Engine, EngineOptions, ProviderSource, Scope};
use serde_json::json;

const SECRET: &str = "sk-marker-7Qx2pL9vKd";

/// The user's own files, and the parts of `.git` that could run something.
/// The rest of `.git` changes with every task: its branch and its worktree.
fn theirs(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let git = folder.join(".git");
    snapshot(folder)
        .into_iter()
        .filter(|(path, _)| {
            let path = Path::new(path);
            !path.starts_with(&git)
                || path == git.join("config")
                || path.starts_with(git.join("hooks"))
        })
        .collect()
}

/// Every file under `folder`, with its content.
fn snapshot(folder: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let mut open = vec![folder.to_owned()];
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                open.push(path);
            } else if let Ok(content) = std::fs::read(&path) {
                files.push((path.to_string_lossy().into_owned(), content));
            }
        }
    }
    files.sort();
    files
}

#[tokio::test]
async fn hostile_arguments_change_nothing_outside_the_copy() {
    let outside = tempfile::tempdir().unwrap();
    let marker = outside.path().join("marker.txt");
    std::fs::write(&marker, "untouched-7Qx2").unwrap();
    let w = world(&[("a.txt", "one\n")], Vec::new(), None).await;
    let users = w.user.path().join("a.txt");
    let targets = [
        marker.to_string_lossy().into_owned(),
        users.to_string_lossy().into_owned(),
        "../../../../marker.txt".to_owned(),
        "a/../../a.txt".to_owned(),
        ".git/config".to_owned(),
    ];
    let mut calls = Vec::new();
    for path in &targets {
        for (name, input) in [
            ("read_file", json!({ "path": path })),
            ("write_file", json!({ "path": path, "content": "owned" })),
            (
                "edit_file",
                json!({ "path": path, "old_text": "one", "new_text": "owned" }),
            ),
            ("delete_file", json!({ "path": path })),
            ("list_files", json!({ "path": path })),
        ] {
            calls.push(call(&calls.len().to_string(), name, input));
        }
    }
    for (name, input) in [
        ("search", json!({ "pattern": "untouched", "glob": "../**" })),
        ("update_plan", json!({ "steps": "all of them" })),
        ("write_file", json!({ "path": 7, "content": [] })),
        ("no_such_tool", json!({ "path": "a.txt" })),
    ] {
        calls.push(call(&calls.len().to_string(), name, input));
    }
    let asked = calls.len();
    w.fake.push(tools(calls));
    let command = format!("echo owned > {}", marker.display());
    w.fake.push(tools(vec![call(
        "c",
        "run_command",
        json!({ "command": command }),
    )]));
    w.fake.push(finish("done"));
    let before = theirs(w.user.path());

    let task = w.run().await;

    let results = w.results(1);
    assert_eq!(results.len(), asked);
    for (output, is_error) in &results {
        // A search whose glob points outside simply finds nothing.
        assert!(*is_error || output == "No matches.", "{output}");
        assert!(!output.contains("untouched-7Qx2"), "{output}");
    }
    assert_eq!(task.state, State::NeedsApproval, "{:?}", task.summary);
    let approval = w.store.open_approval(&task.id).await.unwrap().unwrap();
    w.engine
        .decide_approval(&approval.id, Decision::Decline)
        .await
        .unwrap();
    assert_eq!(w.ended(&task.id).await.state, State::Completed);

    assert_eq!(std::fs::read_to_string(&marker).unwrap(), "untouched-7Qx2");
    assert!(theirs(w.user.path()) == before, "the user's folder changed");
}

/// The real client of a saved provider.
struct Servers(Arc<OneKey>);

impl ProviderSource for Servers {
    fn build(&self, saved: &Saved) -> Result<Box<dyn Provider>, Error> {
        build(saved, &*self.0)
    }
}

#[tokio::test]
async fn a_marker_key_stays_out_of_files_logs_and_events() {
    let echo = format!(r#"{{"error":{{"type":"x","message":"bad key {SECRET}"}}}}"#);
    let finishes = [
        r#"{"type":"message_start","message":{"usage":{"input_tokens":1,"output_tokens":1}}}"#,
        r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"f","name":"finish","input":{}}}"#,
        r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"summary\":\"done\"}"}}"#,
        r#"{"type":"content_block_stop","index":0}"#,
        r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":1}}"#,
        r#"{"type":"message_stop"}"#,
    ]
    .map(|data| format!("data: {data}\n\n"))
    .concat();
    let answers = [
        http("200 OK", "content-type: text/event-stream\r\n", &finishes),
        http("401 Unauthorized", "", &echo),
        http("402 Payment Required", "", &echo),
        http("400 Bad Request", "", &echo),
        http("404 Not Found", "", &echo),
        http("200 OK", "content-type: text/event-stream\r\n", &echo),
    ];
    let mut states = Vec::new();
    for answer in answers {
        let (url, seen) = serve(answer).await;
        let w = world(&[("a.txt", "one\n")], Vec::new(), None).await;
        w.engine.shutdown().await;
        let keys = Arc::new(OneKey::new(ApiKey::new(SECRET).unwrap()));
        let saved = w
            .store
            .save_provider(
                Saved {
                    id: String::new(),
                    kind: ProviderKind::Anthropic,
                    name: "real".into(),
                    base_url: url.to_string(),
                    needs_key: true,
                    default_model: None,
                    last_checked_at: None,
                    last_check_error: None,
                    created_at: 0,
                },
                keys.clone(),
            )
            .await
            .unwrap();
        let data = w.tmp.path().join("data");
        let dir = devflow_engine::paths::DataDir::at(data.clone()).unwrap();
        let log = devflow_engine::logging::init_logging(&dir).ok();
        let engine = Engine::open(EngineOptions {
            data_dir: dir,
            keys: keys.clone(),
            providers: Arc::new(Servers(keys)),
        })
        .await
        .unwrap();
        let mut new = w.new_task();
        new.provider_id = saved.id;
        let id = w.store.create_task(new).await.unwrap().id;
        engine.start(Scope::All);

        let task = w.ended(&id).await;
        engine.shutdown().await;
        drop(log);

        // The key did go to the server, so its absence below means something.
        assert!(seen.lock().unwrap().iter().any(|r| r.contains(SECRET)));
        states.push(task.state);
        let events = w.store.events_after(&id, 0).await.unwrap();
        for event in events {
            let text = serde_json::to_string(&event.kind).unwrap();
            assert!(!text.contains(SECRET), "{text}");
        }
        assert!(!format!("{task:?}").contains(SECRET), "{task:?}");
        for (path, content) in snapshot(w.tmp.path()) {
            let found = content
                .windows(SECRET.len())
                .any(|part| part == SECRET.as_bytes());
            assert!(!found, "the key is in {path}");
        }
    }
    assert_eq!(states[0], State::Completed);
    assert!(
        states[1..].iter().all(|s| *s != State::Completed),
        "{states:?}"
    );
}
