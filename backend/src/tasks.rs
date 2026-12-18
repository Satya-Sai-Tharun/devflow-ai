//! Task submission and reads. Submission only records the task and its dispatch
//! intent; agent work never runs here.
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::Principal;
use crate::error::ApiError;
use crate::extract::JsonBody;

const PROMPT_LIMIT: usize = 10_000;
/// Proposed; bounded retries are required (ADR 0002) but no number is decided.
pub(crate) const DISPATCH_ATTEMPTS: i16 = 5;

#[derive(sqlx::FromRow)]
pub(crate) struct Row {
    pub(crate) public_id: Uuid,
    pub(crate) state: String,
    attempt_count: i32,
    created_at: String,
    updated_at: String,
    started_at: Option<String>,
    finished_at: Option<String>,
    cancel_requested_at: Option<String>,
}

/// Every read joins membership, so another workspace's task does not exist.
const SELECT: &str = "SELECT t.public_id, t.state, t.attempt_count, \
    to_char(t.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS created_at, \
    to_char(t.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS updated_at, \
    to_char(t.started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS started_at, \
    to_char(t.finished_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS finished_at, \
    to_char(t.cancel_requested_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS cancel_requested_at \
    FROM tasks t JOIN workspace_members m ON m.workspace_id = t.workspace_id AND m.user_id = $1";

pub(crate) fn public(prefix: &str, id: Uuid) -> String {
    format!("{prefix}{}", id.simple())
}

pub(crate) fn parse(id: &str, prefix: &str) -> Option<Uuid> {
    let hex = id.strip_prefix(prefix).filter(|hex| hex.len() == 32)?;
    Uuid::try_parse(hex).ok()
}

/// Confirmed only once the task is actually `cancelled`.
pub(crate) fn cancellation(row: &Row) -> Value {
    let confirmed = row.state == "cancelled";
    json!({
        "requested": row.cancel_requested_at.is_some(),
        "requested_at": row.cancel_requested_at,
        "confirmed": confirmed,
        "confirmed_at": row.finished_at.as_ref().filter(|_| confirmed),
    })
}

fn summary(row: &Row) -> Value {
    let id = public("task_", row.public_id);
    json!({
        "task_id": id,
        "status": row.state,
        "created_at": row.created_at,
        "updated_at": row.updated_at,
        "status_url": format!("/api/v1/tasks/{id}"),
        "events_url": format!("/api/v1/tasks/{id}/events"),
    })
}

pub(crate) async fn find(pool: &PgPool, user: i64, id: Uuid) -> Result<Row, ApiError> {
    let sql = sqlx::AssertSqlSafe(format!("{SELECT} WHERE t.public_id = $2"));
    sqlx::query_as::<_, Row>(sql)
        .bind(user)
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or(ApiError::NOT_FOUND)
}

