//! `devflow-api erase`. Run like `retention.rs`: `cargo test -- --include-ignored`.
use devflow_api::auth;
use devflow_api::erasure::{self, Error, Subject};
use sqlx::PgPool;
use sqlx::types::Uuid;

async fn user(pool: &PgPool, name: &str) -> i64 {
    auth::create_user(pool, name, "correct horse battery")
        .await
        .unwrap();
    sqlx::query_scalar("SELECT id FROM users WHERE username = $1")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A task in `workspace_of`'s personal workspace, with the rows that carry content.
async fn task(
    pool: &PgPool,
    owner: i64,
    workspace_of: i64,
    state: &str,
    retry_of: Option<i64>,
) -> (i64, String) {
    let public = Uuid::now_v7();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO tasks (public_id, workspace_id, owner_id, state, terminal_reason, finished_at, \
             description, retry_of) \
         SELECT $1, id, $2, $3, CASE WHEN $3 = 'failed' THEN 'internal_error' END, \
             CASE WHEN $3 = 'failed' THEN now() END, 'secret prompt', $5 \
         FROM workspaces WHERE owner_id = $4 RETURNING id",
    )
    .bind(public)
    .bind(owner)
    .bind(state)
    .bind(workspace_of)
    .bind(retry_of)
    .fetch_one(pool)
    .await
    .unwrap();
    let thread = public.to_string();
    sqlx::query(
        "INSERT INTO checkpoints (thread_id, checkpoint_id, checkpoint) VALUES ($1, 'c1', '{}')",
    )
    .bind(&thread)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO audit_events (actor_type, actor_id, action, target_type, target_id, task_id, outcome) \
         VALUES ('user', $1, 'task.submitted', 'task', $2, $2, 'success')",
    )
    .bind(owner)
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    (id, format!("task_{}", public.simple()))
}

/// What `user` typed while cancelling and deciding on somebody's task.
async fn typed_reasons(pool: &PgPool, task: i64, user: i64) {
    sqlx::query(
        "INSERT INTO task_events (task_id, seq, event_type, actor, payload) \
         SELECT $1, 1, 'task.cancellation_requested', 'principal_' || replace(public_id::text, '-', ''), \
             '{\"reason\": \"typed words\"}' FROM users WHERE id = $2",
    )
    .bind(task)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO approvals (public_id, task_id, requested_action, requested_scope, requested_by_type, \
             expires_at, decision, decided_by, decided_at, decision_reason) \
         VALUES (gen_random_uuid(), $1, 'a', '{}', 'worker', now(), 'rejected', $2, now(), 'typed words')",
    )
    .bind(task)
    .bind(user)
    .execute(pool)
    .await
    .unwrap();
}

async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

