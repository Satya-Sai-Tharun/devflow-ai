//! `devflow-api prune`. Each test gets its own database: `cargo test -- --include-ignored`
//! with `DATABASE_URL` set as for `tasks_api.rs`.
use devflow_api::auth;
use devflow_api::retention::{self, Windows};
use sqlx::PgPool;
use sqlx::types::Uuid;

/// A task created 1000 days ago with every dependent row, its attempt linked from the task,
/// its transition, step and approval, and its checkpoints keyed as the worker keys them.
async fn seed(pool: &PgPool, state: &str, reason: Option<&str>, finished: Option<i32>) -> Task {
    let public = Uuid::now_v7();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO tasks (public_id, workspace_id, owner_id, state, terminal_reason, created_at, finished_at) \
         SELECT $1, id, owner_id, $2, $3, now() - interval '1000 days', now() - make_interval(days => $4) \
         FROM workspaces RETURNING id",
    )
    .bind(public)
    .bind(state)
    .bind(reason)
    .bind(finished)
    .fetch_one(pool)
    .await
    .unwrap();
    for sql in [
        "INSERT INTO task_attempts (task_id, attempt_number, ended_at, outcome) VALUES ($1, 1, now(), 'succeeded')",
        "UPDATE tasks SET current_attempt_id = (SELECT id FROM task_attempts WHERE task_id = $1) WHERE id = $1",
        "INSERT INTO task_transitions (task_id, attempt_id, to_state, actor_type) \
         SELECT id, current_attempt_id, 'queued', 'system' FROM tasks WHERE id = $1",
        "INSERT INTO task_steps (task_id, attempt_id, step_key, idempotency_key, status, inputs_digest, outputs_ref, outputs_summary) \
         SELECT id, current_attempt_id, 'plan', public_id::text, 'succeeded', 'd', 'ref', '{}' FROM tasks WHERE id = $1",
        "INSERT INTO approvals (public_id, task_id, attempt_id, requested_action, requested_scope, requested_by_type, expires_at) \
         SELECT gen_random_uuid(), id, current_attempt_id, 'a', '{}', 'worker', now() FROM tasks WHERE id = $1",
        "INSERT INTO task_events (task_id, seq, event_type, actor) \
         SELECT $1, seq, 'task.status_changed', 'system' FROM generate_series(1, 2) seq",
        "INSERT INTO outbox (task_id, intent_type, status, max_attempts, delivered_at) \
         VALUES ($1, 'dispatch', 'delivered', 3, now() - interval '1000 days')",
        "INSERT INTO outbox (task_id, intent_type, status, max_attempts, dead_lettered_at) \
         VALUES ($1, 'resume', 'dead_letter', 3, now() - interval '1000 days')",
        "INSERT INTO idempotency_keys (user_id, workspace_id, key, request_digest, task_id) \
         SELECT owner_id, workspace_id, public_id::text, '\\x00', id FROM tasks WHERE id = $1",
    ] {
        sqlx::query(sql).bind(id).execute(pool).await.unwrap();
    }
    // The worker's thread ID is Python's str(uuid), built here without PostgreSQL.
    let thread = public.to_string();
    for sql in [
        "INSERT INTO checkpoints (thread_id, checkpoint_id, checkpoint) VALUES ($1, 'c1', '{}')",
        "INSERT INTO checkpoint_blobs (thread_id, channel, version, type) VALUES ($1, 'ch', '1', 'empty')",
        "INSERT INTO checkpoint_writes (thread_id, checkpoint_id, task_id, idx, channel, blob) \
         VALUES ($1, 'c1', 't', 0, 'ch', '\\x00')",
    ] {
        sqlx::query(sql).bind(&thread).execute(pool).await.unwrap();
    }
    Task { id, thread }
}

struct Task {
    id: i64,
    thread: String,
}

/// tasks, attempts, transitions, steps, step outputs, approvals, events, outbox,
/// idempotency keys, checkpoints, checkpoint blobs, checkpoint writes.
const FULL: [i64; 12] = [1, 1, 1, 1, 1, 1, 2, 2, 1, 1, 1, 1];

