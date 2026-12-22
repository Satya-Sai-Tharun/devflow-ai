//! Tasks. `transition` is the only code that writes `tasks.state`.

use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};

use super::events::{Actor, EventKind, Stage, append};
use super::{Store, new_id, now_ms};
use crate::error::{Error, ErrorCode};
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
#[derive(Debug, Clone, PartialEq, Eq)]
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
#[allow(dead_code)] // The runner of M4 task 4.1 is the first caller.
pub(crate) enum Holder<'a> {
    Runner(&'a str),
    Nobody,
}

pub(super) fn failed(_: sqlx::Error) -> Error {
    Error::internal("The database could not be read or written.")
}

fn refused(code: ErrorCode, message: &str, field: Option<&str>) -> Error {
    Error {
        code,
        message: message.into(),
        detail: field.map(Into::into),
    }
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

async fn read(db: &mut SqliteConnection, id: &str) -> Result<Task, Error> {
    let row = sqlx::query("SELECT * FROM tasks WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await
        .map_err(failed)?;
    let row = row.ok_or_else(|| refused(ErrorCode::NotFound, "There is no such task.", None))?;
    task_from(&row)
}

/// Moves a task to another state and records the event, inside the caller's transaction,
/// which must have begun with `BEGIN IMMEDIATE`. Nothing is written if it is refused.
/// `NeedsApproval -> Running` also needs the user's recorded decision: the caller checks it.
#[allow(dead_code)] // The runner of M4 task 4.1 is the first caller.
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
        let message = "Another DevFlow process is working on this task.";
        return Err(refused(ErrorCode::Conflict, message, None));
    }
    check_transition(old.state, to, outcome).map_err(|_| {
        let message = "The task changed, so this can no longer be done.";
        refused(ErrorCode::Conflict, message, None)
    })?;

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

impl Store {
    /// Stores a new task as `queued`, with its first event.
    pub async fn create_task(&self, new: NewTask) -> Result<Task, Error> {
        let invalid = |message, field| refused(ErrorCode::InvalidInput, message, Some(field));
        let title = title(&new.prompt)
            .filter(|_| new.prompt.chars().count() <= PROMPT_CHARS)
            .ok_or_else(|| invalid("Write a prompt of 1 to 20,000 characters.", "prompt"))?;
        if new.token_limit <= 0 {
            return Err(invalid("The token limit must be above 0.", "token_limit"));
        }
        if new.cost_limit_microusd.is_some_and(|limit| limit <= 0) {
            let message = "The cost limit must be above 0.";
            return Err(invalid(message, "cost_limit_microusd"));
        }

        let id = new_id();
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(failed)?;
        sqlx::query(
            "INSERT INTO tasks (id, project_id, parent_id, title, prompt, provider_id, model,
                                token_limit, cost_limit_microusd, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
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
                let message = "The project, provider or parent task does not exist.";
                refused(ErrorCode::NotFound, message, None)
            } else {
                failed(error)
            }
        })?;
        let created = EventKind::StatusChanged {
            from: None,
            to: State::Queued,
            reason: None,
        };
        append(&mut tx, &id, Actor::User, created).await?;
        let task = read(&mut tx, &id).await?;
        tx.commit().await.map_err(failed)?;
        Ok(task)
    }

    pub async fn task(&self, id: &str) -> Result<Task, Error> {
        let mut db = self.pool.acquire().await.map_err(failed)?;
        read(&mut db, id).await
    }

    /// Newest first, at most 100. `before` is the id of the last task of the page before.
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
