//! Creating, reading and paging tasks. What needs `transition` or `append` is tested beside them.

use devflow_engine::error::ErrorCode;
use devflow_engine::paths::DataDir;
use devflow_engine::store::{Actor, EventKind, NewTask, Store};
use devflow_engine::task::State;
use sqlx::Connection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};

/// A store with the project `p` and the provider `v`.
async fn open() -> (tempfile::TempDir, DataDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = DataDir::at(tmp.path().to_owned()).unwrap();
    let store = Store::open(&dir).await.unwrap();
    let mut db = raw(&dir).await;
    sqlx::raw_sql(
        "INSERT INTO providers (id, kind, name, base_url, created_at)
             VALUES ('v', 'anthropic', 'v', 'https://example.com', 0);
         INSERT INTO projects (id, name, path, created_at, last_opened_at)
             VALUES ('p', 'p', '/p', 0, 0), ('other', 'other', '/other', 0, 0);",
    )
    .execute(&mut db)
    .await
    .unwrap();
    db.close().await.unwrap();
    (tmp, dir, store)
}

async fn raw(dir: &DataDir) -> SqliteConnection {
    let options = SqliteConnectOptions::new().filename(dir.database());
    SqliteConnection::connect_with(&options).await.unwrap()
}

fn new_task(prompt: &str) -> NewTask {
    NewTask {
        project_id: "p".into(),
        parent_id: None,
        prompt: prompt.into(),
        provider_id: "v".into(),
        model: "m".into(),
        token_limit: 1000,
        cost_limit_microusd: None,
    }
}

#[tokio::test]
async fn creating_a_task_stores_it_queued_with_event_1() {
    let (_tmp, _dir, store) = open().await;

    let created = store.create_task(new_task("Fix it")).await.unwrap();

    assert_eq!(created.state, State::Queued);
    assert_eq!(store.task(&created.id).await.unwrap(), created);
    let events = store.events_after(&created.id, 0).await.unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].seq, 1);
    assert!(events[0].at >= created.created_at);
    assert_eq!(events[0].actor, Actor::User);
    assert_eq!(
        events[0].kind,
        EventKind::StatusChanged {
            from: None,
            to: State::Queued,
            reason: None
        }
    );
    assert_eq!(store.events_after(&created.id, 1).await.unwrap(), []);
}

#[tokio::test]
async fn the_title_is_the_first_line_of_the_prompt() {
    let (_tmp, _dir, store) = open().await;
    let long = format!("{}🦀and more", "a".repeat(79));
    for (prompt, title) in [
        ("  Fix the bug \r\nin the parser", "Fix the bug".to_owned()),
        ("\n \n  Second try", "Second try".to_owned()),
        (long.as_str(), format!("{}🦀", "a".repeat(79))),
    ] {
        let task = store.create_task(new_task(prompt)).await.unwrap();
        assert_eq!(task.title, title);
        assert_eq!(task.prompt, prompt);
    }
}

#[tokio::test]
async fn prompt_length_is_checked() {
    let (_tmp, _dir, store) = open().await;
    // Characters, not bytes.
    for prompt in [String::new(), "é".repeat(20_001), " \n ".into()] {
        let error = store.create_task(new_task(&prompt)).await.err().unwrap();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert_eq!(error.detail.as_deref(), Some("prompt"));
    }
    store
        .create_task(new_task(&"é".repeat(20_000)))
        .await
        .unwrap();
}

#[tokio::test]
async fn limits_and_references_are_checked() {
    let (_tmp, _dir, store) = open().await;
    let mut no_tokens = new_task("x");
    no_tokens.token_limit = 0;
    let mut no_cost = new_task("x");
    no_cost.cost_limit_microusd = Some(0);
    for (new, field) in [(no_tokens, "token_limit"), (no_cost, "cost_limit_microusd")] {
        let error = store.create_task(new).await.err().unwrap();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert_eq!(error.detail.as_deref(), Some(field));
    }

    let mut lost = new_task("x");
    lost.project_id = "nowhere".into();
    let error = store.create_task(lost).await.err().unwrap();
    assert_eq!(error.code, ErrorCode::NotFound);
    let error = store.task("nothing").await.err().unwrap();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn paging_skips_and_repeats_nothing() {
    let (_tmp, dir, store) = open().await;
    let mut ids = Vec::new();
    for _ in 0..5 {
        ids.push(store.create_task(new_task("x")).await.unwrap().id);
    }
    let mut elsewhere = new_task("x");
    elsewhere.project_id = "other".into();
    let elsewhere = store.create_task(elsewhere).await.unwrap().id;
    // All in one millisecond, so that only the id tells them apart.
    let mut db = raw(&dir).await;
    sqlx::query("UPDATE tasks SET created_at = 5")
        .execute(&mut db)
        .await
        .unwrap();

    for (project, mut expected) in [
        (Some("p"), ids.clone()),
        (None, [ids, vec![elsewhere]].concat()),
    ] {
        expected.sort();
        expected.reverse();
        let mut seen: Vec<String> = Vec::new();
        loop {
            let before = seen.last().map(String::as_str);
            let page = store.tasks(project, before, 2).await.unwrap();
            if page.is_empty() {
                break;
            }
            assert!(page.len() <= 2);
            seen.extend(page.into_iter().map(|task| task.id));
            assert!(seen.len() <= expected.len(), "repeated: {seen:?}");
        }
        assert_eq!(seen, expected, "{project:?}");
    }

    let error = store.tasks(None, Some("nothing"), 2).await.err().unwrap();
    assert_eq!(error.code, ErrorCode::NotFound);
}
