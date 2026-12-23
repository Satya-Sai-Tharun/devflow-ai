//! What "it works" means: the project's checks, run by the engine on the final
//! content (docs/AGENT_RUNTIME.md, "Checks").

mod common;

use std::time::Duration;

use common::world::*;
use devflow_engine::provider::Block;
use devflow_engine::provider::fake::Step;
use devflow_engine::store::projects::Check;
use devflow_engine::store::{CheckRun, Task};
use devflow_engine::task::{State, TerminalReason};
use serde_json::json;

/// Prints, then passes only when the file `fixed` is there.
const NEEDS_FIX: &str = if cfg!(windows) {
    "echo still broken& if not exist fixed exit 1"
} else {
    "echo still broken; test -f fixed"
};
const SLOW: &str = if cfg!(windows) {
    "ping -n 3 127.0.0.1 >NUL"
} else {
    "sleep 2"
};
const CHANGES: &str = "echo x>> generated.txt";

fn check(name: &str, command: &str, timeout_s: u32) -> Check {
    Check {
        name: name.into(),
        command: command.into(),
        timeout_s,
    }
}

async fn checked(checks: Vec<Check>, script: Vec<Step>) -> World {
    let mut w = world(&[("a.txt", "one\n")], script, None).await;
    w.project.checks = checks;
    w.project = w.store.save_project(w.project.clone()).await.unwrap();
    w
}

fn edit() -> Step {
    tools(vec![write_call("w", "b.txt", "two\n")])
}

async fn runs(w: &World, task: &Task) -> Vec<CheckRun> {
    w.store.check_runs(&task.id).await.unwrap()
}

fn statuses(runs: &[CheckRun]) -> Vec<(u32, &str, &str)> {
    runs.iter()
        .map(|r| (r.round, r.name.as_str(), r.status.as_str()))
        .collect()
}

fn ended(task: &Task, state: State, reason: TerminalReason) {
    assert_eq!(
        (task.state, task.terminal_reason),
        (state, Some(reason)),
        "{:?}",
        task.summary
    );
}

#[tokio::test]
async fn all_passed_is_verified() {
    let checks = vec![check("one", "exit 0", 60), check("two", "exit 0", 60)];
    let w = checked(checks, vec![edit(), finish("done")]).await;

    let task = w.run().await;

    ended(&task, State::Completed, TerminalReason::CompletedVerified);
    let runs = runs(&w, &task).await;
    assert_eq!(
        statuses(&runs),
        [(1, "one", "passed"), (1, "two", "passed")]
    );
    assert!(w.kinds(&task.id).await.contains(&"check"));
}

#[tokio::test]
async fn no_checks_is_partial() {
    let w = checked(Vec::new(), vec![edit(), finish("done")]).await;

    let task = w.run().await;

    ended(&task, State::Completed, TerminalReason::CompletedPartial);
    assert!(runs(&w, &task).await.is_empty());
}

#[tokio::test]
async fn a_failure_is_repaired() {
    let script = vec![
        finish("first try"),
        tools(vec![write_call("w", "fixed", "yes\n")]),
        finish("second try"),
    ];
    let w = checked(vec![check("t", NEEDS_FIX, 60)], script).await;

    let task = w.run().await;

    ended(&task, State::Completed, TerminalReason::CompletedVerified);
    assert_eq!(task.summary.as_deref(), Some("second try"));
    let (output, is_error) = w.results(1).remove(0);
    assert!(is_error && output.contains("still broken"), "{output}");
    let runs = runs(&w, &task).await;
    assert_eq!(statuses(&runs), [(1, "t", "failed"), (2, "t", "passed")]);
}

#[tokio::test]
async fn a_reply_without_a_tool_call_is_checked_too() {
    let script = vec![
        reply(
            devflow_engine::provider::Stop::EndTurn,
            vec![text("I am done")],
        ),
        tools(vec![write_call("w", "fixed", "yes\n")]),
        finish("done"),
    ];
    let w = checked(vec![check("t", NEEDS_FIX, 60)], script).await;

    let task = w.run().await;

    ended(&task, State::Completed, TerminalReason::CompletedVerified);
    let request = &w.fake.requests()[1];
    let told = &request.messages.last().unwrap().content;
    assert!(matches!(&told[0], Block::Text { text } if text.contains("still broken")));
}

