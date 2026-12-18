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

async fn send(
    app: &Router,
    method: &str,
    path: &str,
    cookie: Option<&str>,
    key: Option<&str>,
    body: Option<Value>,
) -> Reply {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(cookie) = cookie {
        request = request.header(header::COOKIE, cookie);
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
    let app = http::router(pool.clone());
    let forged = Some("session=0000");
    for cookie in [None, forged] {
        for (method, path) in [
            ("GET", "/api/v1/tasks"),
            ("GET", "/api/v1/tasks/task_00000000000000000000000000000000"),
            ("POST", "/api/v1/tasks"),
            ("DELETE", "/api/v1/session"),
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
    let app = http::router(pool.clone());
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
    let app = http::router(pool.clone());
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
    let app = http::router(pool.clone());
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
    let app = http::router(pool.clone());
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
    let app = http::router(pool.clone());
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
    assert_eq!(count(&pool, "tasks").await, 0);
}

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn five_bad_passwords_lock_the_account_without_saying_so(pool: PgPool) {
    let app = http::router(pool.clone());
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
    let app = http::router(pool.clone());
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
