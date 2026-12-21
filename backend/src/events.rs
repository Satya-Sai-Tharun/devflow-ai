//! Task event stream over SSE (docs/API_CONTRACTS.md section 7). It reads stored
//! `task_events` and polls PostgreSQL for new ones, so restarts and replicas need nothing.
use std::time::Instant;

use crate::http::Limits;
use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Extension;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

use crate::auth::Principal;
use crate::error::ApiError;
use crate::schema::ErrorReply;
use crate::tasks::{public, readable};

/// Proposed: open streams per API process; one more is refused, not queued.
pub const STREAM_LIMIT: usize = 100;
/// Proposed: open streams per user per API process, so one user cannot take every slot.
pub const USER_STREAM_LIMIT: usize = 10;
/// Proposed: how often an open stream re-checks its grant and looks for new events.
const POLL: Duration = Duration::from_secs(1);
const HEARTBEAT: Duration = Duration::from_secs(15);
const BATCH: usize = 100;

/// The stream slots shared by one router: one cap per process and one per user.
#[derive(Clone)]
pub struct Slots {
    all: Arc<Semaphore>,
    users: Arc<Mutex<HashMap<i64, usize>>>,
}

pub fn slots() -> Slots {
    Slots {
        all: Arc::new(Semaphore::new(STREAM_LIMIT)),
        users: Arc::default(),
    }
}

impl Slots {
    /// A refused stream is not queued.
    fn take(&self, user: i64) -> Result<Slot, ApiError> {
        let all = self.all.clone().try_acquire_owned();
        let all = all.map_err(|_| ApiError::UNAVAILABLE)?;
        let mut users = self.users.lock().unwrap_or_else(PoisonError::into_inner);
        let open = users.entry(user).or_default();
        if *open >= USER_STREAM_LIMIT {
            return Err(ApiError::UNAVAILABLE);
        }
        *open += 1;
        Ok(Slot {
            _all: all,
            users: self.users.clone(),
            user,
        })
    }
}

/// One stream's share of both caps. Dropping the stream drops it and frees both.
struct Slot {
    _all: OwnedSemaphorePermit,
    users: Arc<Mutex<HashMap<i64, usize>>>,
    user: i64,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut users = self.users.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(open) = users.get_mut(&self.user) {
            *open -= 1;
            if *open == 0 {
                users.remove(&self.user);
            }
        }
    }
}

/// One open stream. It holds no database connection between polls.
struct Live {
    pool: PgPool,
    principal: Principal,
    path_id: String,
    task: Uuid,
    cursor: i64,
    queue: VecDeque<Event>,
    /// The last stage this stream told its client.
    stage: Option<String>,
    hurry: bool,
    done: bool,
    /// The stream ends here; the client reconnects, and is authorized again.
    until: Instant,
    _slot: Slot,
}

