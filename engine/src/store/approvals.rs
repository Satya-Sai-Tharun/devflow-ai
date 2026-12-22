//! Questions to the user about commands, and their answers. One open question a
//! task, decided once.

use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};

use super::events::{Actor, EventKind, append};
use super::messages::StoredCall;
use super::providers::{conflict, failed, not_found};
use super::tasks::{Holder, transition};
use super::{Store, new_id, now_ms};
use crate::error::Error;
use crate::runner::{Claim, Decision};
use crate::task::{Outcome, State, TerminalReason};

/// Nobody deciding for this long fails the task (SPEC.md section 3).
const WAIT_MS: i64 = 7 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct Approval {
    pub id: String,
    pub task_id: String,
    pub action: String,
    /// The exact command.
    pub detail: String,
    pub requested_at: i64,
    pub expires_at: i64,
}

/// What the user decided about one call. `None` while it is open.
pub(crate) struct Answer {
    pub detail: String,
    pub decision: Option<String>,
}

fn approval(row: &SqliteRow) -> Result<Approval, Error> {
    let text = |name: &str| row.try_get::<String, _>(name).map_err(failed);
    Ok(Approval {
        id: text("id")?,
        task_id: text("task_id")?,
        action: text("action")?,
        detail: text("detail")?,
        requested_at: row.try_get("requested_at").map_err(failed)?,
        expires_at: row.try_get("expires_at").map_err(failed)?,
    })
}

/// The open question of a task that will not be answered any more.
pub(crate) async fn supersede(tx: &mut SqliteConnection, task: &str) -> Result<(), Error> {
    sqlx::query(
        "UPDATE approvals SET decision = 'superseded', decided_at = ?
         WHERE task_id = ? AND decision IS NULL AND expired_at IS NULL",
    )
    .bind(now_ms())
    .bind(task)
    .execute(tx)
    .await
    .map_err(failed)?;
    Ok(())
}

/// Closes a question nobody answered in time, and fails its task.
async fn expire(tx: &mut SqliteConnection, approval: &str, task: &str) -> Result<(), Error> {
    sqlx::query("UPDATE approvals SET expired_at = ? WHERE id = ?")
        .bind(now_ms())
        .bind(approval)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    let state: String = sqlx::query_scalar("SELECT state FROM tasks WHERE id = ?")
        .bind(task)
        .fetch_one(&mut *tx)
        .await
        .map_err(failed)?;
    if state == State::NeedsApproval.as_str() {
        let outcome = Outcome::Ended(TerminalReason::ApprovalExpired);
        transition(
            tx,
            task,
            Holder::Nobody,
            State::Failed,
            outcome,
            Actor::System,
        )
        .await?;
    }
    Ok(())
}

impl Store {
    pub async fn open_approval(&self, task: &str) -> Result<Option<Approval>, Error> {
        sqlx::query(
            "SELECT * FROM approvals
             WHERE task_id = ? AND decision IS NULL AND expired_at IS NULL",
        )
        .bind(task)
        .fetch_optional(&self.pool)
        .await
        .map_err(failed)?
        .as_ref()
        .map(approval)
        .transpose()
    }

    pub(crate) async fn answer_of(&self, call: &StoredCall) -> Result<Option<Answer>, Error> {
        let row: Option<(String, Option<String>)> =
            sqlx::query_as("SELECT detail, decision FROM approvals WHERE tool_call_id = ?")
                .bind(&call.id)
                .fetch_optional(&self.pool)
                .await
                .map_err(failed)?;
        Ok(row.map(|(detail, decision)| Answer { detail, decision }))
    }

