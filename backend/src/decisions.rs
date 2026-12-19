//! Cancellation and approval (docs/API_CONTRACTS.md sections 5 and 6).
//! Both lock the task row first; anything else that writes a task's events must do the same.
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State as AppState};
use axum::http::{HeaderMap, StatusCode, header};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::auth::Principal;
use crate::error::ApiError;
use crate::extract::JsonBody;
use crate::schema::{CancelAccepted, Decided, DecidedApproval, ErrorReply};
use crate::task::{State, TerminalReason, transition};
use crate::tasks::{DISPATCH_ATTEMPTS, cancellation, find, parse, public};

/// Proposed bound for a human-written reason.
const REASON_LIMIT: usize = 500;

/// A task this user may act on, locked until the transaction ends.
struct Locked {
    id: i64,
    public_id: Uuid,
    state: State,
    cancel_requested: bool,
    attempt: i32,
    /// The acting user's external ID, `principal_<hex>`.
    actor: String,
}

async fn lock(conn: &mut PgConnection, user: i64, task: &str) -> Result<Locked, ApiError> {
    let public_id = parse(task, "task_").ok_or(ApiError::NOT_FOUND)?;
    let (id, state, cancel_requested, attempt, role, actor): (
        i64,
        String,
        bool,
        i32,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT t.id, t.state, t.cancel_requested_at IS NOT NULL, t.attempt_count, m.role, \
                    'principal_' || replace(u.public_id::text, '-', '') \
             FROM tasks t \
             JOIN workspace_members m ON m.workspace_id = t.workspace_id AND m.user_id = $1 \
             JOIN users u ON u.id = m.user_id \
             WHERE t.public_id = $2 FOR UPDATE OF t",
    )
    .bind(user)
    .bind(public_id)
    .fetch_optional(conn)
    .await?
    .ok_or(ApiError::NOT_FOUND)?;
    if role == "viewer" {
        return Err(ApiError::FORBIDDEN);
    }
    Ok(Locked {
        id,
        public_id,
        state: State::parse(&state).ok_or(ApiError::INTERNAL)?,
        cancel_requested,
        attempt,
        actor,
    })
}

async fn event(
    conn: &mut PgConnection,
    task: &Locked,
    kind: &'static str,
    change: Option<(State, State)>,
    reason: Option<&str>,
    payload: Value,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO task_events (task_id, seq, event_type, actor, from_state, to_state, payload, reason, attempt) \
         SELECT $1, coalesce(max(seq), 0) + 1, $2, $3, $4, $5, $6, $7, $8 \
         FROM task_events WHERE task_id = $1",
    )
    .bind(task.id)
    .bind(kind)
    .bind(&task.actor)
    .bind(change.map(|(from, _)| from.as_str()))
    .bind(change.map(|(_, to)| to.as_str()))
    .bind(sqlx::types::Json(payload))
    .bind(reason)
    .bind(task.attempt)
    .execute(conn)
    .await?;
    Ok(())
}

/// Moves the locked task and records the history row and status event with it.
async fn advance(
    conn: &mut PgConnection,
    user: i64,
    task: &Locked,
    to: State,
    reason: Option<TerminalReason>,
    why: &'static str,
) -> Result<(), ApiError> {
    transition(task.state, to, reason).map_err(|_| ApiError::INTERNAL)?;
    sqlx::query(
        "UPDATE tasks SET state = $2, terminal_reason = $3, \
             finished_at = CASE WHEN $2 IN ('completed', 'failed', 'cancelled') THEN now() END, \
             state_changed_at = now(), updated_at = now(), version = version + 1 \
         WHERE id = $1",
    )
    .bind(task.id)
    .bind(to.as_str())
    .bind(reason.map(TerminalReason::as_str))
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT INTO task_transitions (task_id, attempt_id, from_state, to_state, actor_type, actor_id, reason) \
         SELECT id, current_attempt_id, $2, $3, 'user', $4, $5 FROM tasks WHERE id = $1",
    )
    .bind(task.id)
    .bind(task.state.as_str())
    .bind(to.as_str())
    .bind(user)
    .bind(why)
    .execute(&mut *conn)
    .await?;
    // The worker leaves the attempt of a paused task open; ending the task closes it.
    if to.is_terminal() {
        sqlx::query(
            "UPDATE task_attempts SET ended_at = now(), outcome = $2, error_code = $3 \
             WHERE task_id = $1 AND ended_at IS NULL",
        )
        .bind(task.id)
        // `task_attempts` says `succeeded` where the task says `completed`.
        .bind(if to == State::Completed {
            "succeeded"
        } else {
            to.as_str()
        })
        .bind(reason.map(TerminalReason::as_str))
        .execute(&mut *conn)
        .await?;
    }
    let change = Some((task.state, to));
    event(
        conn,
        task,
        "task.status_changed",
        change,
        Some(why),
        json!({}),
    )
    .await
}

