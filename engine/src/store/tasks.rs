//! Tasks. `transition` is the only code that writes `tasks.state`.

use std::path::PathBuf;

use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};

use super::approvals::supersede;
use super::events::{Actor, EventKind, Stage, append};
use super::providers::{conflict, failed, invalid, not_found};
use super::{Store, new_id, now_ms};
use crate::error::Error;
use crate::runner::{Continue, Ending};
use crate::task::{BlockReason, Outcome, State, TerminalReason, check_transition};

const TITLE_CHARS: usize = 80;
const PROMPT_CHARS: usize = 20_000;
const PAGE_MAX: u32 = 100;

#[derive(Debug, Clone)]
pub struct NewTask {
    pub project_id: String,
    pub parent_id: Option<String>,
    pub prompt: String,
    pub provider_id: String,
    pub model: String,
    pub token_limit: i64,
    pub cost_limit_microusd: Option<i64>,
}

/// A row of `tasks`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct Task {
    pub id: String,
    pub project_id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub prompt: String,
    /// `None` once the provider was deleted.
    pub provider_id: Option<String>,
    pub model: String,
    pub state: State,
    pub terminal_reason: Option<TerminalReason>,
    pub block_reason: Option<BlockReason>,
    pub stage: Option<Stage>,
    pub summary: Option<String>,
    pub base_commit: Option<String>,
    pub branch: Option<String>,
    pub worktree_path: Option<String>,
    pub token_limit: i64,
    pub cost_limit_microusd: Option<i64>,
    pub cancel_requested_at: Option<i64>,
    pub runner_id: Option<String>,
    pub heartbeat_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

/// Who is writing. A held task is written only by the runner that holds it.
pub(crate) enum Holder<'a> {
    Runner(&'a str),
    Nobody,
}

/// The first line that says something, cut between characters.
fn title(prompt: &str) -> Option<String> {
    let line = prompt
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let cut: String = line.chars().take(TITLE_CHARS).collect();
    Some(cut.trim_end().to_owned())
}

fn task_from(row: &SqliteRow) -> Result<Task, Error> {
    let text = |name: &str| row.try_get::<String, _>(name).map_err(failed);
    let maybe_text = |name: &str| row.try_get::<Option<String>, _>(name).map_err(failed);
    let number = |name: &str| row.try_get::<i64, _>(name).map_err(failed);
    let maybe_number = |name: &str| row.try_get::<Option<i64>, _>(name).map_err(failed);
    let unknown = || Error::internal("A stored task has a word this version does not know.");
    Ok(Task {
        id: text("id")?,
        project_id: text("project_id")?,
        parent_id: maybe_text("parent_id")?,
        title: text("title")?,
        prompt: text("prompt")?,
        provider_id: maybe_text("provider_id")?,
        model: text("model")?,
        state: State::parse(&text("state")?).ok_or_else(unknown)?,
        terminal_reason: maybe_text("terminal_reason")?
            .map(|word| TerminalReason::parse(&word).ok_or_else(unknown))
            .transpose()?,
        block_reason: maybe_text("block_reason")?
            .map(|word| BlockReason::parse(&word).ok_or_else(unknown))
            .transpose()?,
        stage: maybe_text("stage")?
            .map(|word| Stage::parse(&word).ok_or_else(unknown))
            .transpose()?,
        summary: maybe_text("summary")?,
        base_commit: maybe_text("base_commit")?,
        branch: maybe_text("branch")?,
        worktree_path: maybe_text("worktree_path")?,
        token_limit: number("token_limit")?,
        cost_limit_microusd: maybe_number("cost_limit_microusd")?,
        cancel_requested_at: maybe_number("cancel_requested_at")?,
        runner_id: maybe_text("runner_id")?,
        heartbeat_at: maybe_number("heartbeat_at")?,
        created_at: number("created_at")?,
        updated_at: number("updated_at")?,
        started_at: maybe_number("started_at")?,
        finished_at: maybe_number("finished_at")?,
    })
}

