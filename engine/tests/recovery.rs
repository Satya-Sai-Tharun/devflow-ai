//! The engine is killed for real, at each step, and the task goes on from what
//! was saved (docs/AGENT_RUNTIME.md, "Stopping and continuing").

mod common;

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use common::world::*;
use devflow_engine::paths::DataDir;
use devflow_engine::provider::Stop;
use devflow_engine::provider::fake::{Fake, Step};
use devflow_engine::secrets::{ApiKey, OneKey};
use devflow_engine::store::projects::Check;
use devflow_engine::store::{NewTask, Task};
use devflow_engine::task::{BlockReason, State, TerminalReason};
use devflow_engine::{Continue, Engine, EngineOptions, Scope};
use serde_json::json;

const ADD_LINE: &str = "echo x>> log.txt";

fn work() -> Step {
    tools(vec![
        write_call("w", "new.txt", "hello\n"),
        call("c", "run_command", json!({ "command": ADD_LINE })),
    ])
}

/// The other process. Does nothing unless a test below started it.
#[tokio::test]
async fn child_engine() {
    let Ok(data) = std::env::var("DEVFLOW_TEST_DATA") else {
        return;
    };
    let script = match std::env::var("DEVFLOW_TEST_CUT").as_deref() {
        Ok("text") => vec![reply(Stop::MaxTokens, vec![text("half")])],
        Ok("call") => vec![reply(
            Stop::MaxTokens,
            vec![write_call("w", "new.txt", "half")],
        )],
        _ => vec![work(), finish("done")],
    };
    let fake = Arc::new(Fake::new(script));
    let engine = Engine::open(EngineOptions {
        data_dir: DataDir::at(PathBuf::from(data)).unwrap(),
        keys: Arc::new(OneKey::new(ApiKey::new("k").unwrap())),
        providers: Arc::new(Source::new(fake)),
    })
    .await
    .unwrap();
    engine.start(Scope::All);
    tokio::time::sleep(Duration::from_secs(60)).await;
    panic!("the engine was not killed");
}

/// Runs a task in another process that dies at `point`. The world's own model
/// says `rest` afterwards.
async fn killed_at(point: &str, rest: Vec<Step>) -> (World, Task) {
    killed_with("", point, rest).await
}

async fn killed_with(cut: &str, point: &str, rest: Vec<Step>) -> (World, Task) {
    let mut w = world(&[("a.txt", "one\n")], rest, None).await;
    w.project.checks = vec![Check {
        name: "t".into(),
        command: "exit 0".into(),
        timeout_s: 60,
    }];
    w.project = w.store.save_project(w.project.clone()).await.unwrap();
    w.store.add_rule(&w.project.id, ADD_LINE).await.unwrap();
    let new = NewTask {
        project_id: w.project.id.clone(),
        parent_id: None,
        prompt: "Do the thing".into(),
        provider_id: w.provider.clone(),
        model: "m".into(),
        token_limit: 1_000_000,
        cost_limit_microusd: None,
    };
    let id = w.store.create_task(new).await.unwrap().id;

    let status = Command::new(std::env::current_exe().unwrap())
        .args(["child_engine", "--exact"])
        .env("DEVFLOW_TEST_DATA", w.tmp.path().join("data"))
        .env("DEVFLOW_TEST_DIE_AT", point)
        .env("DEVFLOW_TEST_CUT", cut)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!status.success(), "{point}");
    let task = w.store.task(&id).await.unwrap();
    assert_eq!(task.state, State::Running, "{point}");

    // Its last sign of life is made old, so that nobody has to wait for that.
    w.sql("UPDATE tasks SET heartbeat_at = 0").await;
    w.engine.start(Scope::All);
    let task = w.ended(&id).await;
    assert_eq!(task.block_reason, Some(BlockReason::Interrupted), "{point}");
    w.engine
        .continue_task(&id, Continue::default())
        .await
        .unwrap();
    let task = w.ended(&id).await;
    (w, task)
}

fn read(task: &Task, name: &str) -> String {
    let folder = PathBuf::from(task.worktree_path.as_ref().unwrap());
    std::fs::read_to_string(folder.join(name)).unwrap_or_default()
}

#[tokio::test]
async fn killed_at_every_step() {
    let points = [
        ("reply_saved", vec![finish("done")]),
        ("call_started", vec![finish("done")]),
        ("file_done", vec![finish("done")]),
        ("command_done", vec![finish("done")]),
        ("result_saved", vec![finish("done")]),
        ("checking", Vec::new()),
        ("committed", Vec::new()),
    ];
    for (point, rest) in points {
        let calls = rest.len();

        let (w, task) = killed_at(point, rest).await;

        assert_eq!(
            task.terminal_reason,
            Some(TerminalReason::CompletedVerified),
            "{point}: {:?}",
            task.summary
        );
        assert_eq!(read(&task, "new.txt"), "hello\n", "{point}");
        assert_eq!(read(&task, "log.txt").lines().count(), 1, "{point}");
        assert_eq!(w.fake.requests().len(), calls, "{point}");
        let change = w.store.change_set(&task.id).await.unwrap();
        assert_eq!(change.files_changed, 2, "{point}");
    }
}

#[tokio::test]
async fn an_interrupted_command_is_not_repeated() {
    let (w, task) = killed_at("command_done", vec![finish("done")]).await;

    assert_eq!(read(&task, "log.txt").lines().count(), 1);
    let (output, is_error) = w.results(0).remove(1);
    assert!(is_error && output.contains("unknown"), "{output}");
}

#[tokio::test]
async fn a_deleted_worktree_blocks_with_workspace_missing() {
    let w = world(&[("a.txt", "one\n")], vec![work()], None).await;
    let new = NewTask {
        project_id: w.project.id.clone(),
        parent_id: None,
        prompt: "Do the thing".into(),
        provider_id: w.provider.clone(),
        model: "m".into(),
        token_limit: 1,
        cost_limit_microusd: None,
    };
    let id = w.store.create_task(new).await.unwrap().id;
    w.store.add_rule(&w.project.id, ADD_LINE).await.unwrap();
    w.engine.start(Scope::All);
    let task = w.ended(&id).await;
    std::fs::remove_dir_all(task.worktree_path.unwrap()).unwrap();

    let more = Continue {
        token_limit: Some(1000),
        ..Continue::default()
    };
    w.engine.continue_task(&id, more).await.unwrap();

    let task = w.ended(&id).await;
    assert_eq!(task.block_reason, Some(BlockReason::WorkspaceMissing));
}

#[tokio::test]
async fn a_cut_reply_is_still_cut_after_a_stop() {
    let (w, task) = killed_with("text", "reply_saved", vec![finish("done")]).await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    let last = w.fake.requests()[0].messages.last().unwrap().clone();
    let told = format!("{:?}", last.content);
    assert!(told.contains("Continue from where"), "{told}");

    let (w, task) = killed_with("call", "reply_saved", vec![finish("done")]).await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    assert_eq!(read(&task, "new.txt"), "");
    let (output, is_error) = w.results(0).remove(0);
    assert!(is_error && output.contains("smaller"), "{output}");
}
