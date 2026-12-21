//! Task submission and reads. Submission only records the task and its dispatch
//! intent; agent work never runs here.
use axum::Json;
use axum::extract::Extension;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderName, StatusCode, header};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use tokio::sync::{Mutex, MutexGuard};
use uuid::Uuid;

use crate::auth::Principal;
use crate::error::{ApiError, current_request_id};
use crate::extract::JsonBody;
use crate::http::Limits;
use crate::schema::{
    Cancellation, ErrorReply, ListedResult, PageInfo, PendingApproval, Progress, Task,
    TaskAccepted, TaskList, TaskListItem, TaskResult, Verification,
};
use crate::task;

const PROMPT_LIMIT: usize = 10_000;
const CHECK_BYTES: usize = 16_384; // tasks.check_script, migration 0018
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
    retry_of: Option<Uuid>,
    prompt: Option<String>,
    may_read: bool,
    check_script: Option<String>,
    check_output: Option<String>,
    terminal_reason: Option<String>,
    pub(crate) stage: Option<String>,
}

/// Enough to tell tasks apart in a list.
const PREVIEW: usize = 200;

/// Every read joins membership, so another workspace's task does not exist.
const SELECT: &str = "SELECT t.public_id, t.state, t.attempt_count, \
    to_char(t.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS created_at, \
    to_char(t.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS updated_at, \
    to_char(t.started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS started_at, \
    to_char(t.finished_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS finished_at, \
    to_char(t.cancel_requested_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS cancel_requested_at, \
    (SELECT s.public_id FROM tasks s WHERE s.id = t.retry_of) AS retry_of, \
    CASE WHEN m.role <> 'viewer' OR t.owner_id = $1 THEN t.description END AS prompt, \
    (m.role <> 'viewer' OR t.owner_id = $1) AS may_read, \
    CASE WHEN m.role <> 'viewer' OR t.owner_id = $1 THEN t.check_script END AS check_script, \
    CASE WHEN m.role <> 'viewer' OR t.owner_id = $1 THEN t.check_output END AS check_output, \
    t.terminal_reason, CASE WHEN t.state = 'running' THEN t.stage END AS stage \
    FROM tasks t JOIN workspace_members m ON m.workspace_id = t.workspace_id AND m.user_id = $1";

pub(crate) fn public(prefix: &str, id: Uuid) -> String {
    format!("{prefix}{}", id.simple())
}

pub(crate) fn parse(id: &str, prefix: &str) -> Option<Uuid> {
    let hex = id.strip_prefix(prefix).filter(|hex| hex.len() == 32)?;
    Uuid::try_parse(hex).ok()
}

/// Confirmed only once the task is actually `cancelled`.
pub(crate) fn cancellation(row: &Row) -> Cancellation {
    let confirmed = row.state == "cancelled";
    Cancellation {
        requested: row.cancel_requested_at.is_some(),
        requested_at: row.cancel_requested_at.clone(),
        confirmed,
        confirmed_at: row.finished_at.clone().filter(|_| confirmed),
    }
}