async fn rows(pool: &PgPool, task: &Task) -> Vec<i64> {
    sqlx::query_scalar(
        "SELECT ARRAY[(SELECT count(*) FROM tasks WHERE id = $1), \
             (SELECT count(*) FROM task_attempts WHERE task_id = $1), \
             (SELECT count(*) FROM task_transitions WHERE task_id = $1), \
             (SELECT count(*) FROM task_steps WHERE task_id = $1), \
             (SELECT count(*) FROM task_steps WHERE task_id = $1 AND outputs_ref IS NOT NULL AND outputs_summary IS NOT NULL), \
             (SELECT count(*) FROM approvals WHERE task_id = $1), \
             (SELECT count(*) FROM task_events WHERE task_id = $1), \
             (SELECT count(*) FROM outbox WHERE task_id = $1), \
             (SELECT count(*) FROM idempotency_keys WHERE task_id = $1), \
             (SELECT count(*) FROM checkpoints WHERE thread_id = $2), \
             (SELECT count(*) FROM checkpoint_blobs WHERE thread_id = $2), \
             (SELECT count(*) FROM checkpoint_writes WHERE thread_id = $2)]",
    )
    .bind(task.id)
    .bind(&task.thread)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn audit(pool: &PgPool) -> Vec<(String, bool)> {
    sqlx::query_as(
        "SELECT action, occurred_at < now() - interval '1 day' FROM audit_events ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

fn get(counts: &[(String, i64)], label: &str) -> i64 {
    let found = counts.iter().find(|(name, _)| name == label);
    found.unwrap_or_else(|| panic!("no count {label}")).1
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn prune_follows_each_window_and_spares_unfinished_tasks(pool: PgPool) {
    auth::create_user(&pool, "alice", "correct horse battery")
        .await
        .unwrap();
    let windows = Windows::default();
    let gone = seed(&pool, "completed", Some("completed_verified"), Some(400)).await;
    let gone_too = seed(&pool, "cancelled", Some("cancelled_by_request"), Some(366)).await;
    let steps_gone = seed(&pool, "failed", Some("retries_exhausted"), Some(200)).await;
    let events_gone = seed(&pool, "cancelled", Some("cancelled_by_request"), Some(100)).await;
    let outputs_gone = seed(&pool, "completed", Some("completed_partial"), Some(40)).await;
    let recent = seed(&pool, "completed", Some("completed_verified"), Some(10)).await;
    let mut unfinished = Vec::new();
    for state in ["running", "needs_approval", "blocked", "queued"] {
        unfinished.push(seed(&pool, state, None, None).await);
    }
    for days in [800, 0] {
        sqlx::query(
            "INSERT INTO audit_events (occurred_at, actor_type, action, target_type, outcome) \
             VALUES (now() - make_interval(days => $1), 'system', 'seeded', 'task', 'success')",
        )
        .bind(days)
        .execute(&pool)
        .await
        .unwrap();
    }
    let all: Vec<&Task> = [
        &gone,
        &gone_too,
        &steps_gone,
        &events_gone,
        &outputs_gone,
        &recent,
    ]
    .into_iter()
    .chain(&unfinished)
    .collect();
    let mut before = Vec::new();
    for task in &all {
        before.push(rows(&pool, task).await);
    }

    // A dry run changes nothing and writes no audit row.
    let planned = retention::prune(&pool, &windows, false, 1).await.unwrap();
    let mut after = Vec::new();
    for task in &all {
        after.push(rows(&pool, task).await);
    }
    assert_eq!(after, before);
    let trail = audit(&pool).await;
    assert!(trail.iter().all(|(action, _)| action != "retention.pruned"));

    // Batches of one: every loop has to move past its first batch.
    let done = retention::prune(&pool, &windows, true, 1).await.unwrap();
    // A dry run counts each step against today's rows, so the task step also counts
    // steps, events and outbox rows that an earlier step takes first.
    for ((label, n), (same, planned)) in done.iter().zip(&planned) {
        assert_eq!(label, same);
        if label.starts_with("tasks.") {
            assert!(n <= planned, "{label}");
        } else {
            assert_eq!(n, planned, "{label}");
        }
    }
    assert_eq!(rows(&pool, &gone).await, [0; 12]);
    assert_eq!(rows(&pool, &gone_too).await, [0; 12]);
    assert_eq!(
        rows(&pool, &steps_gone).await,
        [1, 1, 1, 0, 0, 1, 0, 0, 1, 0, 0, 0]
    );
    assert_eq!(
        rows(&pool, &events_gone).await,
        [1, 1, 1, 1, 0, 1, 0, 0, 1, 0, 0, 0]
    );
    assert_eq!(
        rows(&pool, &outputs_gone).await,
        [1, 1, 1, 1, 0, 1, 2, 0, 1, 0, 0, 0]
    );
    // Its outbox rows ended 1000 days ago, so only they go.
    assert_eq!(
        rows(&pool, &recent).await,
        [1, 1, 1, 1, 1, 1, 2, 0, 1, 1, 1, 1]
    );
    for task in &unfinished {
        assert_eq!(rows(&pool, task).await, FULL);
    }
    for (label, expected) in [
        ("tasks.tasks", 2),
        ("tasks.task_attempts", 2),
        ("tasks.task_steps", 0),
        ("tasks.idempotency_keys", 2),
        ("steps.task_steps", 3),
        ("events.task_events", 8),
        ("outputs.checkpoints", 5),
        ("outputs.checkpoint_blobs", 5),
        ("outputs.checkpoint_writes", 5),
        ("outputs.task_steps", 5),
        ("outbox_delivered.outbox", 6),
        ("outbox_dead_letter.outbox", 6),
        ("audit.audit_events", 1),
    ] {
        assert_eq!(get(&done, label), expected, "{label}");
    }
    let pruned = audit(&pool).await;
    assert_eq!(pruned.len(), trail.len());
    assert!(pruned.iter().all(|(_, old)| !old));
    let payload: serde_json::Value = sqlx::query_scalar(
        "SELECT payload FROM audit_events WHERE action = 'retention.pruned' AND actor_type = 'system'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(payload["counts"]["tasks.tasks"], 2);
    assert_eq!(payload["windows_days"]["tasks"], 365);

    let again = retention::prune(&pool, &windows, true, 1).await.unwrap();
    assert!(again.iter().all(|(_, n)| *n == 0), "{again:?}");
}

/// Steps and events outlive the task here, so the task delete itself has to take
/// attempts that transitions, steps, approvals and the task still point at.
#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn attempts_go_only_with_their_task(pool: PgPool) {
    auth::create_user(&pool, "alice", "correct horse battery")
        .await
        .unwrap();
    let windows = Windows {
        steps: 1000,
        events: 1000,
        ..Windows::default()
    };
    let tasks = [
        seed(&pool, "completed", Some("completed_verified"), Some(400)).await,
        seed(&pool, "failed", Some("internal_error"), Some(500)).await,
    ];
    let done = retention::prune(&pool, &windows, true, 1).await.unwrap();
    for task in &tasks {
        assert_eq!(rows(&pool, task).await, [0; 12]);
    }
    for (label, expected) in [
        ("tasks.tasks", 2),
        ("tasks.task_attempts", 2),
        ("tasks.task_transitions", 2),
        ("tasks.task_steps", 2),
        ("tasks.approvals", 2),
        ("tasks.task_events", 4),
    ] {
        assert_eq!(get(&done, label), expected, "{label}");
    }
}

#[test]
fn windows_default_to_the_accepted_values_and_refuse_under_a_day() {
    let windows = Windows::from_lookup(|_| None).unwrap();
    let days = [
        windows.outbox_delivered,
        windows.outbox_dead_letter,
        windows.outputs,
        windows.events,
        windows.steps,
        windows.tasks,
        windows.audit,
        windows.credentials,
    ];
    assert_eq!(days, [7, 90, 30, 90, 180, 365, 730, 30]);

    let with = |name: &'static str, value: &'static str| {
        Windows::from_lookup(move |wanted| (wanted == name).then(|| value.to_owned()))
    };
    assert_eq!(with("DEVFLOW_RETAIN_TASKS_DAYS", "400").unwrap().tasks, 400);
    for value in ["0", "-1", "0.5", "abc", "", "36501"] {
        let error = with("DEVFLOW_RETAIN_EVENTS_DAYS", value).err().unwrap();
        assert!(error.contains("DEVFLOW_RETAIN_EVENTS_DAYS"), "{value}");
    }
    // Checkpoints have no foreign key, so their window may not exceed the task window.
    assert!(with("DEVFLOW_RETAIN_OUTPUTS_DAYS", "400").is_err());
}

/// Sessions and tokens go 30 days after they expire or are revoked, whichever came first.
#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn prune_deletes_credentials_long_after_they_ended(pool: PgPool) {
    auth::create_user(&pool, "alice", "correct horse battery")
        .await
        .unwrap();
    // (label, days from now it expires, days ago it was revoked, stays)
    let cases: [(&str, i32, Option<i32>, bool); 5] = [
        ("live", 1, None, true),
        ("just_expired", -29, None, true),
        ("long_expired", -31, None, false),
        ("just_revoked", 1, Some(29), true),
        ("long_revoked", 1, Some(31), false),
    ];
    for (label, expires, revoked, _) in cases {
        for sql in [
            "INSERT INTO sessions (token_hash, user_id, created_at, expires_at, revoked_at) \
             SELECT convert_to($1, 'UTF8'), id, now() - interval '60 days', \
                 now() + make_interval(days => $2), now() - make_interval(days => $3) FROM users",
            "INSERT INTO personal_access_tokens \
                 (public_id, user_id, name, token_hash, scope, created_at, expires_at, revoked_at) \
             SELECT gen_random_uuid(), id, $1, convert_to($1, 'UTF8'), 'read', now() - interval '60 days', \
                 now() + make_interval(days => $2), now() - make_interval(days => $3) FROM users",
        ] {
            sqlx::query(sql)
                .bind(label)
                .bind(expires)
                .bind(revoked)
                .execute(&pool)
                .await
                .unwrap();
        }
    }
    let windows = Windows::default();
    let kept: Vec<&str> = cases.iter().filter(|c| c.3).map(|c| c.0).collect();
    let left = async || {
        let mut both = Vec::new();
        for sql in [
            "SELECT convert_from(token_hash, 'UTF8') FROM sessions ORDER BY 1",
            "SELECT name FROM personal_access_tokens ORDER BY 1",
        ] {
            let names: Vec<String> = sqlx::query_scalar(sql).fetch_all(&pool).await.unwrap();
            both.push(names);
        }
        both
    };

    let planned = retention::prune(&pool, &windows, false, 500).await.unwrap();
    assert!(left().await.iter().all(|names| names.len() == cases.len()));
    let done = retention::prune(&pool, &windows, true, 500).await.unwrap();
    for label in ["credentials.sessions", "credentials.personal_access_tokens"] {
        assert_eq!(get(&planned, label), 2, "{label}");
        assert_eq!(get(&done, label), 2, "{label}");
    }
    let mut kept = kept;
    kept.sort_unstable();
    for names in left().await {
        assert_eq!(names, kept);
    }
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn pruning_a_retried_task_leaves_its_retry(pool: PgPool) {
    auth::create_user(&pool, "alice", "correct horse battery")
        .await
        .unwrap();
    let old = seed(&pool, "failed", Some("approval_rejected"), Some(400)).await;
    let young = seed(&pool, "queued", None, None).await;
    sqlx::query("UPDATE tasks SET retry_of = $1 WHERE id = $2")
        .bind(old.id)
        .bind(young.id)
        .execute(&pool)
        .await
        .unwrap();

    retention::prune(&pool, &Windows::default(), true, 100)
        .await
        .unwrap();

    assert_eq!(rows(&pool, &old).await[0], 0);
    let source: Option<i64> = sqlx::query_scalar("SELECT retry_of FROM tasks WHERE id = $1")
        .bind(young.id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(source, None);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn answers_and_model_calls_age_out(pool: PgPool) {
    auth::create_user(&pool, "alice", "correct horse battery")
        .await
        .unwrap();
    let old = seed(&pool, "completed", Some("completed_verified"), Some(200)).await;
    let month = seed(&pool, "completed", Some("completed_verified"), Some(40)).await;
    let recent = seed(&pool, "completed", Some("completed_verified"), Some(10)).await;
    // A failed check leaves output and no answer.
    let failed = seed(&pool, "failed", Some("verification_failed"), Some(40)).await;
    sqlx::query("UPDATE tasks SET check_output = 'o' WHERE id = ANY($1)")
        .bind([month.id, recent.id, failed.id])
        .execute(&pool)
        .await
        .unwrap();
    for task in [&old, &month, &recent] {
        for sql in [
            "UPDATE tasks SET answer = 'a' WHERE id = $1",
            "UPDATE approvals SET detail = 'd' WHERE task_id = $1",
            "INSERT INTO model_calls (task_id, attempt_id, kind, provider, model, input_tokens, \
             output_tokens, duration_ms, outcome) SELECT id, current_attempt_id, 'plan', \
             'ollama', 'm', 1, 1, 1, 'ok' FROM tasks WHERE id = $1",
        ] {
            sqlx::query(sql).bind(task.id).execute(&pool).await.unwrap();
        }
    }

    let done = retention::prune(&pool, &Windows::default(), true, 1)
        .await
        .unwrap();

    let outputs: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM tasks WHERE check_output IS NOT NULL")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(outputs, [recent.id]);

    let left: Vec<(i64, bool, i64)> = sqlx::query_as(
        "SELECT id, answer IS NOT NULL, \
         (SELECT count(*) FROM model_calls m WHERE m.task_id = t.id) FROM tasks t ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        left,
        [
            (old.id, false, 0),
            (month.id, false, 1),
            (recent.id, true, 1),
            (failed.id, false, 0)
        ]
    );
    assert_eq!(get(&done, "outputs.tasks"), 3);
    assert_eq!(get(&done, "steps.model_calls"), 1);
    assert_eq!(get(&done, "outputs.approvals"), 2);
    let kept: Vec<i64> =
        sqlx::query_scalar("SELECT task_id FROM approvals WHERE detail IS NOT NULL")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(kept, [recent.id]);
}