#[tokio::test]
async fn the_third_failure_ends_the_task_and_keeps_the_change() {
    let script = vec![edit(), finish("1"), finish("2"), finish("3")];
    let w = checked(vec![check("t", "exit 1", 60)], script).await;

    let task = w.run().await;

    ended(&task, State::Failed, TerminalReason::VerificationFailed);
    assert_eq!(w.fake.requests().len(), 4);
    assert_eq!(runs(&w, &task).await.len(), 3);
    assert_eq!(w.store.change_set(&task.id).await.unwrap().files_changed, 1);
}

#[tokio::test]
async fn every_check_runs_even_after_a_failure() {
    let checks = vec![check("bad", "exit 1", 60), check("good", "exit 0", 60)];
    let w = checked(checks, vec![finish("1"), finish("2"), finish("3")]).await;

    let task = w.run().await;

    let runs = runs(&w, &task).await;
    assert_eq!(
        statuses(&runs)[..2],
        [(1, "bad", "failed"), (1, "good", "passed")]
    );
    assert_eq!(runs.len(), 6);
}

#[tokio::test]
async fn a_check_that_changes_files_is_run_again() {
    let script = vec![finish("1"), finish("2")];
    let w = checked(vec![check("gen", CHANGES, 60)], script).await;

    let task = w.run().await;

    ended(&task, State::Failed, TerminalReason::VerificationFailed);
    let summary = task.summary.clone().unwrap();
    assert!(summary.contains("\"gen\" changed files"), "{summary}");
    assert_eq!(runs(&w, &task).await.len(), 2);
    let (output, is_error) = w.results(1).remove(0);
    assert!(is_error && output.contains("changed files"), "{output}");
}

#[tokio::test]
async fn a_check_that_does_not_exist_or_times_out_is_not_a_pass() {
    let checks = vec![
        check("missing", "devflow-no-such-command", 60),
        check("slow", SLOW, 1),
    ];
    let w = checked(checks, vec![finish("1"), finish("2"), finish("3")]).await;

    let task = w.run().await;

    ended(&task, State::Failed, TerminalReason::VerificationFailed);
    let runs = runs(&w, &task).await;
    assert_eq!(
        statuses(&runs)[..2],
        [(1, "missing", "failed"), (1, "slow", "timed_out")]
    );
}

#[tokio::test]
async fn the_checks_are_the_projects_at_the_start_of_the_round() {
    let failing = format!("{SLOW}&& exit 1");
    let checks = vec![check("first", &failing, 60), check("second", "exit 0", 60)];
    let w = checked(checks, vec![edit(), finish("1"), finish("2")]).await;
    let id = w.start().await;
    while w.store.check_runs(&id).await.unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let mut project = w.project.clone();
    project.checks = vec![check("new", "exit 0", 60)];
    w.store.save_project(project).await.unwrap();
    let task = w.ended(&id).await;

    ended(&task, State::Completed, TerminalReason::CompletedVerified);
    let runs = runs(&w, &task).await;
    assert_eq!(
        statuses(&runs),
        [
            (1, "first", "failed"),
            (1, "second", "passed"),
            (2, "new", "passed")
        ]
    );
}

#[tokio::test]
async fn a_task_without_changes_is_not_verified() {
    let w = checked(
        vec![check("t", "exit 0", 60)],
        vec![finish("nothing to do")],
    )
    .await;

    let task = w.run().await;

    ended(&task, State::Completed, TerminalReason::CompletedPartial);
    let summary = task.summary.as_deref().unwrap_or_default();
    assert!(summary.contains("Nothing was changed"), "{summary}");
    assert!(w.store.change_set(&task.id).await.is_err());
    assert_eq!(runs(&w, &task).await.len(), 1);
}

#[tokio::test]
async fn cancel_stops_a_check() {
    let slow = if cfg!(windows) {
        "ping -n 60 127.0.0.1 >NUL"
    } else {
        "sleep 60"
    };
    let script = vec![tools(vec![call("f", "finish", json!({ "summary": "x" }))])];
    let w = checked(vec![check("t", slow, 120)], script).await;
    let id = w.start().await;
    while w.store.check_runs(&id).await.unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    w.engine.cancel_task(&id).await.unwrap();

    let task = w.ended(&id).await;
    ended(&task, State::Cancelled, TerminalReason::CancelledByRequest);
    assert_eq!(runs(&w, &task).await[0].status, "not_run");
}
