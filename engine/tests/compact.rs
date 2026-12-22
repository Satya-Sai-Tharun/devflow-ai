//! A conversation that grows past what the model can read is made smaller, and
//! the user still has all of it (docs/AGENT_RUNTIME.md, "Conversation size").

mod common;

use common::world::*;
use devflow_engine::provider::fake::Step;
use devflow_engine::provider::{Block, ProviderError, Reply, Role, Stop, Usage};
use devflow_engine::store::{EventKind, Task};
use devflow_engine::task::{State, TerminalReason};
use serde_json::{Value, json};
use sqlx::Connection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};

const REMOVED: &str = "[output removed; run the tool again if needed]";

/// A reply for which the provider reports `input` tokens read.
fn sized(input: u64, content: Vec<Block>) -> Step {
    Step::Reply(Reply {
        content,
        stop: Stop::ToolUse,
        usage: Usage {
            input,
            output: 5,
            ..Usage::default()
        },
    })
}

fn plan(n: usize) -> Block {
    call(&format!("p{n}"), "update_plan", json!({ "steps": [] }))
}

/// `first`, then enough small turns that it is old, the last of which says the
/// conversation is large.
fn long(first: Vec<Block>, rest: Vec<Step>) -> Vec<Step> {
    let mut script = vec![sized(10, first)];
    script.extend((0..6).map(|n| sized(10, vec![plan(n)])));
    script.push(sized(30_000, vec![plan(6)]));
    script.extend(rest);
    script
}

fn read(id: &str, path: &str) -> Block {
    call(id, "read_file", json!({ "path": path }))
}

/// A local server, whose window is taken to be 32,000 tokens.
async fn small(script: Vec<Step>) -> (World, Task) {
    let big = "line of text\n".repeat(1500);
    let w = world(&[("a.txt", "one\n"), ("big.txt", &big)], script, None).await;
    w.sql("UPDATE providers SET base_url = 'http://127.0.0.1:11434'")
        .await;
    let task = w.run().await;
    (w, task)
}

async fn number(w: &World, sql: &str) -> i64 {
    let options = SqliteConnectOptions::new().filename(w.tmp.path().join("data/devflow.db"));
    let mut db = SqliteConnection::connect_with(&options).await.unwrap();
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(&mut db)
        .await
        .unwrap()
}

fn all(blocks: &[Block]) -> String {
    format!("{blocks:?}")
}

fn outputs(blocks: &[Block]) -> Vec<&str> {
    blocks
        .iter()
        .filter_map(|block| match block {
            Block::ToolResult { output, .. } => Some(output.as_str()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn old_tool_output_goes_first() {
    let opaque = Block::Opaque {
        provider: "anthropic".into(),
        value: Value::String("thought".into()),
    };
    let script = long(vec![opaque, read("r", "big.txt")], vec![finish("done")]);

    let (w, task) = small(script).await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    // No call for a summary: removing the output was enough.
    let requests = w.fake.requests();
    assert_eq!(requests.len(), 9);
    let sent = &requests[8].messages;
    assert_eq!(sent.len(), 17);
    assert_eq!(outputs(&sent[2].content), [REMOVED]);
    // What a model thought does not go back with a history that was edited.
    assert!(!sent.iter().any(|m| all(&m.content).contains("Opaque")));
}

#[tokio::test]
async fn a_summary_replaces_the_middle_and_calls_and_results_stay_together() {
    let script = long(
        vec![text(&"long thought ".repeat(9000)), plan(99)],
        vec![
            reply(Stop::EndTurn, vec![text("THE SUMMARY")]),
            finish("done"),
        ],
    );

    let (w, task) = small(script).await;

    assert_eq!(task.state, State::Completed, "{:?}", task.summary);
    let requests = w.fake.requests();
    assert_eq!(requests.len(), 10);
    assert!(requests[8].tools.is_empty());
    let sent = &requests[9].messages;
    assert!(sent.len() <= 12, "{}", sent.len());
    let first = all(&sent[0].content);
    assert!(
        first.contains("Do the thing") && first.contains("THE SUMMARY"),
        "{first}"
    );
    assert_eq!(sent[1].role, Role::Assistant);
    for pair in sent[1..].chunks(2) {
        let asked = pair[0].content.iter().filter_map(|b| match b {
            Block::ToolUse { id, .. } => Some(id),
            _ => None,
        });
        let answered = pair[1].content.iter().filter_map(|b| match b {
            Block::ToolResult { id, .. } => Some(id),
            _ => None,
        });
        assert!(asked.eq(answered), "{pair:?}");
    }

    // Everything is still there, marked.
    let rows = number(&w, "SELECT count(*) FROM messages").await;
    let marked = number(&w, "SELECT count(*) FROM messages WHERE compacted = 1").await;
    assert_eq!(rows, 19);
    assert!(marked > 0);
    let long = "SELECT count(*) FROM messages WHERE content LIKE '%long thought%'";
    assert_eq!(number(&w, long).await, 1);
    let events = w.store.events_after(&task.id, 0).await.unwrap();
    assert!(events.iter().any(|e| matches!(
        e.kind,
        EventKind::ConversationCompacted { messages } if messages >= marked
    )));

    // The summary was paid for like any other call.
    let purpose = "SELECT count(*) FROM model_calls WHERE purpose = 'compact'";
    assert_eq!(number(&w, purpose).await, 1);
    let used = w.store.used(&task.id).await.unwrap();
    assert_eq!(used.tokens, 7 * 15 + 30_005 + 15 + 15);
}

#[tokio::test]
async fn files_must_be_read_again_after_compacting() {
    let edit = call(
        "e",
        "edit_file",
        json!({ "path": "a.txt", "old_text": "one", "new_text": "two" }),
    );
    let script = long(
        vec![read("r", "a.txt"), read("b", "big.txt")],
        vec![sized(10, vec![edit]), finish("done")],
    );

    let (w, _) = small(script).await;

    let (output, is_error) = w.results(9).remove(0);
    assert!(is_error && output.contains("Read"), "{output}");
}

#[tokio::test]
async fn too_large_after_compacting_fails_with_a_clear_message_and_does_not_loop() {
    let mut script = long(vec![read("r", "big.txt")], Vec::new());
    script.pop();
    script.push(Step::Error(ProviderError::TooLarge));
    script.push(Step::Error(ProviderError::TooLarge));
    script.push(finish("never"));

    let (w, task) = small(script).await;

    assert_eq!(task.terminal_reason, Some(TerminalReason::InternalError));
    let summary = task.summary.unwrap();
    assert!(summary.contains("too long"), "{summary}");
    assert_eq!(w.fake.requests().len(), 9);
}
