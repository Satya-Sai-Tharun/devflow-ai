//! Each test gets its own database. Needs `DATABASE_URL` for a local PostgreSQL role that
//! may create databases, and not the database `migrations.rs` uses:
//! `cargo test -- --include-ignored`
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use devflow_api::{auth, http};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const PASSWORD: &str = "correct horse battery";

struct Reply {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Value,
}

/// The pool as `serve` has it: connected as the API's limited database role.
fn as_api(pool: &sqlx::PgPool) -> sqlx::PgPool {
    sqlx::postgres::PgPoolOptions::new()
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE devflow_api").execute(conn).await?;
                Ok(())
            })
        })
        .connect_lazy_with((*pool.connect_options()).clone())
}

async fn send(
    app: &Router,
    method: &str,
    path: &str,
    cookie: Option<&str>,
    key: Option<&str>,
    body: Option<Value>,
) -> Reply {
    let mut request = Request::builder().method(method).uri(path);
    // One credential per line: `Bearer ...` and `Basic ...` go in `Authorization`, the rest is a cookie.
    for credential in cookie.into_iter().flat_map(|value| value.split('\n')) {
        let authorization = ["Bearer ", "Basic "]
            .iter()
            .any(|p| credential.starts_with(p));
        let name = if authorization {
            header::AUTHORIZATION
        } else {
            header::COOKIE
        };
        request = request.header(name, credential);
    }
    if let Some(key) = key {
        request = request.header("idempotency-key", key);
    }
    if body.is_some() {
        request = request.header(header::CONTENT_TYPE, "application/json");
    }
    let body = body.map_or_else(Body::empty, |value| Body::from(value.to_string()));
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    Reply {
        status: parts.status,
        headers: parts.headers,
        body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

async fn login(app: &Router, username: &str, password: &str) -> Reply {
    let body = json!({"username": username, "password": password});
    send(app, "POST", "/api/v1/session", None, None, Some(body)).await
}

/// A new user with their own workspace, signed in. Returns the `Cookie` header value.
async fn signed_in(pool: &PgPool, app: &Router, username: &str) -> String {
    auth::create_user(pool, username, PASSWORD).await.unwrap();
    let reply = login(app, username, PASSWORD).await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    let cookie = reply.headers[header::SET_COOKIE].to_str().unwrap();
    for flag in ["HttpOnly", "Secure", "SameSite=Strict", "Path=/"] {
        assert!(cookie.contains(flag), "{flag}");
    }
    cookie.split(';').next().unwrap().to_owned()
}

async fn create(app: &Router, cookie: &str, key: &str, prompt: &str) -> Reply {
    let body = json!({"prompt": prompt});
    send(
        app,
        "POST",
        "/api/v1/tasks",
        Some(cookie),
        Some(key),
        Some(body),
    )
    .await
}

async fn count(pool: &PgPool, table: &'static str) -> i64 {
    let sql = match table {
        "tasks" => "SELECT count(*) FROM tasks",
        "task_transitions" => "SELECT count(*) FROM task_transitions",
        "task_events" => "SELECT count(*) FROM task_events",
        "audit_events" => "SELECT count(*) FROM audit_events",
        "outbox" => "SELECT count(*) FROM outbox",
        other => panic!("unknown table {other}"),
    };
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn every_task_route_requires_a_session(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let forged = Some("session=0000");
    for cookie in [None, forged] {
        for (method, path) in [
            ("GET", "/api/v1/tasks"),
            ("GET", "/api/v1/tasks/task_00000000000000000000000000000000"),
            ("POST", "/api/v1/tasks"),
            (
                "POST",
                "/api/v1/tasks/task_00000000000000000000000000000000/cancel",
            ),
            (
                "POST",
                "/api/v1/tasks/task_00000000000000000000000000000000/approval",
            ),
            (
                "POST",
                "/api/v1/tasks/task_00000000000000000000000000000000/retry",
            ),
            ("DELETE", "/api/v1/session"),
            ("GET", "/api/v1/tokens"),
            ("POST", "/api/v1/tokens"),
            ("GET", "/api/v1/files"),
            ("POST", "/api/v1/files"),
            (
                "DELETE",
                "/api/v1/files/file_00000000000000000000000000000000",
            ),
            (
                "DELETE",
                "/api/v1/tokens/token_00000000000000000000000000000000",
            ),
            (
                "GET",
                "/api/v1/tasks/task_00000000000000000000000000000000/events",
            ),
        ] {
            let body = (method == "POST").then(|| json!({"prompt": "x"}));
            let reply = send(&app, method, path, cookie, Some("k"), body).await;
            assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{method} {path}");
            assert_eq!(reply.body["error"]["code"], "unauthenticated");
            assert_eq!(
                reply.body["error"]["request_id"].as_str(),
                reply.headers["x-request-id"].to_str().ok()
            );
        }
    }
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn submission_commits_the_task_with_its_dispatch_intent(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;

    let reply = create(&app, &cookie, "key-1", "Fix the bug").await;
    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
    assert_eq!(reply.body["status"], "queued");
    let id = reply.body["task_id"].as_str().unwrap();
    assert!(id.starts_with("task_") && id.len() == 37);
    assert_eq!(reply.body["status_url"], format!("/api/v1/tasks/{id}"));
    assert!(reply.body["created_at"].as_str().unwrap().ends_with('Z'));
    for table in [
        "tasks",
        "task_transitions",
        "task_events",
        "audit_events",
        "outbox",
    ] {
        assert_eq!(count(&pool, table).await, 1, "{table}");
    }

    let path = format!("/api/v1/tasks/{id}");
    let snapshot = send(&app, "GET", &path, Some(&cookie), None, None).await;
    assert_eq!(snapshot.status, StatusCode::OK);
    assert_eq!(snapshot.body["status"], "queued");
    assert_eq!(snapshot.body["attempt"], 0);

    let list = send(&app, "GET", "/api/v1/tasks", Some(&cookie), None, None).await;
    assert_eq!(list.body["items"][0]["task_id"], id);
    assert_eq!(list.body["page"]["has_more"], false);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_repeated_key_never_creates_a_second_task(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;

    let (first, second) = tokio::join!(
        create(&app, &cookie, "key-1", "same"),
        create(&app, &cookie, "key-1", "same")
    );
    assert_eq!(first.body["task_id"], second.body["task_id"]);
    assert_eq!(count(&pool, "tasks").await, 1);
    assert_eq!(count(&pool, "outbox").await, 1);

    let other = create(&app, &cookie, "key-1", "different").await;
    assert_eq!(other.status, StatusCode::CONFLICT);
    assert_eq!(
        other.body["error"]["code"],
        "conflict_idempotency_key_reuse"
    );
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn another_workspace_looks_like_no_task_at_all(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let bob = signed_in(&pool, &app, "bob").await;
    let task = create(&app, &alice, "key-1", "secret").await;
    let id = task.body["task_id"].as_str().unwrap();

    let path = format!("/api/v1/tasks/{id}");
    let hidden = send(&app, "GET", &path, Some(&bob), None, None).await;
    let absent_path = "/api/v1/tasks/task_00000000000000000000000000000000";
    let absent = send(&app, "GET", absent_path, Some(&bob), None, None).await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND);
    assert_eq!(absent.status, StatusCode::NOT_FOUND);
    for field in ["code", "message", "retryable"] {
        assert_eq!(hidden.body["error"][field], absent.body["error"][field]);
    }
    let list = send(&app, "GET", "/api/v1/tasks", Some(&bob), None, None).await;
    assert_eq!(list.body["items"], json!([]));
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_viewer_reads_but_cannot_create(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    sqlx::query("UPDATE workspace_members SET role = 'viewer'")
        .execute(&pool)
        .await
        .unwrap();

    let reply = create(&app, &cookie, "key-1", "x").await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(count(&pool, "tasks").await, 0);
    let list = send(&app, "GET", "/api/v1/tasks", Some(&cookie), None, None).await;
    assert_eq!(list.status, StatusCode::OK);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn bad_submissions_are_rejected_and_store_nothing(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let too_long = "x".repeat(10_001);
    for body in [
        json!({"prompt": ""}),
        json!({"prompt": too_long}),
        json!({"prompt": "x", "workspace_id": 1}),
        json!({}),
    ] {
        let reply = send(
            &app,
            "POST",
            "/api/v1/tasks",
            Some(&cookie),
            Some("k"),
            Some(body),
        )
        .await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.body);
    }
    let body = Some(json!({"prompt": "x"}));
    let no_key = send(&app, "POST", "/api/v1/tasks", Some(&cookie), None, body).await;
    assert_eq!(no_key.status, StatusCode::BAD_REQUEST);
    let body = Some(json!({"prompt": "x".repeat(65 * 1024)}));
    let too_big = send(
        &app,
        "POST",
        "/api/v1/tasks",
        Some(&cookie),
        Some("k"),
        body,
    )
    .await;
    assert_eq!(
        too_big.status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "{}",
        too_big.body
    );
    assert_eq!(count(&pool, "tasks").await, 0);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn five_bad_passwords_lock_the_account_without_saying_so(pool: PgPool) {
    let app = http::router(as_api(&pool));
    auth::create_user(&pool, "alice", PASSWORD).await.unwrap();
    let unknown = login(&app, "nobody", PASSWORD).await;
    for _ in 0..5 {
        let reply = login(&app, "alice", "wrong password here").await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    }
    let locked = login(&app, "alice", PASSWORD).await;
    assert_eq!(locked.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        locked.body["error"]["message"],
        unknown.body["error"]["message"]
    );

    sqlx::query("UPDATE users SET locked_until = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        login(&app, "alice", PASSWORD).await.status,
        StatusCode::NO_CONTENT
    );
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn sessions_end_by_logout_idle_time_and_age(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let list = |cookie: String| {
        let app = app.clone();
        async move {
            send(&app, "GET", "/api/v1/tasks", Some(&cookie), None, None)
                .await
                .status
        }
    };
    assert_eq!(list(cookie.clone()).await, StatusCode::OK);

    for expire in [
        "UPDATE sessions SET last_seen_at = now() - interval '9 hours'",
        "UPDATE sessions SET last_seen_at = now(), expires_at = now() - interval '1 second'",
    ] {
        sqlx::query(expire).execute(&pool).await.unwrap();
        assert_eq!(
            list(cookie.clone()).await,
            StatusCode::UNAUTHORIZED,
            "{expire}"
        );
    }

    let again = login(&app, "alice", PASSWORD).await;
    let fresh = again.headers[header::SET_COOKIE].to_str().unwrap();
    let fresh = fresh.split(';').next().unwrap().to_owned();
    let out = send(&app, "DELETE", "/api/v1/session", Some(&fresh), None, None).await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    assert_eq!(list(fresh).await, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn accounts_need_a_long_password_and_a_new_name(pool: PgPool) {
    assert!(auth::create_user(&pool, "alice", "short").await.is_err());
    assert!(auth::create_user(&pool, "a b", PASSWORD).await.is_err());
    auth::create_user(&pool, "alice", PASSWORD).await.unwrap();
    assert!(auth::create_user(&pool, "ALICE", PASSWORD).await.is_err());
}

// ---- cancel and approval. No worker exists, so states and gates are seeded. ----

async fn exec(pool: &PgPool, sql: &'static str) {
    sqlx::query(sql).execute(pool).await.unwrap();
}

async fn number(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

/// Submits a task and returns its path.
async fn submit(app: &Router, cookie: &str, key: &str) -> String {
    let reply = create(app, cookie, key, "Fix the bug").await;
    assert_eq!(reply.status, StatusCode::ACCEPTED);
    format!("/api/v1/tasks/{}", reply.body["task_id"].as_str().unwrap())
}

async fn cancel(app: &Router, cookie: &str, task: &str) -> Reply {
    let path = format!("{task}/cancel");
    send(app, "POST", &path, Some(cookie), None, Some(json!({}))).await
}

async fn decide(app: &Router, cookie: &str, task: &str, approval: &str, decision: &str) -> Reply {
    let path = format!("{task}/approval");
    let body = json!({"approval_id": approval, "decision": decision});
    send(app, "POST", &path, Some(cookie), None, Some(body)).await
}

async fn read(app: &Router, cookie: &str, task: &str) -> Value {
    send(app, "GET", task, Some(cookie), None, None).await.body
}

/// Pauses the task at a gate, as the worker would. Returns the approval ID.
async fn gate(pool: &PgPool, task: &str, expires_in: &str) -> String {
    let public = sqlx::types::Uuid::try_parse(task.rsplit('_').next().unwrap()).unwrap();
    let id: i64 = sqlx::query_scalar(
        "UPDATE tasks SET state = 'needs_approval', started_at = now() WHERE public_id = $1 RETURNING id",
    )
    .bind(public)
    .fetch_one(pool)
    .await
    .unwrap();
    let approval = sqlx::types::Uuid::now_v7();
    sqlx::query(
        "INSERT INTO approvals (public_id, task_id, requested_action, requested_scope, requested_by_type, expires_at) \
         VALUES ($1, $2, 'Apply patch', '\"tool:repository.write\"', 'worker', now() + $3::interval)",
    )
    .bind(approval)
    .bind(id)
    .bind(expires_in)
    .execute(pool)
    .await
    .unwrap();
    format!("appr_{}", approval.simple())
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn cancelling_an_unclaimed_task_finishes_it_at_once(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &cookie, "k1").await;

    // A bare POST is what a cross-origin form can send.
    let path = format!("{task}/cancel");
    let bare = send(&app, "POST", &path, Some(&cookie), None, None).await;
    assert_eq!(bare.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);

    let reply = cancel(&app, &cookie, &task).await;
    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
    assert_eq!(reply.body["status"], "cancelled");
    assert_eq!(reply.body["cancellation"]["confirmed"], true);
    let snapshot = read(&app, &cookie, &task).await;
    assert!(snapshot["finished_at"].is_string());
    assert_eq!(snapshot["cancellation"], reply.body["cancellation"]);
    let pending = "SELECT count(*) FROM outbox WHERE status IN ('pending', 'claimed')";
    assert_eq!(number(&pool, pending).await, 0);

    let again = cancel(&app, &cookie, &task).await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    assert_eq!(again.body["error"]["code"], "conflict_task_terminal");
    assert_eq!(again.body["error"]["meta"]["current_state"], "cancelled");
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn cancelling_a_running_task_only_records_the_request(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &cookie, "k1").await;
    exec(
        &pool,
        "UPDATE tasks SET state = 'running', started_at = now()",
    )
    .await;

    let first = cancel(&app, &cookie, &task).await;
    assert_eq!(first.status, StatusCode::ACCEPTED, "{}", first.body);
    assert_eq!(first.body["status"], "running");
    assert_eq!(first.body["cancellation"]["requested"], true);
    assert_eq!(first.body["cancellation"]["confirmed"], false);
    let again = cancel(&app, &cookie, &task).await;
    assert_eq!(again.body, first.body);
    let intents = "SELECT count(*) FROM outbox WHERE intent_type = 'cancel'";
    assert_eq!(number(&pool, intents).await, 1);
    let events =
        "SELECT count(*) FROM task_events WHERE event_type = 'task.cancellation_requested'";
    assert_eq!(number(&pool, events).await, 1);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn cancel_and_approval_respect_workspace_and_role(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let bob = signed_in(&pool, &app, "bob").await;
    let task = submit(&app, &alice, "k1").await;
    let approval = gate(&pool, &task, "1 hour").await;

    for reply in [
        cancel(&app, &bob, &task).await,
        decide(&app, &bob, &task, &approval, "approve").await,
    ] {
        assert_eq!(reply.status, StatusCode::NOT_FOUND);
    }
    exec(
        &pool,
        "INSERT INTO workspace_members (workspace_id, user_id, role) \
         SELECT t.workspace_id, u.id, 'viewer' FROM tasks t, users u WHERE u.username = 'bob'",
    )
    .await;
    for reply in [
        cancel(&app, &bob, &task).await,
        decide(&app, &bob, &task, &approval, "approve").await,
    ] {
        assert_eq!(reply.status, StatusCode::FORBIDDEN);
    }
    assert_eq!(read(&app, &alice, &task).await["status"], "needs_approval");
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn approval_resumes_once_and_cannot_be_changed(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &cookie, "k1").await;
    let approval = gate(&pool, &task, "1 hour").await;
    let snapshot = read(&app, &cookie, &task).await;
    assert_eq!(snapshot["pending_approval"]["approval_id"], approval);
    assert_eq!(
        snapshot["pending_approval"]["scope"],
        "tool:repository.write"
    );

    let (first, second) = tokio::join!(
        decide(&app, &cookie, &task, &approval, "approve"),
        decide(&app, &cookie, &task, &approval, "approve"),
    );
    for reply in [&first, &second] {
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        assert_eq!(reply.body["status"], "running");
        assert_eq!(reply.body["approval"]["decision"], "approve");
    }
    assert_eq!(first.body, second.body);
    let resumes = "SELECT count(*) FROM outbox WHERE intent_type = 'resume'";
    assert_eq!(number(&pool, resumes).await, 1);
    let granted: Value = sqlx::query_scalar::<_, sqlx::types::Json<Value>>(
        "SELECT payload FROM task_events WHERE event_type = 'approval.granted'",
    )
    .fetch_one(&pool)
    .await
    .unwrap()
    .0;
    assert_eq!(granted["approval_id"], approval);
    assert_eq!(granted["scope"], "tool:repository.write");
    assert_eq!(granted["decided_by"], first.body["approval"]["decided_by"]);
    let audited = "SELECT count(*) FROM audit_events WHERE target_type = 'approval' \
         AND payload ->> 'decision' = 'approve' AND payload ->> 'approval_id' LIKE 'appr_%'";
    assert_eq!(number(&pool, audited).await, 1);
    let reasoned = "SELECT count(*) FROM task_transitions WHERE reason = 'approval_granted'";
    assert_eq!(number(&pool, reasoned).await, 1);
    assert!(read(&app, &cookie, &task).await["pending_approval"].is_null());

    let flipped = decide(&app, &cookie, &task, &approval, "reject").await;
    assert_eq!(flipped.status, StatusCode::CONFLICT);
    assert_eq!(
        flipped.body["error"]["code"],
        "conflict_approval_not_pending"
    );
    assert_eq!(flipped.body["error"]["meta"]["current_state"], "running");
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn rejection_fails_the_task_and_replays(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &cookie, "k1").await;
    let approval = gate(&pool, &task, "1 hour").await;

    let first = decide(&app, &cookie, &task, &approval, "reject").await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(first.body["status"], "failed");
    let failed = "SELECT count(*) FROM tasks WHERE terminal_reason = 'approval_rejected'";
    assert_eq!(number(&pool, failed).await, 1);
    let again = decide(&app, &cookie, &task, &approval, "reject").await;
    assert_eq!((again.status, &again.body), (StatusCode::OK, &first.body));
    let flipped = decide(&app, &cookie, &task, &approval, "approve").await;
    assert_eq!(flipped.body["error"]["code"], "conflict_task_terminal");
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn only_the_live_gate_of_this_task_can_be_decided(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let overdue_task = submit(&app, &cookie, "k1").await;
    let overdue = gate(&pool, &overdue_task, "-1 second").await;
    let other_task = submit(&app, &cookie, "k2").await;
    let other = gate(&pool, &other_task, "1 hour").await;

    for (task, approval) in [
        (&overdue_task, overdue.as_str()),
        (&overdue_task, other.as_str()),
        (&other_task, "appr_00000000000000000000000000000000"),
    ] {
        let reply = decide(&app, &cookie, task, approval, "approve").await;
        assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.body);
        assert_eq!(reply.body["error"]["code"], "conflict_approval_not_pending");
    }
    assert!(read(&app, &cookie, &overdue_task).await["pending_approval"].is_null());
    let decided = "SELECT count(*) FROM approvals WHERE decision IS NOT NULL";
    assert_eq!(number(&pool, decided).await, 0);
    let bad = decide(&app, &cookie, &other_task, &other, "maybe").await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn cancelling_a_paused_task_withdraws_its_gate(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &cookie, "k1").await;
    let approval = gate(&pool, &task, "1 hour").await;

    assert_eq!(
        cancel(&app, &cookie, &task).await.body["status"],
        "cancelled"
    );
    let open = "SELECT count(*) FROM approvals WHERE decision IS NULL AND expired_at IS NULL";
    assert_eq!(number(&pool, open).await, 0);
    let late = decide(&app, &cookie, &task, &approval, "approve").await;
    assert_eq!(late.body["error"]["code"], "conflict_task_terminal");
}

// ---- personal access tokens ----

/// Creates a token with the session `cookie`. Returns the `Authorization` value and the token ID.
async fn token(app: &Router, cookie: &str, scope: &str) -> (String, String) {
    let body = json!({"name": "cli", "scope": scope});
    let reply = send(
        app,
        "POST",
        "/api/v1/tokens",
        Some(cookie),
        None,
        Some(body),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let bearer = format!("Bearer {}", reply.body["token"].as_str().unwrap());
    (bearer, reply.body["token_id"].as_str().unwrap().to_owned())
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_bad_bearer_is_refused_everywhere_even_beside_a_session(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let forged = format!("Bearer dfp_{}", "0".repeat(64));
    let beside = format!("{cookie}\n{forged}");
    let task = "/api/v1/tasks/task_00000000000000000000000000000000";
    let (cancel, approval) = (format!("{task}/cancel"), format!("{task}/approval"));
    let again = format!("{task}/retry");
    for credential in [
        forged.as_str(),
        "Bearer nonsense",
        "Basic YTpi",
        beside.as_str(),
    ] {
        for (method, path) in [
            ("GET", "/api/v1/tasks"),
            ("GET", task),
            ("POST", "/api/v1/tasks"),
            ("POST", cancel.as_str()),
            ("POST", approval.as_str()),
            ("POST", again.as_str()),
            ("DELETE", "/api/v1/session"),
            ("GET", "/api/v1/tokens"),
            ("POST", "/api/v1/tokens"),
            (
                "DELETE",
                "/api/v1/tokens/token_00000000000000000000000000000000",
            ),
        ] {
            let body = (method == "POST").then(|| json!({"prompt": "x"}));
            let reply = send(&app, method, path, Some(credential), Some("k"), body).await;
            assert_eq!(
                reply.status,
                StatusCode::UNAUTHORIZED,
                "{credential} {method} {path}"
            );
            assert_eq!(reply.body["error"]["code"], "unauthenticated");
            assert_eq!(
                reply.headers[header::WWW_AUTHENTICATE],
                "Bearer",
                "{credential} {method} {path}"
            );
        }
    }
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_token_is_shown_once_and_stored_as_a_hash(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let too_long = "x".repeat(101);
    for body in [
        json!({"name": "cli", "scope": "read", "expires_in_days": 0}),
        json!({"name": "cli", "scope": "read", "expires_in_days": 91}),
        json!({"name": "cli", "scope": "admin"}),
        json!({"name": "", "scope": "read"}),
        json!({"name": too_long, "scope": "read"}),
        json!({"scope": "read"}),
    ] {
        let reply = send(
            &app,
            "POST",
            "/api/v1/tokens",
            Some(&cookie),
            None,
            Some(body),
        )
        .await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.body);
    }

    let body = json!({"name": "laptop", "scope": "write"});
    let reply = send(
        &app,
        "POST",
        "/api/v1/tokens",
        Some(&cookie),
        None,
        Some(body),
    )
    .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    assert_eq!(reply.headers[header::CACHE_CONTROL], "no-store");
    let secret = reply.body["token"].as_str().unwrap();
    let hex = secret.strip_prefix("dfp_").unwrap();
    assert!(hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
    let id = reply.body["token_id"].as_str().unwrap();
    assert!(id.starts_with("token_") && id.len() == 38);
    assert_eq!(
        (&reply.body["name"], &reply.body["scope"]),
        (&json!("laptop"), &json!("write"))
    );
    let days =
        "SELECT extract(day FROM expires_at - created_at)::bigint FROM personal_access_tokens";
    assert_eq!(number(&pool, days).await, 30);
    let plain = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM personal_access_tokens t WHERE t::text LIKE '%' || $1 || '%'",
    )
    .bind(hex)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(plain, 0);
    let audited = "SELECT count(*) FROM audit_events WHERE action = 'token.created'";
    assert_eq!(number(&pool, audited).await, 1);

    let list = send(&app, "GET", "/api/v1/tokens", Some(&cookie), None, None).await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.body["items"][0]["token_id"], id);
    assert!(!list.body.to_string().contains(hex));
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn tokens_act_within_their_scope_and_the_users_role(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let (reader, _) = token(&app, &cookie, "read").await;
    let (writer, _) = token(&app, &cookie, "write").await;

    let task = submit(&app, &writer, "k1").await;
    assert_eq!(read(&app, &reader, &task).await["status"], "queued");
    let list = send(&app, "GET", "/api/v1/tasks", Some(&reader), None, None).await;
    assert_eq!(list.status, StatusCode::OK);
    let head = send(&app, "HEAD", "/api/v1/tasks", Some(&reader), None, None).await;
    assert_eq!(head.status, StatusCode::OK);
    for reply in [
        create(&app, &reader, "k2", "x").await,
        cancel(&app, &reader, &task).await,
    ] {
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{}", reply.body);
    }
    let approval = gate(&pool, &task, "1 hour").await;
    let reply = decide(&app, &reader, &task, &approval, "approve").await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    let reply = decide(&app, &writer, &task, &approval, "approve").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let reply = cancel(&app, &writer, &task).await;
    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);

    // No token manages tokens, so none can outlive 90 days; no token ends the session.
    for bearer in [&reader, &writer] {
        let body = Some(json!({"name": "again", "scope": "write"}));
        for (method, path, body) in [
            ("POST", "/api/v1/tokens", body),
            ("GET", "/api/v1/tokens", None),
            ("DELETE", "/api/v1/session", None),
        ] {
            let reply = send(&app, method, path, Some(bearer), None, body).await;
            assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
        }
    }

    exec(&pool, "UPDATE workspace_members SET role = 'viewer'").await;
    let reply = create(&app, &writer, "k3", "x").await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn tokens_end_by_expiry_revocation_and_a_disabled_user(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let bob = signed_in(&pool, &app, "bob").await;
    let works = |bearer: String| {
        let app = app.clone();
        async move {
            send(&app, "GET", "/api/v1/tasks", Some(&bearer), None, None)
                .await
                .status
        }
    };

    let (expired, _) = token(&app, &alice, "read").await;
    assert_eq!(works(expired.clone()).await, StatusCode::OK);
    let used = "SELECT count(*) FROM personal_access_tokens WHERE last_used_at IS NOT NULL";
    assert_eq!(number(&pool, used).await, 1);
    exec(
        &pool,
        "UPDATE personal_access_tokens SET created_at = now() - interval '2 days', \
         expires_at = now() - interval '1 second'",
    )
    .await;
    assert_eq!(works(expired).await, StatusCode::UNAUTHORIZED);

    let (revoked, revoked_id) = token(&app, &alice, "write").await;
    let path = format!("/api/v1/tokens/{revoked_id}");
    let foreign = send(&app, "DELETE", &path, Some(&bob), None, None).await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    let (other, _) = token(&app, &alice, "write").await;
    let sideways = send(&app, "DELETE", &path, Some(&other), None, None).await;
    assert_eq!(sideways.status, StatusCode::FORBIDDEN);
    assert_eq!(works(revoked.clone()).await, StatusCode::OK);
    let gone = send(&app, "DELETE", &path, Some(&alice), None, None).await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    assert_eq!(works(revoked).await, StatusCode::UNAUTHORIZED);

    // A CLI revokes itself, whatever its scope.
    let (own, own_id) = token(&app, &alice, "read").await;
    let path = format!("/api/v1/tokens/{own_id}");
    let out = send(&app, "DELETE", &path, Some(&own), None, None).await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    assert_eq!(works(own).await, StatusCode::UNAUTHORIZED);
    let audited = "SELECT count(*) FROM audit_events WHERE action = 'token.revoked'";
    assert_eq!(number(&pool, audited).await, 2);

    exec(
        &pool,
        "UPDATE users SET is_active = false WHERE username = 'alice'",
    )
    .await;
    assert_eq!(works(other).await, StatusCode::UNAUTHORIZED);
}

// ---- the event stream ----

/// An open `text/event-stream` body. Every read has a deadline, so a stuck stream fails the test.
struct Events {
    body: Body,
    buffer: String,
}

/// One event: its `id` line, if any, its `event` name and its `data` JSON.
type Event = (Option<i64>, String, Value);

impl Events {
    /// The next event, skipping heartbeats; `None` once the server ends the stream.
    async fn next(&mut self) -> Option<Event> {
        loop {
            if let Some(end) = self.buffer.find("\n\n") {
                let block: String = self.buffer.drain(..end + 2).collect();
                let (mut id, mut name, mut data) = (None, String::new(), Value::Null);
                for line in block.lines() {
                    let Some((field, value)) = line.split_once(':') else {
                        continue;
                    };
                    let value = value.strip_prefix(' ').unwrap_or(value);
                    match field {
                        "id" => id = Some(value.parse().unwrap()),
                        "event" => name = value.to_owned(),
                        "data" => data = serde_json::from_str(value).unwrap(),
                        _ => {}
                    }
                }
                if !name.is_empty() {
                    return Some((id, name, data));
                }
                continue;
            }
            let frame = tokio::time::timeout(std::time::Duration::from_secs(10), self.body.frame())
                .await
                .expect("no event within 10 s")?
                .unwrap();
            if let Ok(bytes) = frame.into_data() {
                self.buffer.push_str(std::str::from_utf8(&bytes).unwrap());
            }
        }
    }

    async fn all(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Some(event) = self.next().await {
            events.push(event);
        }
        events
    }
}

/// Opens `{task}/events` (`task?query` puts the query on that URL) and checks that the first
/// event is a `task.snapshot` equal to `GET {task}`. An error reply is returned as `Err`.
async fn stream(
    app: &Router,
    credential: &str,
    task: &str,
    last: Option<&str>,
) -> Result<(axum::http::HeaderMap, Events), Reply> {
    let name = if credential.starts_with("Bearer ") {
        header::AUTHORIZATION
    } else {
        header::COOKIE
    };
    let (task, query) = task.split_once('?').unwrap_or((task, ""));
    let path = format!(
        "{task}/events{}{query}",
        if query.is_empty() { "" } else { "?" }
    );
    let mut request = Request::get(path).header(name, credential);
    if let Some(last) = last {
        request = request.header("last-event-id", last);
    }
    let response = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        app.clone().oneshot(request.body(Body::empty()).unwrap()),
    )
    .await
    .expect("no reply within 10 s")
    .unwrap();
    let (parts, body) = response.into_parts();
    if parts.status != StatusCode::OK {
        let bytes = body.collect().await.unwrap().to_bytes();
        return Err(Reply {
            status: parts.status,
            headers: parts.headers,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        });
    }
    let mut events = Events {
        body,
        buffer: String::new(),
    };
    let (id, name, snapshot) = events.next().await.expect("no task.snapshot");
    assert_eq!((id, name.as_str()), (None, "task.snapshot"));
    assert!(snapshot.get("seq").is_none() && snapshot.get("event_id").is_none());
    assert_eq!(snapshot["event"], "task.snapshot");
    let got = read(app, credential, task).await;
    for (field, value) in got.as_object().unwrap() {
        assert_eq!(&snapshot[field], value, "{field}");
    }
    Ok((parts.headers, events))
}

fn ids(events: &[Event]) -> Vec<i64> {
    events.iter().map(|(id, _, _)| id.unwrap()).collect()
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_finished_task_replays_in_order_then_the_stream_closes(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &cookie, "k1").await;
    assert_eq!(
        cancel(&app, &cookie, &task).await.status,
        StatusCode::ACCEPTED
    );
    let task_id = task.rsplit('/').next().unwrap();

    let (headers, mut events) = stream(&app, &cookie, &task, None).await.ok().unwrap();
    assert_eq!(headers[header::CONTENT_TYPE], "text/event-stream");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    let events = events.all().await;
    assert_eq!(ids(&events), [1, 2, 3, 4]);
    let names: Vec<&str> = events.iter().map(|(_, name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "task.status_changed",
            "task.cancellation_requested",
            "task.status_changed",
            "task.cancelled"
        ]
    );
    for (id, name, data) in &events {
        assert_eq!(data["schema_version"], 1);
        assert_eq!(data["event"], name.as_str());
        assert_eq!(data["task_id"], task_id);
        assert_eq!(data["event_id"], id.unwrap());
        assert_eq!(data["seq"], id.unwrap());
        assert!(data["occurred_at"].as_str().unwrap().ends_with('Z'));
    }
    assert_eq!(events[0].2["to_status"], "queued");
    assert!(
        events[0].2["actor"]
            .as_str()
            .unwrap()
            .starts_with("principal_")
    );
    assert_eq!(events[2].2["from_status"], "queued");
    assert_eq!(events[2].2["to_status"], "cancelled");
    assert!(events[3].2["confirmed_at"].is_string());

    let (_, mut resumed) = stream(&app, &cookie, &task, Some("2")).await.ok().unwrap();
    assert_eq!(ids(&resumed.all().await), [3, 4]);
    let (_, mut done) = stream(&app, &cookie, &task, Some("4")).await.ok().unwrap();
    assert!(done.all().await.is_empty());
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_bad_last_event_id_asks_for_a_snapshot(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &cookie, "k1").await;
    cancel(&app, &cookie, &task).await;

    for bad in ["abc", "-1", "5", "1.5", ""] {
        let (_, mut events) = stream(&app, &cookie, &task, Some(bad)).await.ok().unwrap();
        let events = events.all().await;
        assert_eq!(events.len(), 1, "{bad}");
        let (id, name, data) = &events[0];
        assert_eq!((id, name.as_str()), (&None, "snapshot_required"), "{bad}");
        assert!(data["reason"].is_string());
        assert!(data.get("seq").is_none());
    }
}

/// Pruning takes all of a task's events at once, so a resume never skips a gap silently.
#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_pruned_last_event_id_asks_for_a_snapshot(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &cookie, "k1").await;
    cancel(&app, &cookie, &task).await;
    exec(
        &pool,
        "UPDATE tasks SET finished_at = now() - interval '100 days'",
    )
    .await;
    let windows = devflow_api::retention::Windows::default();
    devflow_api::retention::prune(&pool, &windows, true, 100)
        .await
        .unwrap();
    assert_eq!(count(&pool, "task_events").await, 0);

    let (_, mut events) = stream(&app, &cookie, &task, Some("2")).await.ok().unwrap();
    let events = events.all().await;
    assert_eq!(events.len(), 1);
    assert_eq!(
        (&events[0].0, events[0].1.as_str()),
        (&None, "snapshot_required")
    );
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn the_query_resumes_too_but_the_header_wins(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &cookie, "k1").await;
    cancel(&app, &cookie, &task).await;

    let resume = format!("{task}?last_event_id=2");
    let (_, mut events) = stream(&app, &cookie, &resume, None).await.ok().unwrap();
    assert_eq!(ids(&events.all().await), [3, 4]);

    let bad = format!("{task}?last_event_id=abc");
    let (_, mut events) = stream(&app, &cookie, &bad, None).await.ok().unwrap();
    let events = events.all().await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].1, "snapshot_required");

    let (_, mut events) = stream(&app, &cookie, &bad, Some("2")).await.ok().unwrap();
    assert_eq!(ids(&events.all().await), [3, 4]);
    let (_, mut events) = stream(&app, &cookie, &resume, Some("abc"))
        .await
        .ok()
        .unwrap();
    assert_eq!(events.all().await[0].1, "snapshot_required");
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn an_open_stream_shows_a_cancel_and_then_closes(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &cookie, "k1").await;

    let (_, mut events) = stream(&app, &cookie, &task, None).await.ok().unwrap();
    assert_eq!(events.next().await.unwrap().0, Some(1));
    assert_eq!(
        cancel(&app, &cookie, &task).await.status,
        StatusCode::ACCEPTED
    );
    let rest = events.all().await;
    assert_eq!(ids(&rest), [2, 3, 4]);
    assert_eq!(rest[1].2["to_status"], "cancelled");
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn only_a_member_may_stream_and_a_read_token_may(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let bob = signed_in(&pool, &app, "bob").await;
    let task = submit(&app, &alice, "k1").await;

    let foreign = stream(&app, &bob, &task, None).await.err().unwrap();
    let missing = format!("/api/v1/tasks/task_{}", "0".repeat(32));
    let missing = stream(&app, &alice, &missing, None).await.err().unwrap();
    let malformed = stream(&app, &alice, "/api/v1/tasks/nope", None)
        .await
        .err()
        .unwrap();
    for reply in [foreign, missing, malformed] {
        assert_eq!(reply.status, StatusCode::NOT_FOUND);
        assert_eq!(reply.body["error"]["code"], "not_found");
    }

    let (read, _) = token(&app, &alice, "read").await;
    let (_, mut events) = stream(&app, &read, &task, None).await.ok().unwrap();
    assert_eq!(events.next().await.unwrap().0, Some(1));
}

/// Opens a stream, reads the first event, runs `end`, and expects a stream error then a close.
async fn ends_with(
    app: &Router,
    credential: &str,
    task: &str,
    code: &str,
    end: impl AsyncFnOnce(),
) {
    let (_, mut events) = stream(app, credential, task, None).await.ok().unwrap();
    assert_eq!(events.next().await.unwrap().0, Some(1));
    end().await;
    let rest = events.all().await;
    assert_eq!(rest.len(), 1, "{rest:?}");
    let (id, name, data) = &rest[0];
    assert_eq!((id, name.as_str()), (&None, "task.stream_error"));
    assert_eq!(data["code"], code);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_stream_ends_when_its_grant_does(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &alice, "k1").await;

    let session = login(&app, "alice", PASSWORD).await;
    let other = session.headers[header::SET_COOKIE].to_str().unwrap();
    let other = other.split(';').next().unwrap().to_owned();
    ends_with(&app, &other, &task, "unauthenticated", async || {
        let out = send(&app, "DELETE", "/api/v1/session", Some(&other), None, None).await;
        assert_eq!(out.status, StatusCode::NO_CONTENT);
    })
    .await;

    let (bearer, token_id) = token(&app, &alice, "read").await;
    ends_with(&app, &bearer, &task, "unauthenticated", async || {
        let path = format!("/api/v1/tokens/{token_id}");
        let out = send(&app, "DELETE", &path, Some(&alice), None, None).await;
        assert_eq!(out.status, StatusCode::NO_CONTENT);
    })
    .await;

    ends_with(&app, &alice, &task, "not_found", async || {
        exec(&pool, "DELETE FROM workspace_members").await;
    })
    .await;
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn open_streams_are_capped_and_a_dropped_one_frees_its_slot(pool: PgPool) {
    use devflow_api::events::{STREAM_LIMIT, USER_STREAM_LIMIT};
    let app = http::router(as_api(&pool));
    let mut users = Vec::new();
    for n in 0..STREAM_LIMIT / USER_STREAM_LIMIT {
        let cookie = signed_in(&pool, &app, &format!("user{n}")).await;
        let task = submit(&app, &cookie, "k1").await;
        users.push((cookie, task));
    }
    let refused = |reply: Reply| {
        assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(reply.body["error"]["code"], "service_unavailable");
        assert_eq!(reply.body["error"]["retryable"], true);
    };

    // One user at their cap does not block another.
    let (alice, alice_task) = &users[0];
    let mut open = Vec::new();
    for _ in 0..USER_STREAM_LIMIT {
        open.push(stream(&app, alice, alice_task, None).await.ok().unwrap());
    }
    refused(stream(&app, alice, alice_task, None).await.err().unwrap());
    let (bob, bob_task) = &users[1];
    let (_, mut events) = stream(&app, bob, bob_task, None).await.ok().unwrap();
    assert_eq!(events.next().await.unwrap().0, Some(1));
    drop(events);
    open.pop();
    let (_, mut events) = stream(&app, alice, alice_task, None).await.ok().unwrap();
    assert_eq!(events.next().await.unwrap().0, Some(1));
    open.push((Default::default(), events));

    // Every user at their cap fills the process.
    for (cookie, task) in &users[1..] {
        for _ in 0..USER_STREAM_LIMIT {
            open.push(stream(&app, cookie, task, None).await.ok().unwrap());
        }
    }
    let late = signed_in(&pool, &app, "late").await;
    let late_task = submit(&app, &late, "k1").await;
    refused(stream(&app, &late, &late_task, None).await.err().unwrap());
    open.pop();
    let (_, mut events) = stream(&app, &late, &late_task, None).await.ok().unwrap();
    assert_eq!(events.next().await.unwrap().0, Some(1));
}

/// A paused task has an open attempt; ending it in the API must close that attempt.
#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn ending_a_paused_task_closes_its_attempt(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    for (key, reject) in [("k1", true), ("k2", false)] {
        let task = submit(&app, &cookie, key).await;
        let approval = gate(&pool, &task, "1 hour").await;
        exec(
            &pool,
            "WITH a AS (INSERT INTO task_attempts (task_id, attempt_number) \
                 SELECT id, 1 FROM tasks WHERE state = 'needs_approval' RETURNING id, task_id) \
             UPDATE tasks SET current_attempt_id = a.id FROM a WHERE tasks.id = a.task_id",
        )
        .await;
        let reply = if reject {
            decide(&app, &cookie, &task, &approval, "reject").await
        } else {
            cancel(&app, &cookie, &task).await
        };
        assert!(reply.status.is_success(), "{}", reply.body);
    }
    let closed = "SELECT count(*) FROM task_attempts WHERE ended_at IS NOT NULL \
                  AND outcome IN ('failed', 'cancelled')";
    assert_eq!(number(&pool, closed).await, 2);
    let linked = "SELECT count(*) FROM task_transitions \
                  WHERE to_state IN ('failed', 'cancelled') AND attempt_id IS NOT NULL";
    assert_eq!(number(&pool, linked).await, 2);
}

// ---- retry ----

async fn retry(app: &Router, credential: &str, task: &str, key: Option<&str>) -> Reply {
    let path = format!("{task}/retry");
    send(app, "POST", &path, Some(credential), key, Some(json!({}))).await
}

/// Submits a task and fails it by rejecting its gate. Returns its path.
async fn failed(pool: &PgPool, app: &Router, cookie: &str, key: &str) -> String {
    let task = submit(app, cookie, key).await;
    let approval = gate(pool, &task, "1 hour").await;
    let reply = decide(app, cookie, &task, &approval, "reject").await;
    assert_eq!(reply.body["status"], "failed", "{}", reply.body);
    task
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn retrying_a_failed_task_queues_a_new_linked_task(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = failed(&pool, &app, &cookie, "k1").await;
    let source = task.rsplit('/').next().unwrap();
    let before = read(&app, &cookie, &task).await;
    assert!(before["retry_of"].is_null());

    let reply = retry(&app, &cookie, &task, Some("r1")).await;
    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
    assert_eq!(reply.body["status"], "queued");
    assert_eq!(reply.body["retry_of"], source);
    let id = reply.body["task_id"].as_str().unwrap();
    assert_ne!(id, source);

    let new = format!("/api/v1/tasks/{id}");
    let snapshot = read(&app, &cookie, &new).await;
    assert_eq!(snapshot["retry_of"], source);
    assert_eq!(snapshot["attempt"], 0);
    assert!(snapshot["pending_approval"].is_null());
    assert_eq!(read(&app, &cookie, &task).await, before);
    let copied = "SELECT count(*) FROM tasks n JOIN tasks s ON s.id = n.retry_of \
                  WHERE n.description = s.description AND n.workspace_id = s.workspace_id";
    assert_eq!(number(&pool, copied).await, 1);
    let queued = "SELECT count(*) FROM outbox o JOIN tasks t ON t.id = o.task_id \
                  WHERE t.retry_of IS NOT NULL AND o.intent_type = 'dispatch' AND o.status = 'pending'";
    assert_eq!(number(&pool, queued).await, 1);
    let first = "SELECT count(*) FROM task_events e JOIN tasks t ON t.id = e.task_id \
                 WHERE t.retry_of IS NOT NULL AND e.seq = 1 AND e.to_state = 'queued'";
    assert_eq!(number(&pool, first).await, 1);
    let audited = "SELECT count(*) FROM audit_events WHERE action = 'task.retried'";
    assert_eq!(number(&pool, audited).await, 1);

    let again = retry(&app, &cookie, &task, Some("r1")).await;
    assert_eq!(again.body["task_id"], id);
    assert_eq!(again.headers["idempotent-replay"], "true");
    assert_eq!(count(&pool, "tasks").await, 2);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_retry_key_is_bound_to_its_source(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let first = failed(&pool, &app, &cookie, "k1").await;
    let second = failed(&pool, &app, &cookie, "k2").await;

    let missing = retry(&app, &cookie, &first, None).await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);
    let reply = retry(&app, &cookie, &first, Some("r1")).await;
    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
    for reused in [
        retry(&app, &cookie, &second, Some("r1")).await,
        retry(&app, &cookie, &first, Some("k1")).await,
        create(&app, &cookie, "r1", "Fix the bug").await,
    ] {
        assert_eq!(reused.status, StatusCode::CONFLICT, "{}", reused.body);
        assert_eq!(
            reused.body["error"]["code"],
            "conflict_idempotency_key_reuse"
        );
    }
    assert_eq!(count(&pool, "tasks").await, 3);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn only_a_failed_task_of_ones_own_workspace_can_be_retried(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let bob = signed_in(&pool, &app, "bob").await;

    let queued = submit(&app, &alice, "k1").await;
    let cancelled = submit(&app, &alice, "k2").await;
    cancel(&app, &alice, &cancelled).await;
    for (task, state) in [(&queued, "queued"), (&cancelled, "cancelled")] {
        let reply = retry(&app, &alice, task, Some("r1")).await;
        assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.body);
        assert_eq!(reply.body["error"]["code"], "conflict_invalid_transition");
        assert_eq!(reply.body["error"]["meta"]["current_state"], state);
    }

    let task = failed(&pool, &app, &alice, "k3").await;
    let foreign = retry(&app, &bob, &task, Some("r2")).await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    let (reader, _) = token(&app, &alice, "read").await;
    let reply = retry(&app, &reader, &task, Some("r3")).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    exec(&pool, "UPDATE workspace_members SET role = 'viewer'").await;
    let reply = retry(&app, &alice, &task, Some("r4")).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(count(&pool, "tasks").await, 3);
}

// ---- task result ----

/// Completes a queued task and records its `task.completed` event, as the worker would.
async fn completed(pool: &PgPool, task: &str, payload: Value) {
    let id = uuid::Uuid::parse_str(task.rsplit_once('_').unwrap().1).unwrap();
    sqlx::query(
        "UPDATE tasks SET state = 'completed', terminal_reason = 'completed_verified', \
         finished_at = now() WHERE public_id = $1",
    )
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO task_events (task_id, seq, event_type, actor, payload) \
         SELECT id, 2, 'task.completed', 'worker', $2 FROM tasks WHERE public_id = $1",
    )
    .bind(id)
    .bind(payload)
    .execute(pool)
    .await
    .unwrap();
}

fn outcome() -> Value {
    json!({
        "result_summary": "<script>alert(1)</script>",
        "verification_status": "passed",
        "truncated": true,
        "internal": "not for clients",
    })
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_completed_task_returns_only_its_summary_and_verification(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &alice, "k1").await;
    assert_eq!(read(&app, &alice, &task).await["result"], Value::Null);
    completed(&pool, &task, outcome()).await;

    let expected = json!({
        "summary": "<script>alert(1)</script>",
        "truncated": true,
        "verification": {"status": "passed"},
    });
    let got = send(&app, "GET", &task, Some(&alice), None, None).await;
    assert_eq!(got.body["result"], expected);
    assert_eq!(got.headers[header::CACHE_CONTROL], "no-store");
    let (reader, _) = token(&app, &alice, "read").await;
    assert_eq!(read(&app, &reader, &task).await["result"], expected);
    // `stream` asserts that the `task.snapshot` it opens with matches `GET`, `result` included.
    assert!(stream(&app, &alice, &task, None).await.is_ok());
    let list = send(&app, "GET", "/api/v1/tasks", Some(&alice), None, None).await;
    // The list carries the verdict only, never the summary.
    assert_eq!(
        list.body["items"][0]["result"],
        json!({"verification": {"status": "passed"}})
    );

    exec(&pool, "UPDATE workspace_members SET role = 'viewer'").await;
    assert_eq!(read(&app, &alice, &task).await["result"], expected);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_result_is_hidden_from_everyone_who_cannot_read_the_task(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let bob = signed_in(&pool, &app, "bob").await;
    let task = submit(&app, &alice, "k1").await;
    completed(&pool, &task, outcome()).await;
    let (reader, token_id) = token(&app, &alice, "read").await;
    let revoke = format!("/api/v1/tokens/{token_id}");
    send(&app, "DELETE", &revoke, Some(&alice), None, None).await;

    let denied = [
        (None, StatusCode::UNAUTHORIZED),
        (Some(reader.as_str()), StatusCode::UNAUTHORIZED),
        (Some(bob.as_str()), StatusCode::NOT_FOUND),
    ];
    for (credential, status) in denied {
        let reply = send(&app, "GET", &task, credential, None, None).await;
        assert_eq!(reply.status, status, "{}", reply.body);
        assert!(!reply.body.to_string().contains("script"), "{}", reply.body);
    }
    exec(&pool, "DELETE FROM workspace_members").await;
    let reply = send(&app, "GET", &task, Some(&alice), None, None).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_result_needs_a_completed_task_and_a_well_formed_event(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    for (key, payload) in [
        (
            "k1",
            json!({"result_summary": {"secret": 1}, "verification_status": "passed"}),
        ),
        (
            "k2",
            json!({"result_summary": "x", "verification_status": "definitely"}),
        ),
    ] {
        let task = submit(&app, &alice, key).await;
        completed(&pool, &task, payload).await;
        assert_eq!(
            read(&app, &alice, &task).await["result"],
            Value::Null,
            "{key}"
        );
    }

    // A cancelled task is not completed, even beside a stray completion event.
    let task = submit(&app, &alice, "k3").await;
    cancel(&app, &alice, &task).await;
    exec(
        &pool,
        "INSERT INTO task_events (task_id, seq, event_type, actor, payload) \
         SELECT id, 9, 'task.completed', 'worker', \
         '{\"result_summary\": \"x\", \"verification_status\": \"passed\"}' \
         FROM tasks WHERE state = 'cancelled'",
    )
    .await;
    assert_eq!(read(&app, &alice, &task).await["result"], Value::Null);

    let task = submit(&app, &alice, "k4").await;
    completed(&pool, &task, outcome()).await;
    assert_ne!(read(&app, &alice, &task).await["result"], Value::Null);
    exec(&pool, "DELETE FROM task_events").await; // as `prune` does
    assert_eq!(read(&app, &alice, &task).await["result"], Value::Null);
}

// ---- the submitter's check ----

async fn create_checked(app: &Router, cookie: &str, key: &str, check: &str) -> Reply {
    let body = json!({"prompt": "Fix the bug", "check": check});
    send(
        app,
        "POST",
        "/api/v1/tasks",
        Some(cookie),
        Some(key),
        Some(body),
    )
    .await
}

fn path(reply: &Reply) -> String {
    format!("/api/v1/tasks/{}", reply.body["task_id"].as_str().unwrap())
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_check_is_stored_and_shown_with_the_task(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let plain = submit(&app, &alice, "k1").await;
    let body = read(&app, &alice, &plain).await;
    assert_eq!(
        (&body["check"], &body["check_output"]),
        (&Value::Null, &Value::Null)
    );

    let reply = create_checked(&app, &alice, "k2", "assert answer\n").await;
    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
    let task = path(&reply);
    exec(
        &pool,
        "UPDATE tasks SET check_output = 'boom' WHERE check_script IS NOT NULL",
    )
    .await;
    let body = read(&app, &alice, &task).await;
    assert_eq!(body["check"], "assert answer\n");
    assert_eq!(body["check_output"], "boom");

    // A viewer who cannot read the prompt cannot read the check or its output either.
    let bob = signed_in(&pool, &app, "bob").await;
    exec(
        &pool,
        "INSERT INTO workspace_members (workspace_id, user_id, role) \
         SELECT t.workspace_id, u.id, 'viewer' FROM tasks t, users u \
         WHERE u.username = 'bob' LIMIT 1",
    )
    .await;
    let body = read(&app, &bob, &task).await;
    assert_eq!(body["prompt"], Value::Null);
    assert_eq!(
        (&body["check"], &body["check_output"]),
        (&Value::Null, &Value::Null)
    );
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_bad_check_is_refused_and_stores_nothing(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    // The limit is in bytes: 8193 two-byte characters are over it.
    for check in ["", "  \n", "a\u{0}b", &"é".repeat(8193)] {
        let reply = create_checked(&app, &alice, "k1", check).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.body);
    }
    assert_eq!(count(&pool, "tasks").await, 0);
    let reply = create_checked(&app, &alice, "k1", &"x".repeat(16_384)).await;
    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn the_check_is_part_of_what_a_key_stands_for_and_a_retry_keeps_it(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let first = create_checked(&app, &alice, "k1", "assert 1").await;
    let again = create_checked(&app, &alice, "k1", "assert 1").await;
    assert_eq!(first.body["task_id"], again.body["task_id"]);
    for reply in [
        create_checked(&app, &alice, "k1", "assert 2").await,
        create(&app, &alice, "k1", "Fix the bug").await,
    ] {
        assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.body);
    }

    let task = path(&first);
    let approval = gate(&pool, &task, "1 hour").await;
    decide(&app, &alice, &task, &approval, "reject").await;
    let reply = retry(&app, &alice, &task, Some("r1")).await;
    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
    assert_eq!(read(&app, &alice, &path(&reply)).await["check"], "assert 1");
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn an_unchecked_result_says_so(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &alice, "k1").await;
    completed(
        &pool,
        &task,
        json!({"result_summary": "x", "verification_status": "not_run"}),
    )
    .await;
    assert_eq!(
        read(&app, &alice, &task).await["result"]["verification"],
        json!({"status": "not_run"})
    );
    let list = send(&app, "GET", "/api/v1/tasks", Some(&alice), None, None).await;
    assert_eq!(
        list.body["items"][0]["result"],
        json!({"verification": {"status": "not_run"}})
    );
}

// ---- limits ----

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_user_can_submit_only_so_many_tasks_a_minute(pool: PgPool) {
    let limits = http::Limits {
        submit_per_minute: 2,
        ..Default::default()
    };
    let app = http::router_with(pool.clone(), limits);
    let alice = signed_in(&pool, &app, "alice").await;
    let bob = signed_in(&pool, &app, "bob").await;
    for key in ["k1", "k2"] {
        assert_eq!(
            create(&app, &alice, key, "x").await.status,
            StatusCode::ACCEPTED
        );
    }

    let refused = create(&app, &alice, "k3", "x").await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.body["error"]["code"], "rate_limited");
    assert_eq!(refused.headers[header::RETRY_AFTER], "60");
    assert_eq!(count(&pool, "tasks").await, 2);
    // A replay makes nothing, so it is not limited; nor is another user.
    assert_eq!(
        create(&app, &alice, "k1", "x").await.status,
        StatusCode::ACCEPTED
    );
    assert_eq!(
        create(&app, &bob, "k1", "x").await.status,
        StatusCode::ACCEPTED
    );
    exec(
        &pool,
        "UPDATE tasks SET created_at = created_at - interval '2 minutes'",
    )
    .await;
    assert_eq!(
        create(&app, &alice, "k3", "x").await.status,
        StatusCode::ACCEPTED
    );
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_stream_ends_at_the_end_of_its_lifetime(pool: PgPool) {
    let limits = http::Limits {
        stream_lifetime: std::time::Duration::from_secs(1),
        ..Default::default()
    };
    let app = http::router_with(pool.clone(), limits);
    let alice = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &alice, "k1").await;

    let (_, mut events) = stream(&app, &alice, &task, None).await.ok().unwrap();
    let mut last = None;
    let wait = std::time::Duration::from_secs(10);
    while let Some(event) = tokio::time::timeout(wait, events.next())
        .await
        .expect("the stream outlived its lifetime")
    {
        last = Some(event);
    }
    let (id, name, data) = last.unwrap();
    assert_eq!((id, name.as_str()), (None, "task.stream_error"));
    assert_eq!(data["code"], "stream_expired");
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_task_keeps_at_most_1000_events_but_can_still_finish(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    submit(&app, &alice, "k1").await;
    let insert = |seq: i64, kind: &'static str| {
        sqlx::query(
            "INSERT INTO task_events (task_id, seq, event_type, actor) \
             SELECT id, $1, $2, 'worker' FROM tasks",
        )
        .bind(seq)
        .bind(kind)
        .execute(&pool)
    };
    assert!(insert(1000, "approval.requested").await.is_ok());
    assert!(insert(1001, "approval.requested").await.is_err());
    assert!(insert(1002, "task.failed").await.is_ok());
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn reads_say_what_the_task_is_and_why_it_ended(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "ada").await;
    let long = "é".repeat(300);
    let id = create(&app, &cookie, "k", &long).await.body["task_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let url = format!("/api/v1/tasks/{id}");

    let list = send(&app, "GET", "/api/v1/tasks", Some(&cookie), None, None).await;
    assert_eq!(list.headers[header::CACHE_CONTROL], "no-store");
    // Cut by characters, never in the middle of one.
    assert_eq!(list.body["items"][0]["prompt_preview"], "é".repeat(200));
    assert!(list.body["items"][0].get("prompt").is_none());

    let task = send(&app, "GET", &url, Some(&cookie), None, None)
        .await
        .body;
    assert_eq!(task["prompt"], long);
    assert_eq!(task["terminal_reason"], json!(null));

    let cancel = send(
        &app,
        "POST",
        &format!("{url}/cancel"),
        Some(&cookie),
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(cancel.status, StatusCode::ACCEPTED);
    let task = send(&app, "GET", &url, Some(&cookie), None, None)
        .await
        .body;
    assert_eq!(task["terminal_reason"], "cancelled_by_request");
}

#[sqlx::test(migrator = "devflow_api::db::MIGRATOR")]
#[ignore = "requires PostgreSQL"]
async fn the_list_says_whether_a_completed_task_passed_its_checks(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "ada").await;
    let failed = submit(&app, &cookie, "k1").await;
    submit(&app, &cookie, "k2").await;
    completed(
        &pool,
        &failed,
        json!({"result_summary": "s", "verification_status": "failed"}),
    )
    .await;
    let list = send(&app, "GET", "/api/v1/tasks", Some(&cookie), None, None)
        .await
        .body;
    assert_eq!(list["items"][0]["result"], Value::Null);
    assert_eq!(
        list["items"][1]["result"],
        json!({"verification": {"status": "failed"}})
    );
}

#[sqlx::test(migrator = "devflow_api::db::MIGRATOR")]
#[ignore = "requires PostgreSQL"]
async fn a_viewer_cannot_read_what_others_asked_for(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let ada = signed_in(&pool, &app, "ada").await;
    let bob = signed_in(&pool, &app, "bob").await;
    let task = submit(&app, &ada, "k1").await;
    exec(
        &pool,
        "INSERT INTO workspace_members (workspace_id, user_id, role) \
         SELECT t.workspace_id, u.id, 'member' FROM tasks t, users u WHERE u.username = 'bob'",
    )
    .await;
    let prompt = read(&app, &ada, &task).await["prompt"].clone();
    assert!(prompt.is_string());
    // A member works on the workspace's tasks, so sees them.
    assert_eq!(read(&app, &bob, &task).await["prompt"], prompt);

    let viewer = "UPDATE workspace_members SET role = 'viewer' \
                  WHERE user_id = (SELECT id FROM users WHERE username = 'bob') \
                  AND role = 'member'";
    exec(&pool, viewer).await;
    assert_eq!(read(&app, &bob, &task).await["prompt"], Value::Null);
    let list = send(&app, "GET", "/api/v1/tasks", Some(&bob), None, None).await;
    let shared = list.body["items"].as_array().unwrap();
    assert!(shared.iter().all(|item| item["prompt_preview"].is_null()));
    // The stream opens with the same body as `GET`.
    assert!(stream(&app, &bob, &task, None).await.is_ok());

    // What someone submitted themselves stays theirs to read.
    exec(&pool, "UPDATE workspace_members SET role = 'viewer'").await;
    assert_eq!(read(&app, &ada, &task).await["prompt"], prompt);
}

/// A browser says where a request comes from; a page elsewhere must not act with our cookie.
#[sqlx::test(migrator = "devflow_api::db::MIGRATOR")]
#[ignore = "requires PostgreSQL"]
async fn a_request_from_another_origin_changes_nothing(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "ada").await;
    let post = |path: &str, headers: &[(&str, &str)]| {
        let mut request = Request::builder()
            .method("POST")
            .uri(path)
            .header(header::HOST, "app.example")
            .header(header::COOKIE, &cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .header("idempotency-key", uuid::Uuid::new_v4().to_string());
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let body = Body::from(json!({"prompt": "x"}).to_string());
        app.clone().oneshot(request.body(body).unwrap())
    };

    for headers in [
        &[("sec-fetch-site", "cross-site")][..],
        &[("sec-fetch-site", "same-site")],
        &[("origin", "https://evil.example")],
        &[("origin", "null")],
    ] {
        let reply = post("/api/v1/tasks", headers).await.unwrap();
        assert_eq!(reply.status(), StatusCode::FORBIDDEN, "{headers:?}");
    }
    assert_eq!(count(&pool, "tasks").await, 0);
    let login = post("/api/v1/session", &[("sec-fetch-site", "cross-site")]).await;
    assert_eq!(login.unwrap().status(), StatusCode::FORBIDDEN);

    for headers in [
        &[("sec-fetch-site", "same-origin")][..],
        &[("origin", "https://app.example")],
        // The dev server forwards a different Host; the browser's own verdict wins.
        &[
            ("sec-fetch-site", "same-origin"),
            ("origin", "http://localhost:3000"),
        ],
        // Not a browser: there is no cookie to borrow.
        &[],
    ] {
        let reply = post("/api/v1/tasks", headers).await.unwrap();
        assert!(
            reply.status().is_success(),
            "{headers:?}: {}",
            reply.status()
        );
    }
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_running_task_reports_its_stage(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &cookie, "k1").await;
    assert_eq!(read(&app, &cookie, &task).await["progress"], Value::Null);
    exec(
        &pool,
        "UPDATE tasks SET state = 'running', stage = 'planning'",
    )
    .await;
    let got = read(&app, &cookie, &task).await;
    assert_eq!(got["progress"], serde_json::json!({"stage": "planning"}));

    let (_, mut events) = stream(&app, &cookie, &task, None).await.ok().unwrap();
    assert_eq!(events.next().await.unwrap().0, Some(1));
    exec(&pool, "UPDATE tasks SET stage = 'executing'").await;
    // Advisory: no id, no seq, not stored (ADR 0015).
    let (id, name, progress) = events.next().await.unwrap();
    assert_eq!((id, name.as_str()), (None, "task.progress"));
    assert_eq!(progress["stage"], "executing");
    assert!(progress.get("seq").is_none() && progress.get("event_id").is_none());

    // A finished task has no progress, whatever the column still holds.
    exec(
        &pool,
        "UPDATE tasks SET state = 'completed', finished_at = now(), terminal_reason = 'completed_verified'",
    )
    .await;
    assert_eq!(read(&app, &cookie, &task).await["progress"], Value::Null);
    assert!(events.all().await.is_empty());
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn the_request_id_is_stored_with_the_task_and_its_audit_rows(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let post = async |path: &str, id: &str, body: Value| {
        let request = Request::post(path)
            .header(header::COOKIE, &cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .header("idempotency-key", "k1")
            .header("x-request-id", id);
        let response = app
            .clone()
            .oneshot(request.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        response.into_body().collect().await.unwrap().to_bytes()
    };
    let body = serde_json::json!({"prompt": "Fix the bug"});
    let reply = post("/api/v1/tasks", "trace-submit", body).await;
    let reply: Value = serde_json::from_slice(&reply).unwrap();
    let task = reply["task_id"].as_str().unwrap();
    let path = format!("/api/v1/tasks/{task}/cancel");
    post(&path, "trace-cancel", serde_json::json!({})).await;

    let stored: String = sqlx::query_scalar("SELECT correlation_id FROM tasks")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, "trace-submit");
    let audit: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT action, correlation_id FROM audit_events ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let ids: Vec<_> = audit.iter().filter_map(|(_, id)| id.as_deref()).collect();
    assert_eq!(audit.len(), ids.len(), "{audit:?}");
    assert_eq!(ids.first(), Some(&"trace-submit"));
    assert_eq!(ids.last(), Some(&"trace-cancel"));
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn an_idle_stream_sends_a_heartbeat(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let cookie = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &cookie, "k1").await;
    let (_, mut events) = stream(&app, &cookie, &task, None).await.ok().unwrap();
    assert_eq!(events.next().await.unwrap().0, Some(1));

    // Nothing happens to a queued task, so the next bytes are the heartbeat, due after 15 s.
    let frame = tokio::time::timeout(std::time::Duration::from_secs(20), events.body.frame())
        .await
        .expect("no heartbeat within 20 s")
        .unwrap()
        .unwrap();
    assert_eq!(frame.into_data().unwrap(), ": keepalive\n\n");
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_completed_task_with_an_answer_returns_it_as_the_summary(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &alice, "k1").await;
    completed(&pool, &task, outcome()).await;
    exec(&pool, "UPDATE tasks SET answer = 'the model answer'").await;

    let got = read(&app, &alice, &task).await;
    assert_eq!(got["result"]["summary"], "the model answer");
    assert_eq!(got["result"]["truncated"], false);
    assert_eq!(got["result"]["verification"]["status"], "passed");
    exec(&pool, "UPDATE tasks SET answer_truncated = true").await;
    assert_eq!(read(&app, &alice, &task).await["result"]["truncated"], true);
    let list = send(&app, "GET", "/api/v1/tasks", Some(&alice), None, None).await;
    assert!(
        !list.body.to_string().contains("model answer"),
        "{}",
        list.body
    );
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn approval_content_is_shown_only_to_those_who_may_read_the_prompt(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let task = submit(&app, &alice, "k1").await;
    gate(&pool, &task, "1 hour").await;
    exec(&pool, "UPDATE approvals SET detail = 'the file content'").await;

    let got = read(&app, &alice, &task).await;
    assert_eq!(got["pending_approval"]["detail"], "the file content");
    let list = send(&app, "GET", "/api/v1/tasks", Some(&alice), None, None).await;
    assert!(
        !list.body.to_string().contains("file content"),
        "{}",
        list.body
    );
    // A viewer of someone else's task: no prompt, and no content of what it wants to do.
    let bob = signed_in(&pool, &app, "bob").await;
    exec(
        &pool,
        "INSERT INTO workspace_members (workspace_id, user_id, role) \
         SELECT t.workspace_id, u.id, 'viewer' FROM tasks t, users u WHERE u.username = 'bob'",
    )
    .await;
    let got = read(&app, &bob, &task).await;
    assert_eq!(got["pending_approval"]["detail"], Value::Null, "{got}");
    assert!(!got.to_string().contains("file content"), "{got}");
}

// ---- native sign-in ----

const VERIFIER: &str = "a-verifier-of-enough-length-0123456789abcdef";

fn challenge() -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(VERIFIER.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn code(app: &Router, credential: Option<&str>) -> Reply {
    let body = json!({"code_challenge": challenge()});
    send(
        app,
        "POST",
        "/api/v1/native/codes",
        credential,
        None,
        Some(body),
    )
    .await
}

async fn exchange(app: &Router, code: &str, verifier: &str) -> Reply {
    let body = json!({"code": code, "code_verifier": verifier});
    send(app, "POST", "/api/v1/native/token", None, None, Some(body)).await
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_code_becomes_one_write_token_for_thirty_days(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let issued = code(&app, Some(&alice)).await;
    assert_eq!(issued.status, StatusCode::CREATED, "{}", issued.body);
    assert_eq!(issued.headers[header::CACHE_CONTROL], "no-store");
    let secret = issued.body["code"].as_str().unwrap().to_owned();

    let got = exchange(&app, &secret, VERIFIER).await;
    assert_eq!(got.status, StatusCode::CREATED, "{}", got.body);
    assert_eq!(got.headers[header::CACHE_CONTROL], "no-store");
    let bearer = format!("Bearer {}", got.body["token"].as_str().unwrap());
    let own = format!("/api/v1/tokens/{}", got.body["token_id"].as_str().unwrap());
    let task = create(&app, &bearer, "k1", "from the app").await;
    assert_eq!(task.status, StatusCode::ACCEPTED, "{}", task.body);
    assert_eq!(
        number(
            &pool,
            "SELECT count(*) FROM personal_access_tokens WHERE name = 'Desktop app' AND scope = 'write' \
             AND expires_at BETWEEN now() + interval '29 days' AND now() + interval '31 days'",
        )
        .await,
        1
    );
    assert_eq!(
        number(&pool, "SELECT count(*) FROM audit_events WHERE action IN ('native.code_issued', 'token.created')").await,
        2
    );
    // Sign-out in the app: the token revokes itself.
    let gone = send(&app, "DELETE", &own, Some(&bearer), None, None).await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT, "{}", gone.body);
    // Stored as a hash, and gone once used.
    assert_eq!(number(&pool, "SELECT count(*) FROM native_codes").await, 0);
    assert_eq!(
        exchange(&app, &secret, VERIFIER).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_wrong_or_late_exchange_gets_nothing(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let secret = |reply: Reply| reply.body["code"].as_str().unwrap().to_owned();

    let first = secret(code(&app, Some(&alice)).await);
    let wrong = exchange(&app, &first, "another-verifier-of-enough-length-abcdefgh").await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    // A wrong guess spends the code.
    assert_eq!(
        exchange(&app, &first, VERIFIER).await.status,
        StatusCode::UNAUTHORIZED
    );

    let late = secret(code(&app, Some(&alice)).await);
    exec(
        &pool,
        "UPDATE native_codes SET expires_at = now() - interval '1 second'",
    )
    .await;
    assert_eq!(
        exchange(&app, &late, VERIFIER).await.status,
        StatusCode::UNAUTHORIZED
    );

    let disabled = secret(code(&app, Some(&alice)).await);
    exec(&pool, "UPDATE users SET is_active = false").await;
    assert_eq!(
        exchange(&app, &disabled, VERIFIER).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        number(&pool, "SELECT count(*) FROM personal_access_tokens").await,
        0
    );
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn only_a_session_of_this_site_can_ask_for_a_code(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let (write, _) = token(&app, &alice, "write").await;
    assert_eq!(code(&app, None).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(code(&app, Some(&write)).await.status, StatusCode::FORBIDDEN);
    for bad in ["", "abc", &"G".repeat(64)] {
        let body = json!({"code_challenge": bad});
        let reply = send(
            &app,
            "POST",
            "/api/v1/native/codes",
            Some(&alice),
            None,
            Some(body),
        )
        .await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let cross = Request::builder()
        .method("POST")
        .uri("/api/v1/native/codes")
        .header(header::COOKIE, &alice)
        .header("sec-fetch-site", "cross-site")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"code_challenge": challenge()}).to_string(),
        ))
        .unwrap();
    let reply = app.clone().oneshot(cross).await.unwrap();
    assert_eq!(reply.status(), StatusCode::FORBIDDEN);
    assert_eq!(number(&pool, "SELECT count(*) FROM native_codes").await, 0);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn one_users_waiting_submissions_leave_the_pool_to_others(pool: PgPool) {
    use std::time::Duration;
    let small = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    let app = http::router(small);
    let alice = signed_in(&pool, &app, "alice").await;
    let bob = signed_in(&pool, &app, "bob").await;

    // Alice's submissions queue behind her lock, held here from outside the small pool.
    let mut held = pool.begin().await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('submit', id)) FROM users WHERE username = 'alice'",
    )
    .execute(&mut *held)
    .await
    .unwrap();
    let waiting: Vec<_> = (0..4)
        .map(|n| {
            let (app, alice) = (app.clone(), alice.clone());
            tokio::spawn(async move { create(&app, &alice, &format!("k{n}"), "x").await.status })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(500)).await;

    let list = send(&app, "GET", "/api/v1/tasks", Some(&bob), None, None);
    let reply = tokio::time::timeout(Duration::from_secs(2), list).await;
    assert_eq!(reply.expect("bob was kept waiting").status, StatusCode::OK);

    held.rollback().await.unwrap();
    for submission in waiting {
        assert_eq!(submission.await.unwrap(), StatusCode::ACCEPTED);
    }
}

async fn upload(app: &Router, cookie: &str, name: &str, content: &str) -> Reply {
    let body = json!({"name": name, "content": content});
    send(app, "POST", "/api/v1/files", Some(cookie), None, Some(body)).await
}

async fn files(app: &Router, cookie: &str) -> Vec<Value> {
    let reply = send(app, "GET", "/api/v1/files", Some(cookie), None, None).await;
    assert_eq!(reply.status, StatusCode::OK);
    reply.body["items"].as_array().unwrap().clone()
}

async fn chunk_text(pool: &PgPool) -> String {
    sqlx::query_scalar(
        "SELECT coalesce(string_agg(body, '' ORDER BY file_id, ordinal), '') FROM file_chunks",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_file_is_stored_replaced_listed_and_deleted(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let first = upload(&app, &alice, "src/a.md", "old words\n").await;
    assert_eq!(first.status, StatusCode::CREATED);
    // Most of a megabyte: far over the body limit of every other route.
    let big = "word \n".repeat(160_000);
    let reply = upload(&app, &alice, "big.txt", &big).await;
    assert_eq!(reply.status, StatusCode::CREATED);
    let replaced = upload(&app, &alice, "src/a.md", "new words\n").await;
    assert_eq!(replaced.status, StatusCode::CREATED);

    let listed = files(&app, &alice).await;
    let names: Vec<&str> = listed.iter().map(|f| f["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["big.txt", "src/a.md"]);
    assert_eq!(listed[1]["size_bytes"], 10);
    let text = chunk_text(&pool).await;
    assert!(text.contains("new words") && !text.contains("old words"));

    for item in &listed {
        let path = format!("/api/v1/files/{}", item["file_id"].as_str().unwrap());
        let reply = send(&app, "DELETE", &path, Some(&alice), None, None).await;
        assert_eq!(reply.status, StatusCode::NO_CONTENT);
        let again = send(&app, "DELETE", &path, Some(&alice), None, None).await;
        assert_eq!(again.status, StatusCode::NOT_FOUND);
    }
    assert_eq!(chunk_text(&pool).await, "");
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE target_type = 'file' AND payload::text NOT LIKE '%words%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 5);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn a_file_outside_the_rules_is_refused(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let long = "x".repeat(201);
    let over = "x".repeat(1024 * 1024 + 1);
    for (name, content) in [
        ("", "a"),
        (long.as_str(), "a"),
        ("a\nb", "a"),
        ("a\u{202e}b", "a"),
        ("a\u{2028}b", "a"),
        ("a", ""),
        ("a", "nul\0"),
        ("a", over.as_str()),
    ] {
        let reply = upload(&app, &alice, name, content).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{name:?}");
    }
    let full = "x".repeat(1024 * 1024);
    for n in 0..20 {
        let reply = upload(&app, &alice, &n.to_string(), &full).await;
        assert_eq!(reply.status, StatusCode::CREATED);
    }
    let reply = upload(&app, &alice, "one more", "a").await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    // Replacing does not count the file twice.
    let reply = upload(&app, &alice, "0", &full).await;
    assert_eq!(reply.status, StatusCode::CREATED);
    assert_eq!(files(&app, &alice).await.len(), 20);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn another_workspaces_files_do_not_exist_and_a_viewer_only_lists(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    let bob = signed_in(&pool, &app, "bob").await;
    let stored = upload(&app, &alice, "plan.md", "alice only").await;
    let path = format!("/api/v1/files/{}", stored.body["file_id"].as_str().unwrap());
    assert!(files(&app, &bob).await.is_empty());
    let reply = send(&app, "DELETE", &path, Some(&bob), None, None).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    // Bob's own upload of the same name is a different file.
    let reply = upload(&app, &bob, "plan.md", "bob").await;
    assert_eq!(reply.status, StatusCode::CREATED);
    assert!(chunk_text(&pool).await.contains("alice only"));

    sqlx::query("UPDATE workspace_members SET role = 'viewer'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(files(&app, &alice).await.len(), 1);
    let reply = upload(&app, &alice, "plan.md", "changed").await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    let reply = send(&app, "DELETE", &path, Some(&alice), None, None).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn an_upload_does_not_wait_for_a_task_being_recorded(pool: PgPool) {
    let app = http::router(as_api(&pool));
    let alice = signed_in(&pool, &app, "alice").await;
    // What a new task's foreign key holds on its workspace until it commits.
    let mut held = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM workspaces FOR KEY SHARE")
        .execute(&mut *held)
        .await
        .unwrap();
    let uploading = upload(&app, &alice, "a.md", "plum");
    let reply = tokio::time::timeout(std::time::Duration::from_secs(5), uploading)
        .await
        .expect("the upload waited for the task's lock");
    assert_eq!(reply.status, StatusCode::CREATED);
}