/// Every row that could name the person or hold their words.
const TRACES: &str = "SELECT (SELECT count(*) FROM users WHERE username = 'alice' OR display_name = 'alice') \
     + (SELECT count(*) FROM workspaces WHERE name = 'alice') \
     + (SELECT count(*) FROM approvals WHERE decision_reason IS NOT NULL) \
     + (SELECT count(*) FROM task_events WHERE payload->>'reason' IS NOT NULL)";

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_task_takes_its_retry_chain_and_keeps_the_audit(pool: PgPool) {
    let alice = user(&pool, "alice").await;
    let (first, _) = task(&pool, alice, alice, "failed", None).await;
    let (second, public) = task(&pool, alice, alice, "failed", Some(first)).await;
    task(&pool, alice, alice, "queued", Some(second)).await;
    task(&pool, alice, alice, "queued", None).await;

    let subject = Subject::Task(public);
    erasure::erase(&pool, &subject, false).await.unwrap();
    assert_eq!(count(&pool, "SELECT count(*) FROM tasks").await, 4);
    assert_eq!(count(&pool, "SELECT count(*) FROM audit_events").await, 4);

    let counts = erasure::erase(&pool, &subject, true).await.unwrap();
    assert!(counts.contains(&("tasks".into(), 3)), "{counts:?}");
    assert_eq!(count(&pool, "SELECT count(*) FROM tasks").await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM checkpoints").await, 1);
    let applied = "SELECT count(*) FROM audit_events WHERE action = 'erasure.applied'";
    assert_eq!(count(&pool, applied).await, 1);
    assert_eq!(count(&pool, "SELECT count(*) FROM audit_events").await, 5);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_user_leaves_nothing_that_names_them(pool: PgPool) {
    let alice = user(&pool, "alice").await;
    let bob = user(&pool, "bob").await;
    // Alice works in Bob's workspace, and Bob in Alice's.
    for (member, of) in [(alice, bob), (bob, alice)] {
        sqlx::query(
            "INSERT INTO workspace_members (workspace_id, user_id, role) \
             SELECT id, $1, 'member' FROM workspaces WHERE owner_id = $2",
        )
        .bind(member)
        .bind(of)
        .execute(&pool)
        .await
        .unwrap();
    }
    task(&pool, alice, bob, "queued", None).await;
    let (bobs, _) = task(&pool, bob, bob, "failed", None).await;
    task(&pool, bob, alice, "queued", None).await;
    typed_reasons(&pool, bobs, alice).await;

    let subject = Subject::User("Alice".into());
    erasure::erase(&pool, &subject, false).await.unwrap();
    assert!(count(&pool, TRACES).await > 0);

    erasure::erase(&pool, &subject, true).await.unwrap();
    assert_eq!(count(&pool, TRACES).await, 0);
    // Bob's tasks stay, one of them in the workspace Alice owned.
    assert_eq!(count(&pool, "SELECT count(*) FROM tasks").await, 2);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM workspaces WHERE name = 'erased'"
        )
        .await,
        1
    );
    let placeholder = "SELECT count(*) FROM users WHERE username LIKE 'erased-%' \
                       AND display_name = 'erased' AND NOT is_active AND password_hash = '!'";
    assert_eq!(count(&pool, placeholder).await, 1);
    let memberships = "SELECT count(*) FROM workspace_members m JOIN users u ON u.id = m.user_id \
                       WHERE NOT u.is_active";
    assert_eq!(count(&pool, memberships).await, 0);
    assert!(matches!(
        erasure::erase(&pool, &subject, true).await,
        Err(Error::NotFound)
    ));
    // Outside an erasure the history is still append-only.
    assert!(
        sqlx::query("UPDATE task_events SET actor = 'x'")
            .execute(&pool)
            .await
            .is_err()
    );
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_lone_workspace_goes_with_its_owner(pool: PgPool) {
    let alice = user(&pool, "alice").await;
    task(&pool, alice, alice, "queued", None).await;
    erasure::erase(&pool, &Subject::User("alice".into()), true)
        .await
        .unwrap();
    assert_eq!(count(&pool, "SELECT count(*) FROM workspaces").await, 0);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_running_task_or_an_unknown_subject_changes_nothing(pool: PgPool) {
    let alice = user(&pool, "alice").await;
    task(&pool, alice, alice, "queued", None).await;
    let (_, running) = task(&pool, alice, alice, "running", None).await;

    match erasure::erase(&pool, &Subject::User("alice".into()), true).await {
        Err(Error::Running(ids)) => assert_eq!(ids, [running]),
        other => panic!("{other:?}"),
    }
    for subject in [
        Subject::User("nobody".into()),
        Subject::Task("task_nothing".into()),
        Subject::Task(format!("task_{}", Uuid::now_v7().simple())),
    ] {
        let refused = erasure::erase(&pool, &subject, true).await;
        assert!(matches!(refused, Err(Error::NotFound)), "{refused:?}");
    }
    assert_eq!(count(&pool, "SELECT count(*) FROM tasks").await, 2);
    assert_eq!(count(&pool, "SELECT count(*) FROM audit_events").await, 2);
    assert_eq!(count(&pool, TRACES).await, 2);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn an_erased_users_files_go_and_their_colleagues_stay(pool: PgPool) {
    let alice = user(&pool, "alice").await;
    let bob = user(&pool, "bob").await;
    // Both in alice's workspace, each with one file there.
    sqlx::query(
        "INSERT INTO workspace_members (workspace_id, user_id, role) \
         SELECT id, $2, 'member' FROM workspaces WHERE owner_id = $1",
    )
    .bind(alice)
    .bind(bob)
    .execute(&pool)
    .await
    .unwrap();
    for (name, uploader) in [("a", alice), ("b", bob)] {
        sqlx::query(
            "WITH f AS (INSERT INTO workspace_files (public_id, workspace_id, uploaded_by, name, size_bytes, sha256) \
             SELECT gen_random_uuid(), id, $2, $3, 1, '' FROM workspaces WHERE owner_id = $1 RETURNING id) \
             INSERT INTO file_chunks (file_id, ordinal, first_line, body) SELECT id, 1, 1, $3 FROM f",
        )
        .bind(alice)
        .bind(uploader)
        .bind(name)
        .execute(&pool)
        .await
        .unwrap();
    }
    erasure::erase(&pool, &Subject::User("bob".into()), true)
        .await
        .unwrap();
    assert_eq!(
        count(&pool, "SELECT count(*) FROM file_chunks WHERE body = 'b'").await,
        0
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM workspace_files").await,
        1
    );
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn an_erased_task_is_remembered_until_its_sandbox_is_removed(pool: PgPool) {
    let alice = user(&pool, "alice").await;
    let (_, id) = task(&pool, alice, alice, "failed", None).await;
    let public = Uuid::parse_str(id.trim_start_matches("task_")).unwrap();
    erasure::erase(&pool, &Subject::Task(id), true)
        .await
        .unwrap();
    let left: Vec<Uuid> = sqlx::query_scalar("SELECT public_id FROM erased_sandboxes")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(left, [public]);
}