#[utoipa::path(
    get, operation_id = "follow_task", path = "/api/v1/tasks/{task_id}/events", summary = "Follow a task (server-sent events)",
    params(("task_id" = String, Path), ("Last-Event-ID" = Option<i64>, Header), ("last_event_id" = Option<i64>, Query)),
    responses((status = 200, content_type = "text/event-stream", body = String, description = "See docs/API_CONTRACTS.md section 7"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn stream(
    principal: Principal,
    State(pool): State<PgPool>,
    Extension(slots): Extension<Slots>,
    Extension(limits): Extension<Limits>,
    Path(path_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let row = readable(&pool, &principal, &path_id).await?;
    let slot = slots.take(principal.user_id)?;
    // Sent at connect only, not stored, so no `id` (ADR 0015): `devflow watch` still
    // ends on the stored terminal event.
    let snapshot = crate::tasks::snapshot(&pool, &row).await?;
    let snapshot = serde_json::to_value(snapshot).map_err(|_| ApiError::INTERNAL)?;
    let newest: i64 = sqlx::query_scalar(
        "SELECT coalesce(max(e.seq), 0) FROM task_events e \
         JOIN tasks t ON t.id = e.task_id WHERE t.public_id = $1",
    )
    .bind(row.public_id)
    .fetch_one(&pool)
    .await?;

    let mut queue = VecDeque::from([notice(row.public_id, "task.snapshot", snapshot)]);
    // The header wins; the query parameter is for clients that cannot set one.
    let resume = match headers.get("last-event-id") {
        Some(value) => Some(value.to_str().unwrap_or_default()),
        None => query.get("last_event_id").map(String::as_str),
    };
    let cursor = match resume {
        None => 0,
        Some(value) => {
            let resume = value.parse::<i64>().ok();
            match resume.filter(|seq| (0..=newest).contains(seq)) {
                Some(seq) => seq,
                // Never a guess: continue live from the present.
                None => {
                    let reason = json!({"reason": "unknown_event_id"});
                    queue.push_back(notice(row.public_id, "snapshot_required", reason));
                    newest
                }
            }
        }
    };
    let live = Live {
        pool,
        principal,
        path_id,
        task: row.public_id,
        cursor,
        queue,
        stage: row.stage.clone(),
        hurry: true,
        done: false,
        until: Instant::now() + limits.stream_lifetime,
        _slot: slot,
    };
    let events = futures_util::stream::unfold(live, next);
    let sse = Sse::new(events).keep_alive(KeepAlive::new().interval(HEARTBEAT).text("keepalive"));
    let headers = [
        (header::CACHE_CONTROL, "no-store"),
        (header::HeaderName::from_static("x-accel-buffering"), "no"),
    ];
    Ok((headers, sse).into_response())
}

async fn next(mut live: Live) -> Option<(Result<Event, Infallible>, Live)> {
    loop {
        if let Some(event) = live.queue.pop_front() {
            return Some((Ok(event), live));
        }
        if live.done {
            return None;
        }
        if Instant::now() >= live.until {
            let payload = json!({
                "code": "stream_expired",
                "message": "This stream reached its maximum age; reconnect to continue.",
                "retryable": true,
            });
            live.queue
                .push_back(notice(live.task, "task.stream_error", payload));
            live.done = true;
            continue;
        }
        if !live.hurry {
            tokio::time::sleep(POLL).await;
        }
        if let Err(error) = live.poll().await {
            let payload = json!({
                "code": error.code,
                "message": error.message,
                "retryable": error.retryable,
            });
            live.queue
                .push_back(notice(live.task, "task.stream_error", payload));
            live.done = true;
        }
    }
}

impl Live {
    /// Re-authorizes, then reads new events. The state is read first: a terminal state
    /// commits with its events, so they are all visible to the read that follows.
    async fn poll(&mut self) -> Result<(), ApiError> {
        self.principal.revalidate(&self.pool).await?;
        let row = readable(&self.pool, &self.principal, &self.path_id).await?;
        let terminal =
            crate::task::State::parse(&row.state).is_some_and(crate::task::State::is_terminal);
        let rows: Vec<(i64, String, sqlx::types::Json<Value>)> = sqlx::query_as(
            "SELECT e.seq, e.event_type, \
                 coalesce(e.payload, '{}') \
                 || CASE WHEN e.event_type = 'task.status_changed' THEN jsonb_build_object( \
                     'from_status', e.from_state, 'to_status', e.to_state, 'actor', e.actor, \
                     'attempt', e.attempt, 'reason', e.reason) ELSE '{}' END \
                 || jsonb_build_object('schema_version', e.schema_version, 'event', e.event_type, \
                     'task_id', $3::text, 'event_id', e.seq, 'seq', e.seq, 'occurred_at', \
                     to_char(e.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')) \
             FROM task_events e JOIN tasks t ON t.id = e.task_id \
             WHERE t.public_id = $1 AND e.seq > $2 ORDER BY e.seq LIMIT $4",
        )
        .bind(self.task)
        .bind(self.cursor)
        .bind(public("task_", self.task))
        .bind(BATCH as i64)
        .fetch_all(&self.pool)
        .await?;
        // Before the stored events, so a stream never ends on progress.
        if row.stage != self.stage {
            self.stage = row.stage.clone();
            if let Some(stage) = row.stage {
                let payload = json!({"stage": stage});
                self.queue
                    .push_back(notice(self.task, "task.progress", payload));
            }
        }
        self.hurry = rows.len() == BATCH;
        self.done = terminal && !self.hurry;
        for (seq, kind, data) in rows {
            self.cursor = seq;
            let event = Event::default().id(seq.to_string()).event(kind);
            self.queue.push_back(event.data(data.0.to_string()));
        }
        Ok(())
    }
}

/// A transport notice: not stored, so it has no `id`, `event_id` or `seq` (ADR 0015).
fn notice(task: Uuid, kind: &'static str, mut payload: Value) -> Event {
    payload["schema_version"] = json!(1);
    payload["event"] = json!(kind);
    payload["task_id"] = json!(public("task_", task));
    payload["occurred_at"] = json!(utc(SystemTime::now()));
    Event::default().event(kind).data(payload.to_string())
}

/// `YYYY-MM-DDTHH:MM:SS.mmmZ` (days to civil date: Howard Hinnant's algorithm).
fn utc(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        since.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_formats_iso_8601() {
        let at =
            |secs: u64, millis: u64| utc(UNIX_EPOCH + Duration::from_millis(secs * 1000 + millis));
        assert_eq!(at(0, 0), "1970-01-01T00:00:00.000Z");
        assert_eq!(at(951_782_400, 5), "2000-02-29T00:00:00.005Z");
        assert_eq!(at(1_767_225_599, 999), "2025-12-31T23:59:59.999Z");
    }
}
