//! `GET /metrics` in the Prometheus text format (docs/API_CONTRACTS.md section 9.4). It
//! exists only when a token is configured. Labels are fixed words: no path, user or ID.
use std::fmt::Write;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, header};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::get;
use axum::{Extension, Router};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::error::{self, ApiError};

const BUCKETS: [f64; 7] = [0.01, 0.05, 0.1, 0.2, 0.5, 1.0, 5.0];
const CLASSES: [&str; 5] = ["1xx", "2xx", "3xx", "4xx", "5xx"];
const STATES: [&str; 7] = [
    "queued",
    "running",
    "needs_approval",
    "completed",
    "failed",
    "cancelled",
    "blocked",
];
const STATUSES: [&str; 4] = ["pending", "claimed", "delivered", "dead_letter"];

// Per process, from its start.
static REQUESTS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static WITHIN: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
static TIMED: AtomicU64 = AtomicU64::new(0);
static MICROS: AtomicU64 = AtomicU64::new(0);

/// Counts an API request. For a stream, the time is until its headers.
pub async fn count(request: Request, next: Next) -> Response {
    let started = Instant::now();
    let response = next.run(request).await;
    let took = started.elapsed();
    let class = usize::from(response.status().as_u16() / 100).saturating_sub(1);
    REQUESTS[class.min(4)].fetch_add(1, Relaxed);
    for (bound, within) in BUCKETS.iter().zip(&WITHIN) {
        if took.as_secs_f64() <= *bound {
            within.fetch_add(1, Relaxed);
        }
    }
    TIMED.fetch_add(1, Relaxed);
    MICROS.fetch_add(took.as_micros() as u64, Relaxed);
    response
}

/// Digests are compared, so the time taken says nothing useful about the token.
#[derive(Clone, Copy)]
struct Expected([u8; 32]);

pub fn router(pool: PgPool, token: &str) -> Router {
    let expected = Expected(Sha256::digest(format!("Bearer {token}")).into());
    Router::new()
        .route("/metrics", get(scrape))
        .layer(Extension(expected))
        .layer(middleware::from_fn(error::request_id))
        .with_state(pool)
}

async fn scrape(
    State(pool): State<PgPool>,
    Extension(expected): Extension<Expected>,
    headers: HeaderMap,
) -> Result<([(header::HeaderName, &'static str); 1], String), ApiError> {
    let given = headers.get(header::AUTHORIZATION);
    let digest: [u8; 32] = Sha256::digest(given.map_or(&[][..], |v| v.as_bytes())).into();
    if digest != expected.0 {
        return Err(ApiError::UNAUTHENTICATED);
    }
    let kind = [(header::CONTENT_TYPE, "text/plain; version=0.0.4")];
    Ok((kind, render(&pool).await?))
}

async fn render(pool: &PgPool) -> Result<String, ApiError> {
    // ponytail: counts whole tables on each scrape; keep counters if that shows in timings.
    let tasks: Vec<(String, i64)> =
        sqlx::query_as("SELECT state, count(*) FROM tasks GROUP BY state")
            .fetch_all(pool)
            .await?;
    let outbox: Vec<(String, i64)> =
        sqlx::query_as("SELECT status, count(*) FROM outbox GROUP BY status")
            .fetch_all(pool)
            .await?;
    let oldest: f64 = sqlx::query_scalar(
        "SELECT coalesce(extract(epoch FROM now() - min(next_attempt_at)), 0)::float8 \
         FROM outbox WHERE status = 'pending' AND next_attempt_at <= now()",
    )
    .fetch_one(pool)
    .await?;

    let mut out = String::new();
    gauges(&mut out, "devflow_tasks", "state", &STATES, &tasks);
    gauges(&mut out, "devflow_outbox", "status", &STATUSES, &outbox);
    let _ = writeln!(out, "# TYPE devflow_outbox_oldest_due_seconds gauge");
    let _ = writeln!(out, "devflow_outbox_oldest_due_seconds {oldest}");
    let _ = writeln!(out, "# TYPE devflow_http_requests_total counter");
    for (class, total) in CLASSES.iter().zip(&REQUESTS) {
        let total = total.load(Relaxed);
        let _ = writeln!(
            out,
            "devflow_http_requests_total{{class=\"{class}\"}} {total}"
        );
    }
    let name = "devflow_http_request_duration_seconds";
    let _ = writeln!(out, "# TYPE {name} histogram");
    for (bound, within) in BUCKETS.iter().zip(&WITHIN) {
        let within = within.load(Relaxed);
        let _ = writeln!(out, "{name}_bucket{{le=\"{bound}\"}} {within}");
    }
    let timed = TIMED.load(Relaxed);
    let _ = writeln!(out, "{name}_bucket{{le=\"+Inf\"}} {timed}");
    let _ = writeln!(out, "{name}_sum {}", MICROS.load(Relaxed) as f64 / 1e6);
    let _ = writeln!(out, "{name}_count {timed}");
    Ok(out)
}

/// Every label value is written, so an empty one reads 0 instead of going missing.
fn gauges(out: &mut String, name: &str, label: &str, values: &[&str], counts: &[(String, i64)]) {
    let _ = writeln!(out, "# TYPE {name} gauge");
    for value in values {
        let found = counts.iter().find(|(key, _)| key == value);
        let count = found.map_or(0, |(_, count)| *count);
        let _ = writeln!(out, "{name}{{{label}=\"{value}\"}} {count}");
    }
}