async fn audit(
    conn: &mut PgConnection,
    user: i64,
    task: &Locked,
    action: &'static str,
    approval: Option<(i64, Value)>,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO audit_events (actor_type, actor_id, action, target_type, target_id, task_id, outcome, payload, correlation_id) \
         VALUES ('user', $1, $2, $3, $4, $5, 'success', $6, $7)",
    )
    .bind(user)
    .bind(action)
    .bind(if approval.is_some() { "approval" } else { "task" })
    .bind(approval.as_ref().map_or(task.id, |(id, _)| *id))
    .bind(task.id)
    .bind(approval.map(|(_, payload)| sqlx::types::Json(payload)))
    .bind(crate::error::current_request_id())
    .execute(conn)
    .await?;
    Ok(())
}

async fn intent(
    conn: &mut PgConnection,
    task: &Locked,
    kind: &'static str,
) -> Result<(), ApiError> {
    sqlx::query("INSERT INTO outbox (task_id, intent_type, max_attempts) VALUES ($1, $2, $3)")
        .bind(task.id)
        .bind(kind)
        .bind(DISPATCH_ATTEMPTS)
        .execute(conn)
        .await?;
    Ok(())
}

fn check_reason(reason: Option<&str>) -> Result<(), ApiError> {
    match reason {
        Some(text) if text.chars().count() > REASON_LIMIT => {
            Err(ApiError::invalid("reason must be at most 500 characters."))
        }
        _ => Ok(()),
    }
}

#[derive(Deserialize, Default, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CancelRequest {
    reason: Option<String>,
}

/// The body is optional, so it is read by hand. The JSON content type is not: it makes a
/// cross-origin browser ask permission first, which `SameSite` alone does not do.
fn cancel_body(headers: &HeaderMap, body: &Bytes) -> Result<CancelRequest, ApiError> {
    let json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"));
    if !json {
        return Err(ApiError::MEDIA_TYPE);
    }
    if body.is_empty() {
        return Ok(CancelRequest::default());
    }
    let request: CancelRequest = serde_json::from_slice(body).map_err(|_| ApiError::MALFORMED)?;
    check_reason(request.reason.as_deref())?;
    Ok(request)
}