    pub(crate) async fn declined(&self, task: &str) -> Result<Vec<String>, Error> {
        sqlx::query_scalar(
            "SELECT detail FROM approvals WHERE task_id = ? AND decision = 'decline'",
        )
        .bind(task)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)
    }

    /// Asks the user, and lets go of the task until they answer. `false` when the
    /// task is being cancelled, and so nothing is asked.
    pub(crate) async fn ask(
        &self,
        claim: &Claim,
        call: &StoredCall,
        command: &str,
    ) -> Result<bool, Error> {
        let task = &claim.task.id;
        let mut tx = self.held_by(claim).await?;
        let cancelled: Option<i64> =
            sqlx::query_scalar("SELECT cancel_requested_at FROM tasks WHERE id = ?")
                .bind(task)
                .fetch_one(&mut *tx)
                .await
                .map_err(failed)?;
        if cancelled.is_some() {
            return Ok(false);
        }
        let id = new_id();
        let now = now_ms();
        sqlx::query(
            "INSERT INTO approvals (id, task_id, tool_call_id, action, detail,
                 requested_at, expires_at)
             VALUES (?, ?, ?, 'run_command', ?, ?, ?)",
        )
        .bind(&id)
        .bind(task)
        .bind(&call.id)
        .bind(command)
        .bind(now)
        .bind(now + WAIT_MS)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
        let kind = EventKind::ApprovalRequested {
            approval_id: id,
            action: "run_command".into(),
        };
        append(&mut tx, task, Actor::Agent, kind).await?;
        // In the same step, so that no one sees a question they cannot answer yet.
        transition(
            &mut tx,
            task,
            Holder::Runner(&claim.runner_id),
            State::NeedsApproval,
            Outcome::None,
            Actor::System,
        )
        .await?;
        tx.commit().await.map_err(failed)?;
        Ok(true)
    }

    /// Records the user's decision, once. `conflict` when it was decided, replaced
    /// or expired.
    pub(crate) async fn decide(&self, id: &str, decision: Decision) -> Result<String, Error> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(failed)?;
        let row = sqlx::query("SELECT * FROM approvals WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(failed)?
            .ok_or_else(|| not_found("approval"))?;
        let open = approval(&row)?;
        let decided: Option<String> = row.try_get("decision").map_err(failed)?;
        let expired: Option<i64> = row.try_get("expired_at").map_err(failed)?;
        if decided.is_some() || expired.is_some() {
            return Err(conflict("This question was answered or closed already."));
        }
        if now_ms() >= open.expires_at {
            expire(&mut tx, id, &open.task_id).await?;
            tx.commit().await.map_err(failed)?;
            return Err(conflict("This question has expired. Nothing was run."));
        }
        let word = match decision {
            Decision::AllowOnce => "allow_once",
            Decision::AllowAlways => "allow_always",
            Decision::Decline => "decline",
            Decision::Stop => "stop",
        };
        sqlx::query("UPDATE approvals SET decision = ?, decided_at = ? WHERE id = ?")
            .bind(word)
            .bind(now_ms())
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        if decision == Decision::AllowAlways {
            sqlx::query(
                "INSERT INTO command_rules (id, project_id, command, created_at)
                 SELECT ?1, project_id, ?2, ?3 FROM tasks WHERE id = ?4
                 ON CONFLICT DO NOTHING",
            )
            .bind(new_id())
            .bind(&open.detail)
            .bind(now_ms())
            .bind(&open.task_id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        }
        let kind = EventKind::ApprovalDecided {
            approval_id: id.into(),
            action: open.action,
            decision: word.into(),
        };
        append(&mut tx, &open.task_id, Actor::User, kind).await?;
        let (to, outcome) = match decision {
            Decision::Stop => (
                State::Failed,
                Outcome::Ended(TerminalReason::ApprovalRejected),
            ),
            // Running with no runner: the next one to look takes it.
            _ => (State::Running, Outcome::None),
        };
        transition(
            &mut tx,
            &open.task_id,
            Holder::Nobody,
            to,
            outcome,
            Actor::User,
        )
        .await?;
        tx.commit().await.map_err(failed)?;
        Ok(open.task_id)
    }

    pub(crate) async fn expire_approvals(&self) -> Result<(), Error> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(failed)?;
        let due: Vec<(String, String)> = sqlx::query_as(
            "SELECT id, task_id FROM approvals
             WHERE decision IS NULL AND expired_at IS NULL AND expires_at <= ?",
        )
        .bind(now_ms())
        .fetch_all(&mut *tx)
        .await
        .map_err(failed)?;
        for (id, task) in due {
            expire(&mut tx, &id, &task).await?;
        }
        tx.commit().await.map_err(failed)
    }
}
