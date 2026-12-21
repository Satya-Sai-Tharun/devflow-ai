//! Needs an empty, local, disposable PostgreSQL database whose name ends in `_test`:
//! `cargo test --test migrations -- --ignored`
use devflow_api::config::{Environment, Settings};
use devflow_api::db;
use devflow_api::task::{State, TerminalReason};
use sqlx::{Acquire, PgConnection};

#[tokio::test]
#[ignore = "needs PostgreSQL"]
async fn fresh_database_migrates_and_becomes_ready() {
    let settings = Settings::load().unwrap();
    let options: sqlx::postgres::PgConnectOptions = settings.database_url.parse().unwrap();
    assert!(
        settings.environment != Environment::Production
            && ["localhost", "127.0.0.1", "::1"].contains(&options.get_host())
            && options
                .get_database()
                .is_some_and(|name| name.ends_with("_test")),
        "integration tests require a local, non-production database named *_test"
    );
    let pool = db::pool(&settings.database_url).unwrap();
    let relations: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.tables \
         WHERE table_schema NOT IN ('pg_catalog', 'information_schema')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        relations, 0,
        "integration database must be empty before the test"
    );

    assert!(!db::is_ready(&pool).await);
    db::MIGRATOR.run(&pool).await.unwrap();
    assert!(db::is_ready(&pool).await);
    db::MIGRATOR.run(&pool).await.unwrap();
    assert!(db::is_ready(&pool).await);
    core_schema_rules(&pool).await;
}

const TASK: &str = "INSERT INTO tasks (public_id, workspace_id, owner_id, state, terminal_reason, finished_at) \
     VALUES (gen_random_uuid(), 1, 1, $1, $2, CASE WHEN $3 THEN now() END)";

/// Runs `sql` in a savepoint and reports whether the database accepted it.
async fn accepts(connection: &mut PgConnection, sql: &'static str) -> bool {
    let mut savepoint = connection.begin().await.unwrap();
    let result = sqlx::query(sql).execute(&mut *savepoint).await;
    savepoint.rollback().await.unwrap();
    result.is_ok()
}

async fn accepts_task(
    connection: &mut PgConnection,
    state: &str,
    reason: Option<&str>,
    finished: bool,
) -> bool {
    let mut savepoint = connection.begin().await.unwrap();
    let result = sqlx::query(TASK)
        .bind(state)
        .bind(reason)
        .bind(finished)
        .execute(&mut *savepoint)
        .await;
    savepoint.rollback().await.unwrap();
    result.is_ok()
}

/// Everything happens in one transaction that is never committed.
async fn core_schema_rules(pool: &sqlx::PgPool) {
    use State::*;
    use TerminalReason::*;

    let mut tx = pool.begin().await.unwrap();
    for sql in [
        "INSERT INTO users (public_id, display_name, username, password_hash) VALUES (gen_random_uuid(), 'u', 'u', 'x')",
        "INSERT INTO workspaces (public_id, name, owner_id) VALUES (gen_random_uuid(), 'w', 1)",
        "INSERT INTO workspace_members (workspace_id, user_id, role) VALUES (1, 1, 'owner')",
    ] {
        sqlx::query(sql).execute(&mut *tx).await.unwrap();
    }

    // The SQL lists must agree with the Rust lifecycle, so they cannot drift.
    for state in [
        Queued,
        Running,
        NeedsApproval,
        Completed,
        Failed,
        Cancelled,
        Blocked,
    ] {
        let terminal = matches!(state, Completed | Failed | Cancelled);
        for reason in [
            None,
            Some(CompletedVerified),
            Some(CompletedPartial),
            Some(ApprovalRejected),
            Some(ApprovalExpired),
            Some(VerificationFailed),
            Some(RetriesExhausted),
            Some(BudgetExhausted),
            Some(PolicyDenied),
            Some(InternalError),
            Some(CancelledByRequest),
        ] {
            let fits = match (state, reason) {
                (Completed, Some(CompletedVerified | CompletedPartial)) => true,
                (Cancelled, Some(CancelledByRequest)) => true,
                (Failed, Some(code)) => !matches!(
                    code,
                    CompletedVerified | CompletedPartial | CancelledByRequest
                ),
                (Completed | Cancelled | Failed, _) => false,
                (_, reason) => reason.is_none(),
            };
            let code = reason.map(TerminalReason::as_str);
            let got = accepts_task(&mut tx, state.as_str(), code, terminal).await;
            assert_eq!(got, fits, "{state:?} {reason:?}");
        }
    }
    assert!(!accepts_task(&mut tx, "unknown", None, false).await);
    assert!(!accepts_task(&mut tx, "queued", None, true).await);

    sqlx::query(TASK)
        .bind("completed")
        .bind("completed_verified")
        .bind(true)
        .execute(&mut *tx)
        .await
        .unwrap();
    for sql in [
        "INSERT INTO task_attempts (task_id, attempt_number) SELECT id, 1 FROM tasks",
        "UPDATE tasks SET current_attempt_id = (SELECT id FROM task_attempts)",
        "INSERT INTO task_transitions (task_id, to_state, actor_type) SELECT id, 'queued', 'system' FROM tasks",
        "INSERT INTO task_events (task_id, seq, event_type, actor) SELECT id, 1, 'task.status_changed', 'system' FROM tasks",
        "INSERT INTO audit_events (actor_type, action, target_type, task_id, outcome) \
         SELECT 'system', 'task.created', 'task', id, 'success' FROM tasks",
    ] {
        sqlx::query(sql).execute(&mut *tx).await.unwrap();
    }

    for refused in [
        "UPDATE tasks SET state = 'queued', terminal_reason = NULL, finished_at = NULL",
        "UPDATE task_transitions SET reason = 'edited'",
        "UPDATE task_events SET reason = 'edited'",
        "UPDATE audit_events SET action = 'edited'",
        "INSERT INTO task_events (task_id, seq, event_type, actor) SELECT id, 2, 'task.progress', 'worker' FROM tasks",
        "INSERT INTO workspace_members (workspace_id, user_id, role) VALUES (1, 1, 'admin')",
        "INSERT INTO outbox (task_id, intent_type, status, max_attempts) SELECT id, 'dispatch', 'claimed', 3 FROM tasks",
        "INSERT INTO approvals (task_id, requested_action, requested_scope, requested_by_type, expires_at, decision) \
         SELECT id, 'write', '{}', 'worker', now(), 'approved' FROM tasks",
        "INSERT INTO personal_access_tokens (public_id, user_id, name, token_hash, scope, expires_at) \
         VALUES (gen_random_uuid(), 1, 'n', 'x', 'admin', now() + interval '1 day')",
        "INSERT INTO personal_access_tokens (public_id, user_id, name, token_hash, scope, expires_at) \
         VALUES (gen_random_uuid(), 1, 'n', 'x', 'read', now() + interval '91 days')",
    ] {
        assert!(!accepts(&mut tx, refused).await, "{refused}");
    }

    // Erasing a task removes its history but keeps the audit fact (ADR 0006).
    sqlx::query("DELETE FROM tasks")
        .execute(&mut *tx)
        .await
        .unwrap();
    let left: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM task_transitions), (SELECT count(*) FROM audit_events)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(left, (0, 1));
}
