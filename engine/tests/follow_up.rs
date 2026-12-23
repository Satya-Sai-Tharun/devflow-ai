//! A second request on top of a task's work (SPEC.md, "Changes").

mod common;

use std::path::PathBuf;

use common::world::*;
use devflow_engine::error::ErrorCode;
use devflow_engine::provider::fake::Step;
use devflow_engine::provider::{Block, Role};
use devflow_engine::store::{ChangeStatus, Task};
use devflow_engine::task::State;

fn adds(name: &str) -> [Step; 2] {
    [tools(vec![write_call(name, name, "x\n")]), finish(name)]
}

/// A finished task that added `one.txt`, and a model ready to add `two.txt`.
async fn done() -> (World, Task) {
    let script = adds("one.txt").into_iter().chain(adds("two.txt")).collect();
    let w = world(&[("a.txt", "one\n")], script, None).await;
    let task = w.run().await;
    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    (w, task)
}

async fn follow(w: &World, parent: &Task, prompt: &str) -> Task {
    let task = w.engine.follow_up(&parent.id, prompt).await.unwrap();
    w.ended(&task.id).await
}

fn folder(task: &Task) -> PathBuf {
    PathBuf::from(task.worktree_path.as_ref().unwrap())
}

fn texts(blocks: &[Block]) -> String {
    blocks
        .iter()
        .filter_map(|block| match block {
            Block::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_follow_up_has_the_worktree_and_the_conversation() {
    let (w, parent) = done().await;

    let task = follow(&w, &parent, "Now add the second").await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    assert_eq!(task.parent_id.as_deref(), Some(parent.id.as_str()));
    assert_eq!(task.worktree_path, parent.worktree_path);
    assert_eq!(task.base_commit, parent.base_commit);
    assert!(folder(&task).join("one.txt").exists());
    let request = &w.fake.requests()[2];
    assert_eq!(texts(&request.messages[0].content), "Do the thing");
    let last = request.messages.last().unwrap();
    assert_eq!(last.role, Role::User);
    assert_eq!(texts(&last.content), "Now add the second");
    let used = w.store.used(&task.id).await.unwrap();
    assert_eq!((used.turns, used.tokens), (2, 30));
}

#[tokio::test]
async fn only_the_newest_task_can_be_applied() {
    let (w, parent) = done().await;
    let task = follow(&w, &parent, "Now add the second").await;

    let error = w
        .store
        .decide_change_set(&parent.id, ChangeStatus::Applied)
        .await
        .unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
    // Its change begins where the first task began.
    let change = w.store.change_set(&task.id).await.unwrap();
    assert_eq!(change.files_changed, 2);
    w.store
        .decide_change_set(&task.id, ChangeStatus::Applied)
        .await
        .unwrap();
    let error = w.engine.follow_up(&task.id, "More").await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
}

#[tokio::test]
async fn following_up_an_applied_or_running_task_is_refused() {
    let w = world(&[("a.txt", "one\n")], vec![Step::Hang], None).await;
    let id = w.start().await;
    while w.fake.requests().is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let error = w.engine.follow_up(&id, "More").await.unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
    w.engine.cancel_task(&id).await.unwrap();
    w.ended(&id).await;

    let (w, parent) = done().await;
    w.store
        .decide_change_set(&parent.id, ChangeStatus::Applied)
        .await
        .unwrap();
    let error = w.engine.follow_up(&parent.id, "More").await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
}

#[tokio::test]
async fn a_task_is_followed_up_only_once() {
    let (w, parent) = done().await;
    follow(&w, &parent, "Now add the second").await;

    let error = w.engine.follow_up(&parent.id, "Another").await.unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
}

#[tokio::test]
async fn a_task_that_stopped_in_the_middle_of_a_call_can_be_followed_up() {
    let mut script = vec![tools(vec![call(
        "c",
        "run_command",
        serde_json::json!({ "command": "echo x" }),
    )])];
    script.push(finish("ok"));
    let w = world(&[("a.txt", "one\n")], script, None).await;
    let parent = w.run().await;
    assert_eq!(parent.state, State::NeedsApproval);
    let parent = w.engine.cancel_task(&parent.id).await.unwrap();

    let task = follow(&w, &parent, "Never mind that").await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    let (output, is_error) = w.results(1).remove(0);
    assert!(is_error && output.contains("Not run"), "{output}");
}

#[tokio::test]
async fn deleting_a_parent_keeps_the_shared_worktree() {
    let (w, parent) = done().await;
    let task = follow(&w, &parent, "Now add the second").await;

    w.engine.delete_task(&parent.id).await.unwrap();

    assert!(folder(&task).join("one.txt").exists());
    assert!(w.store.task(&parent.id).await.is_err());
    assert_eq!(w.store.task(&task.id).await.unwrap().parent_id, None);
}

#[tokio::test]
async fn deleting_the_last_task_removes_it() {
    let (w, parent) = done().await;
    let branch = parent.branch.clone().unwrap();

    w.engine.delete_task(&parent.id).await.unwrap();

    assert!(!folder(&parent).exists());
    let branches = git_output(w.user.path(), &["branch", "--list", &branch]);
    assert_eq!(branches, "");
}

#[tokio::test]
async fn deleting_a_task_keeps_a_branch_the_user_kept() {
    let (w, parent) = done().await;
    w.store
        .decide_change_set(&parent.id, ChangeStatus::BranchKept)
        .await
        .unwrap();

    w.engine.delete_task(&parent.id).await.unwrap();

    let branch = parent.branch.clone().unwrap();
    let branches = git_output(w.user.path(), &["branch", "--list", &branch]);
    assert!(branches.contains(&branch), "{branches}");
}

#[tokio::test]
async fn deleting_a_running_task_is_refused() {
    let w = world(&[("a.txt", "one\n")], vec![Step::Hang], None).await;
    let id = w.start().await;
    while w.fake.requests().is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let error = w.engine.delete_task(&id).await.unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(w.store.task(&id).await.is_ok());
    w.engine.shutdown().await;
}

#[tokio::test]
async fn the_newest_task_of_shared_work_cannot_be_deleted_first() {
    let (w, parent) = done().await;
    let task = follow(&w, &parent, "Now add the second").await;
    w.store
        .decide_change_set(&task.id, ChangeStatus::BranchKept)
        .await
        .unwrap();

    // It holds the decision, and its edits are in the copy.
    let error = w.engine.delete_task(&task.id).await.unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
    w.engine.delete_task(&parent.id).await.unwrap();
    w.engine.delete_task(&task.id).await.unwrap();
    let branch = task.branch.clone().unwrap();
    let branches = git_output(w.user.path(), &["branch", "--list", &branch]);
    assert!(branches.contains(&branch), "{branches}");
}

#[tokio::test]
async fn a_folder_outside_the_data_folder_is_never_removed() {
    let (w, parent) = done().await;
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("precious.txt"), "x").unwrap();
    let path = outside.path().to_str().unwrap().replace('\'', "''");
    w.sql(&format!("UPDATE tasks SET worktree_path = '{path}'"))
        .await;

    w.engine.delete_task(&parent.id).await.unwrap();

    assert!(outside.path().join("precious.txt").exists());
}

#[tokio::test]
async fn a_follow_up_does_not_claim_that_a_cut_off_command_did_not_run() {
    let script = vec![
        tools(vec![call(
            "c",
            "run_command",
            serde_json::json!({ "command": "echo x" }),
        )]),
        finish("ok"),
    ];
    let w = world(&[("a.txt", "one\n")], script, None).await;
    let parent = w.run().await;
    let parent = w.engine.cancel_task(&parent.id).await.unwrap();
    w.sql("UPDATE tool_calls SET status = 'running'").await;

    let task = follow(&w, &parent, "Go on").await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    let (output, _) = w.results(1).remove(0);
    assert!(output.contains("unknown"), "{output}");
}

#[tokio::test]
async fn removing_a_project_removes_its_copies_and_branches() {
    let (w, parent) = done().await;
    let branch = parent.branch.clone().unwrap();

    w.engine.remove_project(&w.project.id).await.unwrap();

    assert!(w.store.projects().await.unwrap().is_empty());
    assert!(!folder(&parent).exists());
    assert_eq!(
        git_output(w.user.path(), &["branch", "--list", &branch]),
        ""
    );
    assert!(w.user.path().join("a.txt").exists());
}

#[tokio::test]
async fn a_project_with_a_running_task_is_not_removed() {
    let w = world(&[("a.txt", "one\n")], vec![Step::Hang], None).await;
    let id = w.start().await;
    while w.fake.requests().is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let error = w.engine.remove_project(&w.project.id).await.unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(w.store.task(&id).await.is_ok());
    w.engine.shutdown().await;
}

/// What the parent changed is not the follow-up's, and nor is what setup writes.
#[tokio::test]
async fn a_follow_up_or_setup_alone_is_not_a_change() {
    use devflow_engine::task::TerminalReason::{CompletedPartial, CompletedVerified};
    let script = vec![
        tools(vec![write_call("w", "one.txt", "x\n")]),
        finish("one"),
        finish("nothing more"),
        finish("nothing at all"),
    ];
    let w = world(
        &[("a.txt", "one\n")],
        script,
        Some("echo x > made-by-setup.txt"),
    )
    .await;
    let mut project = w.project.clone();
    project.checks = vec![devflow_engine::store::projects::Check {
        name: "t".into(),
        command: "exit 0".into(),
        timeout_s: 60,
    }];
    w.store.save_project(project).await.unwrap();
    let parent = w.run().await;
    assert_eq!(
        parent.terminal_reason,
        Some(CompletedVerified),
        "{:?}",
        parent.summary
    );

    let again = follow(&w, &parent, "And more").await;
    assert_eq!(
        again.terminal_reason,
        Some(CompletedPartial),
        "{:?}",
        again.summary
    );

    let fresh = w.run().await;
    assert_eq!(
        fresh.terminal_reason,
        Some(CompletedPartial),
        "{:?}",
        fresh.summary
    );
}