pub(super) async fn read(db: &mut SqliteConnection, id: &str) -> Result<Task, Error> {
    let row = sqlx::query("SELECT * FROM tasks WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(failed)?;
    task_from(&row.ok_or_else(|| not_found("task"))?)
}

/// Moves a task to another state and records the event, inside the caller's transaction,
/// which must have begun with `BEGIN IMMEDIATE`. Nothing is written if it is refused.
/// `NeedsApproval -> Running` also needs the user's recorded decision: the caller checks it.
pub(crate) async fn transition(
    tx: &mut SqliteConnection,
    task: &str,
    holder: Holder<'_>,
    to: State,
    outcome: Outcome,
    actor: Actor,
) -> Result<Task, Error> {
    let old = read(&mut *tx, task).await?;
    let holds = match holder {
        Holder::Runner(id) => old.runner_id.as_deref() == Some(id),
        Holder::Nobody => old.runner_id.is_none(),
    };
    if !holds {
        return Err(conflict("Another DevFlow process is working on this task."));
    }
    check_transition(old.state, to, outcome)
        .map_err(|_| conflict("The task changed, so this can no longer be done."))?;

    let (terminal, block) = match outcome {
        Outcome::None => (None, None),
        Outcome::Ended(reason) => (Some(reason.as_str()), None),
        Outcome::Blocked(reason) => (None, Some(reason.as_str())),
    };
    let running = to == State::Running;
    let ended = matches!(to, State::Completed | State::Failed | State::Cancelled);
    // Never earlier than the last write, even if the clock went backwards.
    let now = now_ms().max(old.updated_at);
    sqlx::query(
        "UPDATE tasks
         SET state = ?1, terminal_reason = ?2, block_reason = ?3, updated_at = ?4,
             started_at = coalesce(started_at, iif(?5, ?4, NULL)),
             finished_at = iif(?6, ?4, NULL),
             runner_id = iif(?5, runner_id, NULL),
             heartbeat_at = iif(?5, heartbeat_at, NULL)
         WHERE id = ?7",
    )
    .bind(to.as_str())
    .bind(terminal)
    .bind(block)
    .bind(now)
    .bind(running)
    .bind(ended)
    .bind(task)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    let event = EventKind::StatusChanged {
        from: Some(old.state),
        to,
        reason: terminal.or(block).map(Into::into),
    };
    append(&mut *tx, task, actor, event).await?;
    read(tx, task).await
}

/// A new `queued` task with its first event, and its id.
pub(super) async fn insert(tx: &mut SqliteConnection, new: NewTask) -> Result<String, Error> {
    let title = title(&new.prompt)
        .filter(|_| new.prompt.chars().count() <= PROMPT_CHARS)
        .ok_or_else(|| invalid("prompt", "Write a prompt of 1 to 20,000 characters."))?;
    if new.token_limit <= 0 {
        return Err(invalid("token_limit", "The token limit must be above 0."));
    }
    if new.cost_limit_microusd.is_some_and(|limit| limit <= 0) {
        let message = "The cost limit must be above 0.";
        return Err(invalid("cost_limit_microusd", message));
    }

    let id = new_id();
    sqlx::query(
        "INSERT INTO tasks (id, project_id, parent_id, title, prompt, provider_id, model,
                            token_limit, cost_limit_microusd, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, nullif(?6, ''), ?7, ?8, ?9, ?10, ?10)",
    )
    .bind(&id)
    .bind(new.project_id)
    .bind(new.parent_id)
    .bind(title)
    .bind(new.prompt)
    .bind(new.provider_id)
    .bind(new.model)
    .bind(new.token_limit)
    .bind(new.cost_limit_microusd)
    .bind(now_ms())
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        let missing = error
            .as_database_error()
            .is_some_and(|e| e.is_foreign_key_violation());
        if missing {
            not_found("project, provider or parent task")
        } else {
            failed(error)
        }
    })?;
    let created = EventKind::StatusChanged {
        from: None,
        to: State::Queued,
        reason: None,
    };
    append(tx, &id, Actor::User, created).await?;
    Ok(id)
}

