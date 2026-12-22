//! What the window asks of the engine (docs/API_CONTRACTS.md).

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::world::*;
use devflow_engine::app::NewRequest;
use devflow_engine::error::ErrorCode;
use devflow_engine::store::EventKind;
use devflow_engine::store::providers::{Provider, ProviderKind};
use devflow_engine::wire::{FollowEvent, Live};

fn request(w: &World) -> NewRequest {
    NewRequest {
        project_id: w.project.id.clone(),
        prompt: "Do the thing".into(),
        provider_id: None,
        model: Some("m".into()),
        token_limit: None,
        cost_limit_microusd: None,
    }
}

/// Follows a task and keeps what arrived. Ends when `keep` is dropped to false.
fn follow(w: &World, task: &str) -> (Arc<Mutex<Vec<FollowEvent>>>, tokio::task::JoinHandle<()>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (engine, task, log) = (w.engine.clone(), task.to_owned(), seen.clone());
    let following = tokio::spawn(async move {
        engine
            .follow(&task, 0, |event| {
                log.lock().unwrap().push(event);
                true
            })
            .await
            .unwrap();
    });
    (seen, following)
}

fn numbers(seen: &[FollowEvent]) -> Vec<i64> {
    seen.iter()
        .filter_map(|event| match event {
            FollowEvent::Stored(event) => Some(event.seq),
            FollowEvent::Live(_) => None,
        })
        .collect()
}

#[tokio::test]
async fn following_replays_then_continues_without_gaps() {
    let script = vec![
        tools(vec![
            text("Looking."),
            call(
                "1",
                "run_command",
                serde_json::json!({ "command": "echo hi" }),
            ),
        ]),
        finish("done"),
    ];
    let w = world(&[("a.txt", "one\n")], script, None).await;
    w.store.add_rule(&w.project.id, "echo hi").await.unwrap();
    let task = w.engine.new_task(request(&w)).await.unwrap();
    // One stored event exists before the follow begins; the rest come while it runs.
    let (seen, following) = follow(&w, &task.id);
    tokio::time::sleep(Duration::from_millis(100)).await;
    w.engine.start(devflow_engine::Scope::All);
    w.ended(&task.id).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    following.abort();

    let seen = seen.lock().unwrap().clone();
    let stored = w.store.events_after(&task.id, 0).await.unwrap();
    assert_eq!(
        numbers(&seen),
        stored.iter().map(|e| e.seq).collect::<Vec<_>>()
    );
    let live: Vec<&Live> = seen
        .iter()
        .filter_map(|event| match event {
            FollowEvent::Live(live) => Some(live),
            FollowEvent::Stored(_) => None,
        })
        .collect();
    assert!(
        live.contains(&&Live::TextDelta {
            text: "Looking.".into()
        }),
        "{live:?}"
    );
    assert!(
        live.iter()
            .any(|l| matches!(l, Live::CommandOutput { text } if text.contains("hi"))),
        "{live:?}"
    );
}

#[tokio::test]
async fn a_closed_window_ends_the_follow() {
    let w = world(&[("a.txt", "one\n")], Vec::new(), None).await;
    let task = w.engine.new_task(request(&w)).await.unwrap();

    let following = w.engine.follow(&task.id, 0, |_| false);

    tokio::time::timeout(Duration::from_secs(5), following)
        .await
        .expect("the follow goes on")
        .unwrap();
}

#[tokio::test]
async fn an_empty_model_list_is_not_connected() {
    // The fake provider has no models, as a server that answers 404 does.
    let w = world(&[("a.txt", "one\n")], Vec::new(), None).await;

    let error = w.engine.test_provider(&w.provider).await.unwrap_err();

    assert_eq!(error.code, ErrorCode::ProviderRejected);
    let saved = w.store.provider(&w.provider).await.unwrap();
    assert!(saved.last_checked_at.is_some() && saved.last_check_error.is_some());
}

#[tokio::test]
async fn a_new_task_takes_the_settings_and_says_what_is_missing() {
    let w = world(&[("a.txt", "one\n")], Vec::new(), None).await;

    let mut asked = request(&w);
    asked.model = None;
    let error = w.engine.new_task(asked).await.unwrap_err();
    assert_eq!(
        (error.code, error.detail.as_deref()),
        (ErrorCode::InvalidInput, Some("model"))
    );

    let task = w.engine.new_task(request(&w)).await.unwrap();
    assert_eq!(task.token_limit, 2_000_000);
    assert_eq!(task.cost_limit_microusd, Some(2_000_000));
    assert_eq!(task.provider_id.as_deref(), Some(w.provider.as_str()));

    w.store
        .save_provider(
            Provider {
                id: String::new(),
                kind: ProviderKind::OpenAiCompatible,
                name: "second".into(),
                base_url: "http://localhost:1".into(),
                needs_key: false,
                default_model: None,
                last_checked_at: None,
                last_check_error: None,
                created_at: 0,
            },
            w.engine.keys(),
        )
        .await
        .unwrap();
    let error = w.engine.new_task(request(&w)).await.unwrap_err();
    assert_eq!(error.detail.as_deref(), Some("provider_id"));
}

#[tokio::test]
async fn a_task_is_seen_with_what_belongs_to_it() {
    let script = vec![tools(vec![write_call("1", "b.txt", "x\n")]), finish("done")];
    let w = world(&[("a.txt", "one\n")], script, None).await;
    let task = w.engine.new_task(request(&w)).await.unwrap();
    w.engine.start(devflow_engine::Scope::All);
    w.ended(&task.id).await;

    let view = w.engine.task_view(&task.id).await.unwrap();

    assert_eq!(view.change.unwrap().files_changed, 1);
    assert!(view.approval.is_none() && view.used.tokens > 0);
    // The list says whether a finished change is applied yet.
    let rows = w.engine.task_rows(None, None, 100).await.unwrap();
    assert_eq!(rows[0].task.id, task.id);
    assert_eq!(rows[0].change.as_ref().unwrap().files_changed, 1);
    let status = w.engine.status("9.9.9").await.unwrap();
    assert!(status.setup_done && status.data_bytes > 0 && status.git_version.is_some());
    // What the window gets for an event: its kind beside its number.
    let first = &w.store.events_after(&task.id, 0).await.unwrap()[0];
    let sent = serde_json::to_value(FollowEvent::Stored(first.clone())).unwrap();
    assert_eq!(
        (&sent["kind"], &sent["seq"]),
        (&"status_changed".into(), &1.into())
    );
    let report = w.engine.preview_diagnostics("9.9.9").await.unwrap();
    assert!(report.contains("9.9.9"), "{report}");
    assert!(!report.contains("Do the thing"), "a prompt is in {report}");
    let stored = w.store.events_after(&task.id, 0).await.unwrap();
    assert!(
        stored
            .iter()
            .any(|e| matches!(e.kind, EventKind::ChangesUpdated { .. }))
    );
}