/// The task's URL and its event stream's.
fn urls(id: &str) -> (String, String) {
    let status = format!("/api/v1/tasks/{id}");
    let events = format!("{status}/events");
    (status, events)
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

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Submission {
    prompt: String,
    /// Python source that must exit 0 for the task to count as verified; at most 16 KiB.
    check: Option<String>,
}

#[utoipa::path(
    post, operation_id = "create_task", path = "/api/v1/tasks", summary = "Submit a task",
    request_body = Submission,
    params(("Idempotency-Key" = String, Header, description = "1 to 128 characters")),
    responses((status = 202, body = TaskAccepted, description = "Recorded; also the answer to a repeated key"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn create(
    principal: Principal,
    State(pool): State<PgPool>,
    Extension(limits): Extension<Limits>,
    headers: HeaderMap,
    JsonBody(submission): JsonBody<Submission>,
) -> Result<(StatusCode, HeaderMap, Json<TaskAccepted>), ApiError> {
    let key = idempotency_key(&headers)?;
    let prompt = submission.prompt;
    if prompt.trim().is_empty() || prompt.chars().count() > PROMPT_LIMIT {
        return Err(ApiError::invalid("prompt must be 1 to 10000 characters."));
    }
    let check = submission.check;
    if let Some(check) = &check
        && (check.trim().is_empty() || check.len() > CHECK_BYTES || check.contains('\0'))
    {
        return Err(ApiError::invalid("check must be 1 to 16384 bytes of text."));
    }
    // The NUL byte keeps the two apart: PostgreSQL text cannot hold one.
    let digest = match &check {
        Some(check) => Sha256::digest(format!("{prompt}\0check:{check}")),
        None => Sha256::digest(prompt.as_bytes()),
    };

    let (_turn, mut tx) = lock_user(&pool, principal.user_id).await?;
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
    let new = NewTask {
        user: principal.user_id,
        workspace,
        key,
        digest: &digest,
        prompt: &prompt,
        check: check.as_deref(),
        retry_of: None,
    };
    let (id, replay) = submit(&mut tx, new, limits.submit_per_minute).await?;
    tx.commit().await?;

    let row = find(&pool, principal.user_id, id).await?;
    Ok((StatusCode::ACCEPTED, replay, Json(accepted(&row))))
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

/// A failed task stays failed; running it again is a new task that points back at it.
/// The JSON body is required so a cross-origin form cannot send this.
#[utoipa::path(
    post, operation_id = "retry_task", path = "/api/v1/tasks/{task_id}/retry", summary = "Run a failed task again, as a new task",
    request_body = Empty,
    params(("task_id" = String, Path), ("Idempotency-Key" = String, Header, description = "1 to 128 characters")),
    responses((status = 202, body = TaskAccepted, description = "Recorded"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn retry(
    principal: Principal,
    State(pool): State<PgPool>,
    Extension(limits): Extension<Limits>,
    Path(source): Path<String>,
    headers: HeaderMap,
    JsonBody(Empty {}): JsonBody<Empty>,
) -> Result<(StatusCode, HeaderMap, Json<TaskAccepted>), ApiError> {
    let key = idempotency_key(&headers)?;
    let source = parse(&source, "task_").ok_or(ApiError::NOT_FOUND)?;
    let (_turn, mut tx) = lock_user(&pool, principal.user_id).await?;
    // Shared lock: `prune` cannot delete the source before the retry points at it.
    type Source = (i64, i64, String, String, String, Option<String>);
    let (task, workspace, role, state, prompt, check): Source = sqlx::query_as(
        "SELECT t.id, t.workspace_id, m.role, t.state, coalesce(t.description, ''), \
         t.check_script FROM tasks t \
         JOIN workspace_members m ON m.workspace_id = t.workspace_id AND m.user_id = $1 \
         WHERE t.public_id = $2 FOR SHARE OF t",
    )
    .bind(principal.user_id)
    .bind(source)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NOT_FOUND)?;
    if role == "viewer" {
        return Err(ApiError::FORBIDDEN);
    }
    let state = task::State::parse(&state).ok_or(ApiError::INTERNAL)?;
    if state != task::State::Failed {
        return Err(ApiError::INVALID_TRANSITION.at(state));
    }
    // The NUL byte keeps this apart from every prompt digest: PostgreSQL text cannot hold one.
    let digest = Sha256::digest(format!("\0retry:{}", source.simple()));
    let new = NewTask {
        user: principal.user_id,
        workspace,
        key,
        digest: &digest,
        prompt: &prompt,
        check: check.as_deref(),
        retry_of: Some(task),
    };
    let (id, replay) = submit(&mut tx, new, limits.submit_per_minute).await?;
    tx.commit().await?;

    let row = find(&pool, principal.user_id, id).await?;
    let mut body = accepted(&row);
    body.retry_of = row.retry_of.map(|id| public("task_", id));
    Ok((StatusCode::ACCEPTED, replay, Json(body)))
}

fn idempotency_key(headers: &HeaderMap) -> Result<&str, ApiError> {
    headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .filter(|key| (1..=128).contains(&key.len()))
        .ok_or(ApiError::invalid(
            "An Idempotency-Key header of 1 to 128 characters is required.",
        ))
}

/// A user waits for their turn here, before taking a connection, so their queue cannot
/// drain the pool for everyone else.
// ponytail: fixed shards, so two users 256 IDs apart share a turn; a map if that ever shows.
static TURNS: [Mutex<()>; 256] = [const { Mutex::const_new(()) }; 256];

/// One submission at a time per user, so a concurrent repeat replays and the rate limit holds.
/// The database lock is what holds it across processes. Keep the turn until the commit.
async fn lock_user(
    pool: &PgPool,
    user: i64,
) -> Result<(MutexGuard<'static, ()>, Transaction<'static, Postgres>), ApiError> {
    let turn = TURNS[user.unsigned_abs() as usize % TURNS.len()]
        .lock()
        .await;
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('submit', $1))")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    Ok((turn, tx))
}

fn accepted(row: &Row) -> TaskAccepted {
    let task_id = public("task_", row.public_id);
    let (status_url, events_url) = urls(&task_id);
    TaskAccepted {
        task_id,
        status: row.state.clone(),
        created_at: row.created_at.clone(),
        status_url,
        events_url,
        retry_of: None,
    }
}

struct NewTask<'a> {
    user: i64,
    workspace: i64,
    key: &'a str,
    digest: &'a [u8],
    prompt: &'a str,
    check: Option<&'a str>,
    retry_of: Option<i64>,
}

/// Records a queued task with its dispatch intent, or replays the one this key already made.
async fn submit(
    conn: &mut PgConnection,
    new: NewTask<'_>,
    per_minute: i64,
) -> Result<(Uuid, HeaderMap), ApiError> {
    let earlier: Option<(Vec<u8>, Uuid)> = sqlx::query_as(
        "SELECT k.request_digest, t.public_id FROM idempotency_keys k \
         JOIN tasks t ON t.id = k.task_id \
         WHERE k.user_id = $1 AND k.workspace_id = $2 AND k.key = $3",
    )
    .bind(new.user)
    .bind(new.workspace)
    .bind(new.key)
    .fetch_optional(&mut *conn)
    .await?;
    let mut replay = HeaderMap::new();
    if let Some((stored, id)) = earlier {
        if stored != new.digest {
            return Err(ApiError::KEY_REUSED);
        }
        replay.insert(
            "idempotent-replay",
            axum::http::HeaderValue::from_static("true"),
        );
        return Ok((id, replay));
    }

    let recent: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM tasks WHERE owner_id = $1 AND created_at > now() - interval '1 minute'",
    )
    .bind(new.user)
    .fetch_one(&mut *conn)
    .await?;
    if recent >= per_minute {
        return Err(ApiError::RATE_LIMITED);
    }

    let id = Uuid::now_v7();
    let task: i64 = sqlx::query_scalar(
        "INSERT INTO tasks (public_id, workspace_id, owner_id, description, request_digest, state, \
         retry_of, correlation_id, check_script) \
         VALUES ($1, $2, $3, $4, $5, 'queued', $6, $7, $8) RETURNING id",
    )
    .bind(id)
    .bind(new.workspace)
    .bind(new.user)
    .bind(new.prompt)
    .bind(crate::auth::hex(new.digest))
    .bind(new.retry_of)
    .bind(current_request_id())
    .bind(new.check)
    .fetch_one(&mut *conn)
    .await?;
    let action = if new.retry_of.is_some() {
        "task.retried"
    } else {
        "task.created"
    };
    for sql in [
        "INSERT INTO task_transitions (task_id, to_state, actor_type, actor_id) \
         VALUES ($1, 'queued', 'user', $2)",
        "INSERT INTO task_events (task_id, seq, event_type, actor, to_state) \
         SELECT $1, 1, 'task.status_changed', \
             'principal_' || replace(public_id::text, '-', ''), 'queued' \
         FROM users WHERE id = $2",
    ] {
        sqlx::query(sql)
            .bind(task)
            .bind(new.user)
            .execute(&mut *conn)
            .await?;
    }
    sqlx::query(
        "INSERT INTO audit_events (actor_type, actor_id, action, target_type, target_id, task_id, outcome, correlation_id) \
         VALUES ('user', $2, $3, 'task', $1, $1, 'success', $4)",
    )
    .bind(task)
    .bind(new.user)
    .bind(action)
    .bind(current_request_id())
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO outbox (task_id, intent_type, max_attempts) VALUES ($1, 'dispatch', $2)",
    )
    .bind(task)
    .bind(DISPATCH_ATTEMPTS)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO idempotency_keys (user_id, workspace_id, key, request_digest, task_id) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(new.user)
    .bind(new.workspace)
    .bind(new.key)
    .bind(new.digest)
    .bind(task)
    .execute(&mut *conn)
    .await?;
    tracing::info!(
        request_id = current_request_id(),
        task = %public("task_", id),
        "task accepted"
    );
    Ok((id, replay))
}

#[utoipa::path(
    get, operation_id = "get_task", path = "/api/v1/tasks/{task_id}", summary = "Read a task",
    params(("task_id" = String, Path)),
    responses((status = 200, body = Task, description = "The task"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn get(
    principal: Principal,
    State(pool): State<PgPool>,
    Path(id): Path<String>,
) -> Result<([(HeaderName, &'static str); 1], Json<Task>), ApiError> {
    let row = readable(&pool, &principal, &id).await?;
    // The body holds the task's result: no cache may keep it.
    let headers = [(header::CACHE_CONTROL, "no-store")];
    Ok((headers, Json(snapshot(&pool, &row).await?)))
}

/// What a completed task produced: the verdict from its `task.completed` event, with the stored
/// answer as the summary when there is one. `null` once `prune` has deleted the events. The stored
/// payload is the worker's: only these fields, of these types, leave here.
async fn result(pool: &PgPool, row: &Row) -> Result<Option<TaskResult>, ApiError> {
    if row.state != "completed" {
        return Ok(None);
    }
    let found: Option<(Option<Value>, Option<String>, bool)> = sqlx::query_as(
        "SELECT e.payload, t.answer, t.answer_truncated \
         FROM task_events e JOIN tasks t ON t.id = e.task_id \
         WHERE t.public_id = $1 AND e.event_type = 'task.completed' ORDER BY e.seq DESC LIMIT 1",
    )
    .bind(row.public_id)
    .fetch_optional(pool)
    .await?;
    let (payload, answer, cut) = found.unwrap_or_default();
    let payload = payload.unwrap_or_default();
    Ok(
        match (
            payload["result_summary"].as_str(),
            payload["verification_status"].as_str(),
        ) {
            (Some(summary), Some(status @ ("passed" | "failed" | "not_run"))) => Some(TaskResult {
                truncated: match answer {
                    Some(_) => cut,
                    None => payload["truncated"].as_bool().unwrap_or(false),
                },
                summary: answer.unwrap_or_else(|| summary.to_owned()),
                verification: Verification {
                    status: status.to_owned(),
                },
            }),
            _ => None,
        },
    )
}

/// The task as `GET` returns it; the event stream sends the same body as `task.snapshot`.
pub(crate) async fn snapshot(pool: &PgPool, row: &Row) -> Result<Task, ApiError> {
    let task_id = public("task_", row.public_id);
    let (status_url, events_url) = urls(&task_id);
    Ok(Task {
        task_id,
        status: row.state.clone(),
        created_at: row.created_at.clone(),
        updated_at: row.updated_at.clone(),
        status_url,
        events_url,
        attempt: row.attempt_count,
        started_at: row.started_at.clone(),
        finished_at: row.finished_at.clone(),
        cancellation: cancellation(row),
        pending_approval: pending_approval(pool, row.public_id, row.may_read).await?,
        result: result(pool, row).await?,
        retry_of: row.retry_of.map(|id| public("task_", id)),
        prompt: row.prompt.clone(),
        check: row.check_script.clone(),
        check_output: row.check_output.clone(),
        terminal_reason: row.terminal_reason.clone(),
        progress: row.stage.clone().map(|stage| Progress { stage }),
    })
}

/// The gate still open for a decision. The caller has already checked task access.
async fn pending_approval(
    pool: &PgPool,
    task: Uuid,
    may_read: bool,
) -> Result<Option<PendingApproval>, ApiError> {
    type Gate = (
        Uuid,
        String,
        String,
        sqlx::types::Json<Value>,
        String,
        Option<String>,
    );
    let gate: Option<Gate> = sqlx::query_as(
        "SELECT a.public_id, \
             to_char(a.requested_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
             to_char(a.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
             a.requested_scope, a.requested_action, a.detail \
         FROM approvals a JOIN tasks t ON t.id = a.task_id \
         WHERE t.public_id = $1 AND t.state = 'needs_approval' AND a.decision IS NULL \
             AND a.expired_at IS NULL AND a.expires_at > now() \
         ORDER BY a.id DESC LIMIT 1",
    )
    .bind(task)
    .fetch_optional(pool)
    .await?;
    Ok(gate.map(
        |(id, requested_at, expires_at, scope, summary, detail)| PendingApproval {
            approval_id: public("appr_", id),
            requested_at,
            expires_at,
            scope: scope.0,
            summary,
            detail: detail.filter(|_| may_read),
        },
    ))
}

#[derive(Deserialize)]
pub struct Page {
    cursor: Option<String>,
    page_size: Option<i64>,
}

/// Newest first; the cursor is the last task of the previous page.
#[utoipa::path(
    get, operation_id = "list_tasks", path = "/api/v1/tasks", summary = "List tasks, newest first",
    params(("cursor" = Option<String>, Query), ("page_size" = Option<i64>, Query, description = "1 to 100, default 20")),
    responses((status = 200, body = TaskList, description = "One page"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn list(
    principal: Principal,
    State(pool): State<PgPool>,
    Query(page): Query<Page>,
) -> Result<([(HeaderName, &'static str); 1], Json<TaskList>), ApiError> {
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
    // A finished list row must not look passed when its checks failed.
    let done: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.state == "completed")
        .map(|row| row.public_id)
        .collect();
    let verdicts: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT DISTINCT ON (t.public_id) t.public_id, e.payload->>'verification_status' \
         FROM task_events e JOIN tasks t ON t.id = e.task_id \
         WHERE t.public_id = ANY($1) AND e.event_type = 'task.completed' \
             AND e.payload->>'verification_status' IN ('passed', 'failed', 'not_run') \
         ORDER BY t.public_id, e.seq DESC",
    )
    .bind(&done)
    .fetch_all(&pool)
    .await?;
    let items = rows
        .iter()
        .map(|row| {
            let task_id = public("task_", row.public_id);
            let (status_url, events_url) = urls(&task_id);
            let verdict = verdicts.iter().find(|(id, _)| *id == row.public_id);
            TaskListItem {
                task_id,
                status: row.state.clone(),
                created_at: row.created_at.clone(),
                updated_at: row.updated_at.clone(),
                status_url,
                events_url,
                result: verdict.map(|(_, status)| ListedResult {
                    verification: Verification {
                        status: status.clone(),
                    },
                }),
                prompt_preview: row
                    .prompt
                    .as_ref()
                    .map(|prompt| prompt.chars().take(PREVIEW).collect()),
            }
        })
        .collect();
    // Prompts are the user's own text: no cache may keep them.
    let headers = [(header::CACHE_CONTROL, "no-store")];
    Ok((
        headers,
        Json(TaskList {
            items,
            page: PageInfo {
                next_cursor: next,
                has_more,
            },
        }),
    ))
}
