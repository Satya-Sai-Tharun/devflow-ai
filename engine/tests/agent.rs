//! The loop: the model asks, the tools answer, and everything is saved.

mod common;

use std::path::Path;
use std::time::Duration;

use common::world::*;
use devflow_engine::Continue;
use devflow_engine::provider::fake::Step;
use devflow_engine::provider::{Block, ProviderError, Stop};
use devflow_engine::task::{BlockReason, State, TerminalReason};
use serde_json::json;
use sqlx::Connection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};

#[tokio::test]
async fn a_scripted_task_edits_a_file_and_completes() {
    let script = vec![
        tools(vec![
            text("Looking."),
            call("1", "read_file", json!({ "path": "a.txt" })),
        ]),
        tools(vec![call(
            "2",
            "edit_file",
            json!({ "path": "a.txt", "old_text": "one", "new_text": "two" }),
        )]),
        finish("Changed a.txt."),
    ];
    let w = world(&[("a.txt", "one\n")], script, None).await;
    let before = git_output(w.user.path(), &["rev-parse", "HEAD"]);

    let task = w.run().await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    assert_eq!(task.terminal_reason, Some(TerminalReason::CompletedPartial));
    assert_eq!(task.summary.as_deref(), Some("Changed a.txt."));
    assert_eq!(
        std::fs::read_to_string(w.user.path().join("a.txt")).unwrap(),
        "one\n"
    );
    assert_eq!(git_output(w.user.path(), &["rev-parse", "HEAD"]), before);
    assert_eq!(git_output(w.user.path(), &["status", "--porcelain"]), "");
    let branch = task.branch.unwrap();
    let base = task.base_commit.unwrap();
    let commits = git_output(
        w.user.path(),
        &["log", "--format=%an", &format!("{base}..{branch}")],
    );
    assert_eq!(commits.trim(), "DevFlow");
    assert_eq!(
        w.kinds(&task.id).await,
        [
            "status", "status", "stage", "stage", "text", "started", "finished", "started",
            "finished", "started", "finished", "changes", "status"
        ]
    );
    let set = w.store.change_set(&task.id).await.unwrap();
    assert_eq!(
        (set.files_changed, set.insertions, set.deletions),
        (1, 1, 1)
    );
}

#[tokio::test]
async fn setup_runs_once_and_its_failure_blocks() {
    let script = vec![
        tools(vec![text("Ran."), write_call("1", "b.txt", "b\n")]),
        finish("ok"),
    ];
    let w = world(&[("a.txt", "one\n")], script, Some("exit 3")).await;

    let blocked = w.run().await;

    assert_eq!(blocked.state, State::Blocked);
    assert_eq!(blocked.block_reason, Some(BlockReason::SetupFailed));
    assert!(w.fake.requests().is_empty());

    let mut project = w.project.clone();
    project.setup_command = Some("echo ready>> setup.log".into());
    w.store.save_project(project).await.unwrap();
    w.engine
        .continue_task(&blocked.id, Continue::default())
        .await
        .unwrap();
    let done = w.ended(&blocked.id).await;

    assert_eq!(done.state, State::Completed, "{:?}", done.summary);
    let log = std::fs::read_to_string(Path::new(&done.worktree_path.unwrap()).join("setup.log"));
    assert_eq!(log.unwrap().lines().count(), 1);
}

#[tokio::test]
async fn everything_is_saved_before_a_tool_runs() {
    let wait = if cfg!(windows) {
        "echo x> marker & ping -n 4 127.0.0.1 >nul"
    } else {
        "echo x > marker; sleep 3"
    };
    let script = vec![
        tools(vec![call("1", "run_command", json!({ "command": wait }))]),
        finish("ok"),
    ];
    let w = world(&[("a.txt", "one\n")], script, None).await;
    w.store.add_rule(&w.project.id, wait).await.unwrap();

    let id = w.start().await;
    let marker = w.tmp.path().join("data/worktrees").join(&id).join("marker");
    for _ in 0..500 {
        if marker.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let options = SqliteConnectOptions::new()
        .filename(w.tmp.path().join("data/devflow.db"))
        .busy_timeout(Duration::from_secs(5));
    let mut db = SqliteConnection::connect_with(&options).await.unwrap();
    let messages: Vec<String> = sqlx::query_scalar("SELECT role FROM messages ORDER BY seq")
        .fetch_all(&mut db)
        .await
        .unwrap();
    let status: String = sqlx::query_scalar("SELECT status FROM tool_calls")
        .fetch_one(&mut db)
        .await
        .unwrap();
    let recorded: i64 = sqlx::query_scalar("SELECT count(*) FROM model_calls")
        .fetch_one(&mut db)
        .await
        .unwrap();

    assert!(marker.exists());
    assert_eq!(messages, ["user", "assistant"]);
    assert_eq!((status.as_str(), recorded), ("running", 1));
    assert_eq!(w.ended(&id).await.state, State::Completed);
}

#[tokio::test]
async fn a_reply_without_a_tool_call_is_finish() {
    let w = world(
        &[("a.txt", "one\n")],
        vec![reply(Stop::EndTurn, vec![text("Nothing to do.")])],
        None,
    )
    .await;

    let task = w.run().await;

    assert_eq!(task.state, State::Completed);
    assert_eq!(task.summary.as_deref(), Some("Nothing to do."));
    assert!(w.store.change_set(&task.id).await.is_err());
}

#[tokio::test]
async fn finish_beside_other_calls_runs_them_first() {
    let script = vec![tools(vec![
        call("f", "finish", json!({ "summary": "done" })),
        write_call("1", "b.txt", "b\n"),
    ])];
    let w = world(&[("a.txt", "one\n")], script, None).await;

    let task = w.run().await;

    assert_eq!(task.state, State::Completed);
    assert_eq!(w.store.change_set(&task.id).await.unwrap().files_changed, 1);
}

#[tokio::test]
async fn a_tool_error_goes_back_to_the_model() {
    let script = vec![
        tools(vec![
            call("1", "read_file", json!({ "path": "missing" })),
            call("2", "no_such_tool", json!({})),
        ]),
        finish("ok"),
    ];
    let w = world(&[("a.txt", "one\n")], script, None).await;

    let task = w.run().await;

    assert_eq!(task.state, State::Completed);
    let results = w.results(1);
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|(_, is_error)| *is_error), "{results:?}");
}

