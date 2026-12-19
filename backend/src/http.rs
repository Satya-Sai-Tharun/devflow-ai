//! HTTP routes. Handlers stay short and never run agent work.
use axum::extract::DefaultBodyLimit;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router, middleware};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{auth, decisions, error, events, tasks, tokens};

pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/api/v1/session", post(auth::login).delete(auth::logout))
        .route("/api/v1/tokens", get(tokens::list).post(tokens::create))
        .route("/api/v1/tokens/{token_id}", delete(tokens::revoke))
        .route("/api/v1/tasks", get(tasks::list).post(tasks::create))
        .route("/api/v1/tasks/{task_id}", get(tasks::get))
        .route("/api/v1/tasks/{task_id}/events", get(events::stream))
        .route("/api/v1/tasks/{task_id}/cancel", post(decisions::cancel))
        .route("/api/v1/tasks/{task_id}/retry", post(tasks::retry))
        .route("/api/v1/tasks/{task_id}/approval", post(decisions::approve))
        .layer(Extension(events::slots()))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(middleware::from_fn(error::request_id))
        .with_state(pool)
}

async fn healthz() -> Json<Value> {
    Json(json!({"status": "ok"}))
}

async fn readyz(State(pool): State<PgPool>) -> (StatusCode, Json<Value>) {
    if crate::db::is_ready(&pool).await {
        (StatusCode::OK, Json(json!({"status": "ok"})))
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"status": "degraded"})),
        )
    }
}