impl Store {
    /// Stores a new task as `queued`, with its first event.
    pub async fn create_task(&self, new: NewTask) -> Result<Task, Error> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(failed)?;
        let id = insert(&mut tx, new).await?;
        let task = read(&mut tx, &id).await?;
        tx.commit().await.map_err(failed)?;
        Ok(task)
    }
    /// The one task whose id begins or ends with `short`.
    pub async fn find_task(&self, short: &str) -> Result<Task, Error> {
        let usable = !short.is_empty() && short.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM tasks
             WHERE ?2 AND (substr(id, 1, length(?1)) = ?1 OR substr(id, -length(?1)) = ?1)
             LIMIT 2",
        )
        .bind(short)
        .bind(usable)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        match ids.as_slice() {
            [id] => self.task(id).await,
            [] => Err(not_found("task")),
            _ => Err(conflict("More than one task has this id. Type more of it.")),
        }
    }

    pub async fn task(&self, id: &str) -> Result<Task, Error> {
        let mut db = self.pool.acquire().await.map_err(failed)?;
        read(&mut db, id).await
    }

    /// Newest first, at most 100. `before` is the id of the last task of the page before.
    /// How many tasks of each project wait for the user.
    pub async fn waiting(&self) -> Result<std::collections::HashMap<String, u32>, Error> {
        let rows: Vec<(String, u32)> = sqlx::query_as(
            "SELECT project_id, COUNT(*) FROM tasks
             WHERE state IN ('needs_approval', 'blocked') GROUP BY project_id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        Ok(rows.into_iter().collect())
    }

    pub async fn tasks(
        &self,
        project: Option<&str>,
        before: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Task>, Error> {
        // With no cursor, a position after every task.
        let (created_at, id) = match before {
            Some(id) => (self.task(id).await?.created_at, id),
            None => (i64::MAX, ""),
        };
        let query = match project {
            Some(project) => sqlx::query(
                "SELECT * FROM tasks WHERE project_id = ?4 AND (created_at, id) < (?1, ?2)
                 ORDER BY created_at DESC, id DESC LIMIT ?3",
            )
            .bind(created_at)
            .bind(id)
            .bind(limit.min(PAGE_MAX))
            .bind(project),
            None => sqlx::query(
                "SELECT * FROM tasks WHERE (created_at, id) < (?1, ?2)
                 ORDER BY created_at DESC, id DESC LIMIT ?3",
            )
            .bind(created_at)
            .bind(id)
            .bind(limit.min(PAGE_MAX)),
        };
        let rows = query.fetch_all(&self.pool).await.map_err(failed)?;
        rows.iter().map(task_from).collect()
    }
}

/// What the runner reads and writes (docs/AGENT_RUNTIME.md).
impl Store {
    async fn begin(&self) -> Result<sqlx::Transaction<'static, sqlx::Sqlite>, Error> {
        self.pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(failed)
    }

    /// Takes the oldest queued task for `runner`, when fewer than `most` are
    /// running. `only` limits it to one task.
    pub(crate) async fn claim_next(
        &self,
        runner: &str,
        only: Option<&str>,
        most: u32,
        held: &[String],
    ) -> Result<Option<Task>, Error> {
        // One transaction, so that two processes cannot take one task.
        let mut tx = self.begin().await?;
        let running: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM tasks WHERE state = 'running' AND runner_id IS NOT NULL",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(failed)?;
        let held = serde_json::json!(held).to_string();
        // One that an answer set running again, and that no runner holds yet.
        let waiting: Option<String> = sqlx::query_scalar(
            "SELECT id FROM tasks
             WHERE state = 'running' AND runner_id IS NULL AND (?1 IS NULL OR id = ?1)
             AND id NOT IN (SELECT value FROM json_each(?2))
             ORDER BY updated_at, id LIMIT 1",
        )
        .bind(only)
        .bind(&held)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failed)?;
        if running >= i64::from(most) {
            return Ok(None);
        }
        let id = match waiting {
            Some(id) => id,
            None => {
                let next: Option<String> = sqlx::query_scalar(
                    "SELECT id FROM tasks WHERE state = 'queued' AND (?1 IS NULL OR id = ?1)
                     AND id NOT IN (SELECT value FROM json_each(?2))
                     ORDER BY created_at, id LIMIT 1",
                )
                .bind(only)
                .bind(&held)
                .fetch_optional(&mut *tx)
                .await
                .map_err(failed)?;
                let Some(id) = next else { return Ok(None) };
                transition(
                    &mut tx,
                    &id,
                    Holder::Nobody,
                    State::Running,
                    Outcome::None,
                    Actor::System,
                )
                .await?;
                id
            }
        };
        sqlx::query("UPDATE tasks SET runner_id = ?, heartbeat_at = ? WHERE id = ?")
            .bind(runner)
            .bind(now_ms())
            .bind(&id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        let task = read(&mut tx, &id).await?;
        tx.commit().await.map_err(failed)?;
        Ok(Some(task))
    }

    pub(crate) async fn heartbeat(&self, id: &str, runner: &str) -> Result<(), Error> {
        sqlx::query("UPDATE tasks SET heartbeat_at = ? WHERE id = ? AND runner_id = ?")
            .bind(now_ms())
            .bind(id)
            .bind(runner)
            .execute(&self.pool)
            .await
            .map_err(failed)?;
        Ok(())
    }

    /// Pauses the tasks whose runner was last heard of before `before`.
    pub(crate) async fn interrupt_stale(&self, before: i64) -> Result<(), Error> {
        let mut tx = self.begin().await?;
        let stale: Vec<(String, String)> = sqlx::query_as(
            "SELECT id, runner_id FROM tasks
             WHERE state = 'running' AND runner_id IS NOT NULL AND coalesce(heartbeat_at, 0) < ?",
        )
        .bind(before)
        .fetch_all(&mut *tx)
        .await
        .map_err(failed)?;
        for (id, runner) in stale {
            transition(
                &mut tx,
                &id,
                Holder::Runner(&runner),
                State::Blocked,
                Outcome::Blocked(BlockReason::Interrupted),
                Actor::System,
            )
            .await?;
        }
        tx.commit().await.map_err(failed)
    }

    /// Records how the work on a task ended. Nothing is written when `runner`
    /// no longer holds it.
    pub(crate) async fn end_run(
        &self,
        id: &str,
        runner: &str,
        ending: Ending,
    ) -> Result<(), Error> {
        let mut tx = self.begin().await?;
        let task = read(&mut tx, id).await?;
        if task.runner_id.as_deref() != Some(runner) || task.state != State::Running {
            return Ok(());
        }
        // A cancel that was asked for wins: the work has stopped now.
        let ending = match task.cancel_requested_at {
            Some(_) => Ending::Cancelled,
            None => ending,
        };
        let (to, outcome, actor) = match ending {
            Ending::Finished(reason) => {
                let to = match reason {
                    TerminalReason::CompletedVerified | TerminalReason::CompletedPartial => {
                        State::Completed
                    }
                    TerminalReason::CancelledByRequest => State::Cancelled,
                    _ => State::Failed,
                };
                (to, Outcome::Ended(reason), Actor::System)
            }
            Ending::Blocked(reason) => (State::Blocked, Outcome::Blocked(reason), Actor::System),
            Ending::Waiting => (State::NeedsApproval, Outcome::None, Actor::System),
            Ending::Cancelled => (
                State::Cancelled,
                Outcome::Ended(TerminalReason::CancelledByRequest),
                Actor::User,
            ),
        };
        transition(&mut tx, id, Holder::Runner(runner), to, outcome, actor).await?;
        tx.commit().await.map_err(failed)
    }

    /// Cancels at once when nobody works on the task, and otherwise asks whoever does.
    pub(crate) async fn request_cancel(&self, id: &str) -> Result<Task, Error> {
        let mut tx = self.begin().await?;
        let task = read(&mut tx, id).await?;
        if matches!(
            task.state,
            State::Completed | State::Failed | State::Cancelled
        ) {
            return Err(conflict("The task has already ended."));
        }
        supersede(&mut tx, id).await?;
        let task = if task.runner_id.is_none() {
            transition(
                &mut tx,
                id,
                Holder::Nobody,
                State::Cancelled,
                Outcome::Ended(TerminalReason::CancelledByRequest),
                Actor::User,
            )
            .await?
        } else {
            sqlx::query(
                "UPDATE tasks SET cancel_requested_at = coalesce(cancel_requested_at, ?)
                 WHERE id = ?",
            )
            .bind(now_ms())
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
            read(&mut tx, id).await?
        };
        tx.commit().await.map_err(failed)?;
        Ok(task)
    }

    /// Queues a blocked task again, with what the user changed.
    pub(crate) async fn resume(&self, id: &str, change: Continue) -> Result<Task, Error> {
        if change.token_limit.is_some_and(|limit| limit <= 0) {
            return Err(invalid("token_limit", "The token limit must be above 0."));
        }
        if change.cost_limit_microusd.flatten().is_some_and(|l| l <= 0) {
            let message = "The cost limit must be above 0.";
            return Err(invalid("cost_limit_microusd", message));
        }
        let mut tx = self.begin().await?;
        transition(
            &mut tx,
            id,
            Holder::Nobody,
            State::Queued,
            Outcome::None,
            Actor::User,
        )
        .await?;
        sqlx::query(
            "UPDATE tasks SET token_limit = coalesce(?1, token_limit),
                 cost_limit_microusd = iif(?2, ?3, cost_limit_microusd),
                 provider_id = coalesce(?4, provider_id), model = coalesce(?5, model),
                 cancel_requested_at = NULL
             WHERE id = ?6",
        )
        .bind(change.token_limit)
        .bind(change.cost_limit_microusd.is_some())
        .bind(change.cost_limit_microusd.flatten())
        .bind(change.provider_id)
        .bind(change.model)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
        let task = read(&mut tx, id).await?;
        tx.commit().await.map_err(failed)?;
        Ok(task)
    }

    /// Every folder under `worktrees` that a task may use.
    pub(crate) async fn worktree_folders(&self, worktrees: PathBuf) -> Result<Vec<PathBuf>, Error> {
        let rows: Vec<(String, Option<String>)> =
            sqlx::query_as("SELECT id, worktree_path FROM tasks")
                .fetch_all(&self.pool)
                .await
                .map_err(failed)?;
        // Also by id: a folder exists before its path is saved.
        Ok(rows
            .into_iter()
            .flat_map(|(id, path)| [Some(worktrees.join(id)), path.map(PathBuf::from)])
            .flatten()
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use crate::store::EventKind;
    use crate::store::events::tests::open;
    use crate::task::{BlockReason, TerminalReason};

    async fn change(
        store: &Store,
        task: &str,
        holder: Holder<'_>,
        to: State,
        outcome: Outcome,
    ) -> Result<Task, Error> {
        let mut tx = store.pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
        let result = transition(&mut tx, task, holder, to, outcome, Actor::System).await;
        // Committed even after an error: a refusal must not rely on the caller's rollback.
        tx.commit().await.unwrap();
        result
    }

    /// Puts a queued task into `running`, held by `runner`.
    async fn run_as(store: &Store, task: &str, runner: &str) -> Task {
        change(store, task, Holder::Nobody, State::Running, Outcome::None)
            .await
            .unwrap();
        sqlx::query("UPDATE tasks SET runner_id = ?, heartbeat_at = 1 WHERE id = ?")
            .bind(runner)
            .bind(task)
            .execute(&store.pool)
            .await
            .unwrap();
        store.task(task).await.unwrap()
    }

    #[tokio::test]
    async fn an_illegal_transition_writes_nothing() {
        let (_tmp, _dir, store, task) = open().await;
        let outcome = Outcome::Ended(TerminalReason::CompletedVerified);

        let error = change(&store, &task.id, Holder::Nobody, State::Completed, outcome)
            .await
            .err()
            .unwrap();

        assert_eq!(error.code, ErrorCode::Conflict);
        assert_eq!(store.task(&task.id).await.unwrap(), task);
        assert_eq!(store.events_after(&task.id, 0).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn another_runner_cannot_write() {
        let (_tmp, _dir, store, task) = open().await;
        let held = run_as(&store, &task.id, "a").await;

        for holder in [Holder::Runner("b"), Holder::Nobody] {
            let outcome = Outcome::Blocked(BlockReason::Interrupted);
            let error = change(&store, &task.id, holder, State::Blocked, outcome)
                .await
                .err()
                .unwrap();
            assert_eq!(error.code, ErrorCode::Conflict);
        }

        assert_eq!(store.task(&task.id).await.unwrap(), held);
        assert_eq!(store.events_after(&task.id, 0).await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn leaving_running_lets_go_of_the_claim() {
        let (_tmp, _dir, store, task) = open().await;
        let held = run_as(&store, &task.id, "a").await;
        assert_eq!(held.runner_id.as_deref(), Some("a"));
        assert!(held.started_at.is_some());
        let outcome = Outcome::Blocked(BlockReason::Interrupted);

        let blocked = change(
            &store,
            &task.id,
            Holder::Runner("a"),
            State::Blocked,
            outcome,
        )
        .await
        .unwrap();

        assert_eq!(
            (blocked.runner_id.as_deref(), blocked.heartbeat_at),
            (None, None)
        );
        assert_eq!(blocked.block_reason, Some(BlockReason::Interrupted));
        assert_eq!(blocked.finished_at, None);
        assert_eq!(store.task(&task.id).await.unwrap(), blocked);
        let events = store.events_after(&task.id, 2).await.unwrap();
        assert_eq!(
            events[0].kind,
            EventKind::StatusChanged {
                from: Some(State::Running),
                to: State::Blocked,
                reason: Some("interrupted".into()),
            }
        );
    }

    #[tokio::test]
    async fn times_never_go_backwards() {
        let (_tmp, _dir, store, task) = open().await;
        // As if the clock had been far ahead when the task was last written.
        let later = task.updated_at + 1_000_000;
        sqlx::query("UPDATE tasks SET updated_at = ? WHERE id = ?")
            .bind(later)
            .bind(&task.id)
            .execute(&store.pool)
            .await
            .unwrap();
        let outcome = Outcome::Ended(TerminalReason::CancelledByRequest);

        let ended = change(&store, &task.id, Holder::Nobody, State::Cancelled, outcome)
            .await
            .unwrap();

        assert_eq!((ended.updated_at, ended.finished_at), (later, Some(later)));
        assert_eq!(
            ended.terminal_reason,
            Some(TerminalReason::CancelledByRequest)
        );
        assert_eq!(store.events_after(&task.id, 1).await.unwrap()[0].at, later);
    }
}