#[tokio::test]
async fn a_cut_reply_is_continued() {
    let script = vec![
        reply(Stop::MaxTokens, vec![write_call("1", "b.txt", "half")]),
        reply(Stop::MaxTokens, vec![text("and")]),
        finish("ok"),
    ];
    let w = world(&[("a.txt", "one\n")], script, None).await;

    let task = w.run().await;

    assert_eq!(task.state, State::Completed);
    let (output, is_error) = w.results(1).remove(0);
    assert!(is_error && output.contains("smaller"), "{output}");
    assert!(
        !Path::new(&task.worktree_path.unwrap())
            .join("b.txt")
            .exists()
    );
    let last = w.fake.requests()[2].messages.last().unwrap().clone();
    assert!(matches!(&last.content[0], Block::Text { text } if text.contains("Continue")));
}

#[tokio::test]
async fn a_refusal_ends_the_task_with_its_text() {
    let script = vec![reply(Stop::Refused, vec![text("I will not.")])];
    let w = world(&[("a.txt", "one\n")], script, None).await;

    let task = w.run().await;

    assert_eq!(task.state, State::Completed);
    assert_eq!(task.summary.as_deref(), Some("I will not."));
}

#[tokio::test]
async fn three_bad_replies_in_a_row_end_in_retries_exhausted() {
    let bad = || Step::Error(ProviderError::BadReply);
    let script = vec![bad(), bad(), bad()];
    let w = world(&[("a.txt", "one\n")], script, None).await;

    let task = w.run().await;

    assert_eq!(task.state, State::Failed);
    assert_eq!(task.terminal_reason, Some(TerminalReason::RetriesExhausted));
    assert_eq!(w.fake.requests().len(), 3);
}

#[tokio::test]
async fn the_same_failing_call_three_times_gets_a_hint() {
    let failing = |id: &str| tools(vec![call(id, "read_file", json!({ "path": "missing" }))]);
    let script = vec![failing("1"), failing("2"), failing("3"), finish("ok")];
    let w = world(&[("a.txt", "one\n")], script, None).await;

    w.run().await;

    let hinted: Vec<bool> = (1..4)
        .map(|n| w.results(n)[0].0.contains("another way"))
        .collect();
    assert_eq!(hinted, [false, false, true]);
}

#[tokio::test]
async fn project_instructions_are_marked_as_repository_content() {
    let long = "x".repeat(40_000);
    let instructions = format!("Use tabs.\n{long}\nEND");
    let w = world(&[("AGENTS.md", &instructions)], vec![finish("ok")], None).await;

    w.run().await;

    let system = w.fake.requests()[0].system.clone();
    let at = system.find("Use tabs.").unwrap();
    let mark = system.find("from the repository").unwrap();
    assert!(mark < at, "the mark comes before the content");
    assert!(!system.contains("END"));
    assert!(system.len() < 45_000);
    assert!(system.contains("AGENTS.md"));
}

#[tokio::test]
async fn provider_errors_block_with_their_reason() {
    use ProviderError::{Auth, Credit, Rejected};
    for (error, reason) in [
        (Auth, BlockReason::ProviderAuth),
        (Credit, BlockReason::ProviderCredit),
    ] {
        let w = world(&[("a.txt", "one\n")], vec![Step::Error(error)], None).await;
        let task = w.run().await;
        assert_eq!(task.block_reason, Some(reason));
    }
    let rejected = Rejected {
        message: "bad field".into(),
    };
    let w = world(&[("a.txt", "one\n")], vec![Step::Error(rejected)], None).await;
    let task = w.run().await;
    assert_eq!(task.terminal_reason, Some(TerminalReason::InternalError));
    assert!(task.summary.unwrap().contains("bad field"));
}

#[tokio::test(start_paused = false)]
async fn a_provider_that_stays_away_blocks_the_task() {
    // `retry_after` cannot shorten the waits, so this takes the whole series.
    let away = || Step::Error(ProviderError::Unavailable);
    let script = (0..6).map(|_| away()).collect();
    let w = world(&[("a.txt", "one\n")], script, None).await;

    let task = w.run().await;

    assert_eq!(task.block_reason, Some(BlockReason::ProviderUnavailable));
}

#[tokio::test]
async fn an_image_never_falls_back_to_this_computer() {
    let w = world(
        &[("a.txt", "one\n")],
        vec![finish("ok")],
        Some("echo x>> ran.log"),
    )
    .await;
    let mut project = w.project.clone();
    // Whether or not a runtime is here, there is no such image.
    project.container_image = Some("devflow-no-such-image:none".into());
    w.store.save_project(project).await.unwrap();

    let task = w.run().await;

    assert_eq!(task.state, State::Blocked, "{:?}", task.summary);
    assert!(w.fake.requests().is_empty());
    assert!(
        !Path::new(&task.worktree_path.unwrap())
            .join("ran.log")
            .exists()
    );
}
