//! HTTP routes. Handlers stay short and never run agent work.
use std::time::Duration;

use axum::extract::DefaultBodyLimit;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router, middleware};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{auth, decisions, error, events, tasks, tokens};

/// Proposed values, approved by the owner on 2026-12-19; `Settings` can override them.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub submit_per_minute: i64,
    pub stream_lifetime: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            submit_per_minute: 60,
            stream_lifetime: Duration::from_secs(30 * 60),
        }
    }
}

pub fn router(pool: PgPool) -> Router {
    router_with(pool, Limits::default())
}

pub fn router_with(pool: PgPool, limits: Limits) -> Router {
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
        .layer(Extension(limits))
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