/// The one read decision shared by the snapshot and the event stream.
pub(crate) async fn readable(
    pool: &PgPool,
    principal: &Principal,
    id: &str,
) -> Result<Row, ApiError> {
    let id = parse(id, "task_").ok_or(ApiError::NOT_FOUND)?;
    find(pool, principal.user_id, id).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submission {
    prompt: String,
}

pub async fn create(
    principal: Principal,
    State(pool): State<PgPool>,
    headers: HeaderMap,
    JsonBody(submission): JsonBody<Submission>,
) -> Result<(StatusCode, HeaderMap, Json<Value>), ApiError> {
    let key = headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .filter(|key| (1..=128).contains(&key.len()))
        .ok_or(ApiError::invalid(
            "An Idempotency-Key header of 1 to 128 characters is required.",
        ))?;
    let prompt = submission.prompt;
    if prompt.trim().is_empty() || prompt.chars().count() > PROMPT_LIMIT {
        return Err(ApiError::invalid("prompt must be 1 to 10000 characters."));
    }
    let digest = Sha256::digest(prompt.as_bytes());

    let mut tx = pool.begin().await?;
    // One submission at a time per user and key, so a concurrent retry waits and replays.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, $2))")
        .bind(key)
        .bind(principal.user_id)
        .execute(&mut *tx)
        .await?;
    // ponytail: the first membership is the target; add a selector when users join more workspaces.
    let (workspace, role): (i64, String) = sqlx::query_as(
        "SELECT workspace_id, role FROM workspace_members WHERE user_id = $1 \
         ORDER BY created_at, workspace_id LIMIT 1",
    )
    .bind(principal.user_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::FORBIDDEN)?;
    if role == "viewer" {
        return Err(ApiError::FORBIDDEN);
    }

    let earlier: Option<(Vec<u8>, Uuid)> = sqlx::query_as(
        "SELECT k.request_digest, t.public_id FROM idempotency_keys k \
         JOIN tasks t ON t.id = k.task_id \
         WHERE k.user_id = $1 AND k.workspace_id = $2 AND k.key = $3",
    )
    .bind(principal.user_id)
    .bind(workspace)
    .bind(key)
    .fetch_optional(&mut *tx)
    .await?;
    let mut replay = HeaderMap::new();
    let id = match earlier {
        Some((stored, _)) if stored != digest.as_slice() => return Err(ApiError::KEY_REUSED),
        Some((_, id)) => {
            replay.insert(
                "idempotent-replay",
                axum::http::HeaderValue::from_static("true"),
            );
            id
        }
        None => {
            let id = Uuid::now_v7();
            let task: i64 = sqlx::query_scalar(
                "INSERT INTO tasks (public_id, workspace_id, owner_id, description, request_digest, state) \
                 VALUES ($1, $2, $3, $4, $5, 'queued') RETURNING id",
            )
            .bind(id)
            .bind(workspace)
            .bind(principal.user_id)
            .bind(&prompt)
            .bind(crate::auth::hex(&digest))
            .fetch_one(&mut *tx)
            .await?;
            for sql in [
                "INSERT INTO task_transitions (task_id, to_state, actor_type, actor_id) \
                 VALUES ($1, 'queued', 'user', $2)",
                "INSERT INTO task_events (task_id, seq, event_type, actor, to_state) \
                 SELECT $1, 1, 'task.status_changed', \
                     'principal_' || replace(public_id::text, '-', ''), 'queued' \
                 FROM users WHERE id = $2",
                "INSERT INTO audit_events (actor_type, actor_id, action, target_type, target_id, task_id, outcome) \
                 VALUES ('user', $2, 'task.created', 'task', $1, $1, 'success')",
            ] {
                sqlx::query(sql)
                    .bind(task)
                    .bind(principal.user_id)
                    .execute(&mut *tx)
                    .await?;
            }
            sqlx::query(
                "INSERT INTO outbox (task_id, intent_type, max_attempts) VALUES ($1, 'dispatch', $2)",
            )
            .bind(task)
            .bind(DISPATCH_ATTEMPTS)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "INSERT INTO idempotency_keys (user_id, workspace_id, key, request_digest, task_id) \
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(principal.user_id)
            .bind(workspace)
            .bind(key)
            .bind(digest.as_slice())
            .bind(task)
            .execute(&mut *tx)
            .await?;
            id
        }
    };
    tx.commit().await?;

    let row = find(&pool, principal.user_id, id).await?;
    let mut body = summary(&row);
    body.as_object_mut()
        .map(|fields| fields.remove("updated_at"));
    Ok((StatusCode::ACCEPTED, replay, Json(body)))
}

pub async fn get(
    principal: Principal,
    State(pool): State<PgPool>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let row = readable(&pool, &principal, &id).await?;
    Ok(Json(snapshot(&pool, &row).await?))
}

/// The task as `GET` returns it; the event stream sends the same body as `task.snapshot`.
pub(crate) async fn snapshot(pool: &PgPool, row: &Row) -> Result<Value, ApiError> {
    let mut body = summary(row);
    body["attempt"] = json!(row.attempt_count);
    body["started_at"] = json!(row.started_at);
    body["finished_at"] = json!(row.finished_at);
    body["cancellation"] = cancellation(row);
    body["pending_approval"] = pending_approval(pool, row.public_id).await?;
    body["result"] = Value::Null;
    Ok(body)
}

/// The gate still open for a decision. The caller has already checked task access.
async fn pending_approval(pool: &PgPool, task: Uuid) -> Result<Value, ApiError> {
    let gate: Option<(Uuid, String, String, sqlx::types::Json<Value>, String)> = sqlx::query_as(
        "SELECT a.public_id, \
             to_char(a.requested_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
             to_char(a.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
             a.requested_scope, a.requested_action \
         FROM approvals a JOIN tasks t ON t.id = a.task_id \
         WHERE t.public_id = $1 AND t.state = 'needs_approval' AND a.decision IS NULL \
             AND a.expired_at IS NULL AND a.expires_at > now() \
         ORDER BY a.id DESC LIMIT 1",
    )
    .bind(task)
    .fetch_optional(pool)
    .await?;
    Ok(
        gate.map_or(Value::Null, |(id, requested, expires, scope, summary)| {
            json!({
                "approval_id": public("appr_", id),
                "requested_at": requested,
                "expires_at": expires,
                "scope": scope.0,
                "summary": summary,
            })
        }),
    )
}

#[derive(Deserialize)]
pub struct Page {
    cursor: Option<String>,
    page_size: Option<i64>,
}

/// Newest first; the cursor is the last task of the previous page.
pub async fn list(
    principal: Principal,
    State(pool): State<PgPool>,
    Query(page): Query<Page>,
) -> Result<Json<Value>, ApiError> {
    let size = page.page_size.unwrap_or(20).clamp(1, 100);
    let after = match page.cursor.as_deref() {
        None => None,
        Some(cursor) => {
            Some(parse(cursor, "task_").ok_or(ApiError::invalid("cursor is not valid."))?)
        }
    };
    // public_id is a UUIDv7, so its order is creation order.
    let sql = sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE $2::uuid IS NULL OR t.public_id < $2 ORDER BY t.public_id DESC LIMIT $3"
    ));
    let mut rows = sqlx::query_as::<_, Row>(sql)
        .bind(principal.user_id)
        .bind(after)
        .bind(size + 1)
        .fetch_all(&pool)
        .await?;
    let has_more = rows.len() as i64 > size;
    rows.truncate(size as usize);
    let next = rows
        .last()
        .filter(|_| has_more)
        .map(|row| public("task_", row.public_id));
    Ok(Json(json!({
        "items": rows.iter().map(summary).collect::<Vec<_>>(),
        "page": {"next_cursor": next, "has_more": has_more},
    })))
}
