//! A whole task whose commands run in a container (ADR 0024). Needs Docker or
//! Podman: `cargo test -p devflow-engine --test agent_container -- --ignored`.

mod common;

use std::path::Path;
use std::process::Command;

use common::world::*;
use devflow_engine::store::Task;
use devflow_engine::store::projects::Check;
use devflow_engine::task::{State, TerminalReason};
use serde_json::json;

fn runtime(args: &[&str]) -> bool {
    Command::new("docker")
        .args(args)
        .output()
        .expect("Docker answers")
        .status
        .success()
}

fn image_of(task: &Task) -> String {
    format!("devflow-task:{}", task.id)
}

fn log(task: &Task) -> Vec<String> {
    let folder = task.worktree_path.as_ref().unwrap();
    let text = std::fs::read_to_string(Path::new(folder).join("setup.log")).unwrap();
    text.lines().map(str::to_owned).collect()
}

async fn contained(
    script: Vec<devflow_engine::provider::fake::Step>,
    setup: &str,
    check: Option<&str>,
) -> World {
    let w = world(&[("a.txt", "one\n")], script, Some(setup)).await;
    let mut project = w.project.clone();
    project.container_image = Some("busybox".into());
    project.checks = check
        .map(|command| Check {
            name: "c".into(),
            command: command.into(),
            timeout_s: 120,
        })
        .into_iter()
        .collect();
    w.store.save_project(project).await.unwrap();
    w
}

/// Writes how many network cards there are.
const SETUP: &str = "ls /sys/class/net | grep -c eth >> setup.log; echo tool > /tmp/tool";

#[tokio::test]
#[ignore = "needs Docker"]
async fn setup_has_network_and_later_commands_do_not() {
    let look = "ls /sys/class/net | grep -c eth; true";
    let script = vec![
        tools(vec![call("1", "run_command", json!({ "command": look }))]),
        finish("ok"),
    ];
    let w = contained(script, SETUP, None).await;
    w.store.add_rule(&w.project.id, look).await.unwrap();

    let task = w.run().await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    assert_eq!(log(&task), ["1"]);
    let (output, failed) = w.results(1).remove(0);
    assert!(!failed && output.ends_with("\n0\n"), "{output:?}");
    assert!(runtime(&["rmi", &image_of(&task)]));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn what_setup_installed_is_there_for_a_check() {
    let w = contained(
        vec![tools(vec![write_call("w", "new.txt", "x\n")]), finish("ok")],
        SETUP,
        Some("cat /tmp/tool"),
    )
    .await;

    let task = w.run().await;

    assert_eq!(
        task.terminal_reason,
        Some(TerminalReason::CompletedVerified),
        "{:?}",
        task.summary
    );
    assert!(runtime(&["rmi", &image_of(&task)]));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_task_image_is_removed_with_the_task() {
    let w = contained(vec![finish("ok")], SETUP, None).await;
    let task = w.run().await;
    let image = image_of(&task);
    assert!(runtime(&["image", "inspect", &image]));

    w.engine.delete_task(&task.id).await.unwrap();

    assert!(!runtime(&["image", "inspect", &image]));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_resumed_task_finds_its_image_or_runs_setup_again() {
    let script = vec![finish("one"), finish("two"), finish("three")];
    let w = contained(script, SETUP, None).await;
    let first = w.run().await;

    let second = w.engine.follow_up(&first.id, "more").await.unwrap();
    let second = w.ended(&second.id).await;
    assert_eq!(second.state, State::Completed, "{:?}", second.summary);
    assert_eq!(log(&second), ["1"]);

    assert!(runtime(&["rmi", &image_of(&first)]));
    let third = w.engine.follow_up(&second.id, "again").await.unwrap();
    let third = w.ended(&third.id).await;

    assert_eq!(third.state, State::Completed, "{:?}", third.summary);
    // Again, and without network: the agent has worked on these files.
    assert_eq!(log(&third), ["1", "0"]);
    assert!(runtime(&["rmi", &image_of(&first)]));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_project_can_allow_the_network() {
    let look = "ls /sys/class/net | grep -c eth; true";
    let script = vec![
        tools(vec![call("1", "run_command", json!({ "command": look }))]),
        finish("ok"),
    ];
    let w = contained(script, SETUP, None).await;
    let mut project = w.store.projects().await.unwrap().remove(0);
    project.container_network = true;
    w.store.save_project(project).await.unwrap();
    w.store.add_rule(&w.project.id, look).await.unwrap();

    let task = w.run().await;

    let (output, _) = w.results(1).remove(0);
    assert!(output.ends_with("\n1\n"), "{output:?}");
    assert!(runtime(&["rmi", &image_of(&task)]));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_shell_script_runs_when_git_checks_out_with_crlf() {
    let w = contained(
        vec![tools(vec![write_call("w", "new.txt", "x\n")]), finish("ok")],
        "true",
        Some("sh test.sh"),
    )
    .await;
    std::fs::write(w.user.path().join("test.sh"), "set -e\ntrue\n").unwrap();
    // As Git for Windows is set up.
    git_output(w.user.path(), &["config", "core.autocrlf", "true"]);
    git_output(w.user.path(), &["add", "test.sh"]);
    let who = ["-c", "user.name=t", "-c", "user.email=t@t"];
    git_output(
        w.user.path(),
        &[&who[..], &["commit", "-qm", "script"]].concat(),
    );

    let task = w.run().await;

    assert_eq!(
        task.terminal_reason,
        Some(TerminalReason::CompletedVerified),
        "{:?}",
        task.summary
    );
    assert!(runtime(&["rmi", &image_of(&task)]));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_task_image_is_removed_also_after_the_setting_was_cleared() {
    let w = contained(vec![finish("ok")], SETUP, None).await;
    let task = w.run().await;
    let mut project = w.store.projects().await.unwrap().remove(0);
    project.container_image = None;
    w.store.save_project(project).await.unwrap();

    w.engine.delete_task(&task.id).await.unwrap();

    assert!(!runtime(&["image", "inspect", &image_of(&task)]));
}
