//! `GET /metrics` (docs/API_CONTRACTS.md section 9.4).
use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use devflow_api::config::Settings;
use devflow_api::{auth, http, metrics};
use http_body_util::BodyExt;
use sqlx::PgPool;
use tower::ServiceExt;

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

async fn get(app: &Router, path: &str, credential: Option<&str>) -> (StatusCode, String) {
    let mut request = Request::get(path);
    if let Some(credential) = credential {
        request = request.header(header::AUTHORIZATION, credential);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

fn settings(token: &str) -> Result<Settings, String> {
    Settings::from_lookup(|name| match name {
        "DEVFLOW_DATABASE_URL" => Some("postgres://u@localhost/d".into()),
        "DEVFLOW_METRICS_TOKEN" => Some(token.into()),
        _ => None,
    })
    .map_err(|error| error.to_string())
}

#[test]
fn a_short_metrics_token_is_refused_without_being_repeated() {
    let error = settings("too-short-token").err().unwrap();
    assert!(error.contains("DEVFLOW_METRICS_TOKEN"), "{error}");
    assert!(!error.contains("too-short-token"), "{error}");
    assert_eq!(
        settings(TOKEN).unwrap().metrics_token.as_deref(),
        Some(TOKEN)
    );
    assert_eq!(settings("").unwrap().metrics_token, None);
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

#[sqlx::test]
#[ignore = "needs PostgreSQL"]
async fn metrics_need_the_token_and_report_the_queue_and_requests(pool: PgPool) {
    auth::create_user(&pool, "alice", "a long test password")
        .await
        .unwrap();
    for sql in [
        "INSERT INTO tasks (public_id, workspace_id, owner_id, description, state) \
         SELECT gen_random_uuid(), w.id, w.owner_id, 'secret prompt text', 'queued' \
         FROM workspaces w",
        "INSERT INTO outbox (task_id, intent_type, max_attempts, next_attempt_at) \
         SELECT id, 'dispatch', 5, now() - interval '1 hour' FROM tasks",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }
    let app = http::router(as_api(&pool)).merge(metrics::router(as_api(&pool), TOKEN));
    assert_eq!(get(&app, "/healthz", None).await.0, StatusCode::OK);

    for wrong in [None, Some("Bearer wrong"), Some(TOKEN)] {
        let (status, body) = get(&app, "/metrics", wrong).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{wrong:?}");
        assert!(!body.contains("devflow_"), "{body}");
    }

    let (status, body) = get(&app, "/metrics", Some(&format!("Bearer {TOKEN}"))).await;
    assert_eq!(status, StatusCode::OK);
    for line in [
        "devflow_tasks{state=\"queued\"} 1",
        "devflow_tasks{state=\"failed\"} 0",
        "devflow_outbox{status=\"pending\"} 1",
        "devflow_outbox{status=\"dead_letter\"} 0",
        "# TYPE devflow_http_request_duration_seconds histogram",
    ] {
        assert!(body.lines().any(|seen| seen == line), "{line}\n{body}");
    }
    let value = |name: &str| -> f64 {
        let line = body.lines().find(|line| line.starts_with(name)).unwrap();
        line.rsplit(' ').next().unwrap().parse().unwrap()
    };
    assert!(value("devflow_outbox_oldest_due_seconds") >= 3600.0);
    assert!(value("devflow_http_requests_total{class=\"2xx\"}") >= 1.0);
    assert!(value("devflow_http_request_duration_seconds_count") >= 1.0);
    assert!(!body.contains("secret prompt") && !body.contains("alice"));
}