/// A running task is only asked to stop. Any other live task has no worker, so it is
/// cancelled here (ADR 0015).
#[utoipa::path(
    post, operation_id = "cancel_task", path = "/api/v1/tasks/{task_id}/cancel", summary = "Request cancellation",
    request_body(content = CancelRequest, description = "May be empty; the JSON content type is required"),
    params(("task_id" = String, Path)),
    responses((status = 202, body = CancelAccepted, description = "Recorded"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn cancel(
    principal: Principal,
    AppState(pool): AppState<PgPool>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<CancelAccepted>), ApiError> {
    let request = cancel_body(&headers, &body)?;
    let user = principal.user_id;
    let mut tx = pool.begin().await?;
    let task = lock(&mut tx, user, &id).await?;
    if task.state.is_terminal() {
        return Err(ApiError::TASK_TERMINAL.at(task.state));
    }

    // A repeated request on a running task changes nothing.
    if task.state != State::Running || !task.cancel_requested {
        let (requested_at, now): (String, String) = sqlx::query_as(
            "UPDATE tasks SET cancel_requested_at = coalesce(cancel_requested_at, now()), \
                 cancel_requested_by = coalesce(cancel_requested_by, $2), \
                 updated_at = now(), version = version + 1 WHERE id = $1 \
             RETURNING to_char(cancel_requested_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
                 to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')",
        )
        .bind(task.id)
        .bind(user)
        .fetch_one(&mut *tx)
        .await?;
        let kind = "task.cancellation_requested";
        let payload = json!({
            "requested_at": requested_at,
            "requested_by": task.actor,
            "reason": request.reason,
        });
        event(&mut tx, &task, kind, None, None, payload).await?;
        audit(&mut tx, user, &task, kind, None).await?;
        if task.state == State::Running {
            intent(&mut tx, &task, "cancel").await?;
        } else {
            let reason = Some(TerminalReason::CancelledByRequest);
            let why = "cancelled_by_request";
            advance(&mut tx, user, &task, State::Cancelled, reason, why).await?;
            let payload = json!({"confirmed_at": now, "actor": task.actor});
            event(&mut tx, &task, "task.cancelled", None, Some(why), payload).await?;
            sqlx::query(
                "DELETE FROM outbox WHERE task_id = $1 AND status IN ('pending', 'claimed')",
            )
            .bind(task.id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE approvals SET decision = 'superseded', decided_at = now(), decided_by = $2 \
                 WHERE task_id = $1 AND decision IS NULL AND expired_at IS NULL",
            )
            .bind(task.id)
            .bind(user)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;

    let row = find(&pool, user, task.public_id).await?;
    let body = CancelAccepted {
        task_id: public("task_", row.public_id),
        cancellation: cancellation(&row),
        status: row.state,
    };
    Ok((StatusCode::ACCEPTED, Json(body)))
}

#[derive(Deserialize, Clone, Copy, PartialEq, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Approve,
    Reject,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalRequest {
    approval_id: String,
    decision: Decision,
    reason: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Gate {
    id: i64,
    decision: Option<String>,
    live: bool,
    scope: sqlx::types::Json<Value>,
    decided_at: Option<String>,
    decided_by: Option<String>,
}

/// Found only under its own task, so one task's URL cannot decide another's gate.
async fn find_gate(
    conn: &mut PgConnection,
    task: i64,
    approval: Uuid,
) -> Result<Option<Gate>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT a.id, a.decision, a.expired_at IS NULL AND a.expires_at > now() AS live, \
                a.requested_scope AS scope, \
                to_char(a.decided_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') AS decided_at, \
                'principal_' || replace(u.public_id::text, '-', '') AS decided_by \
         FROM approvals a LEFT JOIN users u ON u.id = a.decided_by \
         WHERE a.task_id = $1 AND a.public_id = $2",
    )
    .bind(task)
    .bind(approval)
    .fetch_optional(conn)
    .await?)
}

#[utoipa::path(
    post, operation_id = "decide_approval", path = "/api/v1/tasks/{task_id}/approval", summary = "Approve or reject a pending step",
    request_body = ApprovalRequest,
    params(("task_id" = String, Path)),
    responses((status = 200, body = Decided, description = "The recorded decision"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn approve(
    principal: Principal,
    AppState(pool): AppState<PgPool>,
    Path(id): Path<String>,
    JsonBody(request): JsonBody<ApprovalRequest>,
) -> Result<Json<Decided>, ApiError> {
    check_reason(request.reason.as_deref())?;
    let approval = parse(&request.approval_id, "appr_");
    let (stored, word) = match request.decision {
        Decision::Approve => ("approved", "approve"),
        Decision::Reject => ("rejected", "reject"),
    };
    let user = principal.user_id;
    let mut tx = pool.begin().await?;
    let mut task = lock(&mut tx, user, &id).await?;
    let gate = match approval {
        Some(approval) => find_gate(&mut tx, task.id, approval).await?,
        None => None,
    };

    // A retry of the recorded decision is answered first, even once the task is terminal.
    let replay = gate
        .as_ref()
        .is_some_and(|gate| gate.decision.as_deref() == Some(stored));
    let mut decided = None;
    if !replay {
        if task.state.is_terminal() {
            return Err(ApiError::TASK_TERMINAL.at(task.state));
        }
        let pending = gate.is_some_and(|gate| gate.decision.is_none() && gate.live);
        let Some(approval) = approval.filter(|_| pending && task.state == State::NeedsApproval)
        else {
            return Err(ApiError::APPROVAL_NOT_PENDING.at(task.state));
        };
        // Guarded here too, so a writer that skips the task lock still cannot decide twice.
        let updated = sqlx::query(
            "UPDATE approvals SET decision = $2, decided_by = $3, decided_at = now(), \
                 decision_reason = $4 \
             WHERE public_id = $1 AND decision IS NULL AND expired_at IS NULL AND expires_at > now()",
        )
        .bind(approval)
        .bind(stored)
        .bind(user)
        .bind(&request.reason)
        .execute(&mut *tx)
        .await?;
        if updated.rows_affected() != 1 {
            return Err(ApiError::APPROVAL_NOT_PENDING.at(task.state));
        }
        decided = Some(approval);
    }

    let gate = match approval {
        Some(approval) => find_gate(&mut tx, task.id, approval).await?,
        None => None,
    };
    let gate = gate.ok_or(ApiError::INTERNAL)?;
    if decided.is_some() {
        let mut payload = json!({
            "approval_id": request.approval_id,
            "decided_at": gate.decided_at,
            "decided_by": gate.decided_by,
            "scope": gate.scope.0,
        });
        let record = json!({
            "approval_id": request.approval_id,
            "decision": word,
            "scope": gate.scope.0,
        });
        audit(
            &mut tx,
            user,
            &task,
            "approval.decided",
            Some((gate.id, record)),
        )
        .await?;
        match request.decision {
            Decision::Approve => {
                let why = "approval_granted";
                advance(&mut tx, user, &task, State::Running, None, why).await?;
                event(&mut tx, &task, "approval.granted", None, None, payload).await?;
                intent(&mut tx, &task, "resume").await?;
                task.state = State::Running;
            }
            Decision::Reject => {
                let reason = Some(TerminalReason::ApprovalRejected);
                let why = "approval_rejected";
                advance(&mut tx, user, &task, State::Failed, reason, why).await?;
                payload["reason"] = json!(request.reason);
                event(&mut tx, &task, "approval.rejected", None, None, payload).await?;
                let failed = json!({
                    "finished_at": gate.decided_at,
                    "code": why,
                    "message": "The approval was rejected.",
                    "attempt": task.attempt,
                });
                event(&mut tx, &task, "task.failed", None, Some(why), failed).await?;
                task.state = State::Failed;
            }
        }
    }
    tx.commit().await?;
    Ok(Json(Decided {
        task_id: public("task_", task.public_id),
        status: task.state.as_str().to_owned(),
        approval: DecidedApproval {
            approval_id: request.approval_id,
            decision: word,
            decided_at: gate.decided_at,
            decided_by: gate.decided_by,
            scope: gate.scope.0,
        },
    }))
}
