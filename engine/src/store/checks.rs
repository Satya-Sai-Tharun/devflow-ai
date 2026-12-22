//! The checks of a task, one row each time one is run.

use sqlx::Row;

use super::events::{Actor, EventKind, append};
use super::providers::failed;
use super::{Store, new_id, now_ms};
use crate::error::Error;
use crate::runner::Claim;
use crate::store::projects::Check;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct CheckRun {
    pub id: String,
    /// 1 for the first time the checks ran in this task.
    pub round: u32,
    pub name: String,
    pub command: String,
    /// `passed`, `failed`, `timed_out`, `running` or `not_run`.
    pub status: String,
    pub exit_code: Option<i32>,
    pub output: Option<String>,
}

/// What the rounds so far came to. A round that did not reach its end is left out.
pub(crate) struct Rounds {
    pub finished: u32,
    /// Rounds in which a check that passed changed files.
    pub changed: u32,
}

impl Store {
    pub async fn check_runs(&self, task: &str) -> Result<Vec<CheckRun>, Error> {
        let rows =
            sqlx::query("SELECT * FROM check_runs WHERE task_id = ? ORDER BY round, position")
                .bind(task)
                .fetch_all(&self.pool)
                .await
                .map_err(failed)?;
        rows.iter()
            .map(|row| {
                let text = |name: &str| row.try_get::<String, _>(name).map_err(failed);
                Ok(CheckRun {
                    id: text("id")?,
                    round: row.try_get("round").map_err(failed)?,
                    name: text("name")?,
                    command: text("command")?,
                    status: text("status")?,
                    exit_code: row.try_get("exit_code").map_err(failed)?,
                    output: row.try_get("output").map_err(failed)?,
                })
            })
            .collect()
    }

    pub(crate) async fn rounds(&self, task: &str) -> Result<Rounds, Error> {
        // A check that exited with 0 and is still `failed` changed files.
        let (finished, changed): (u32, u32) = sqlx::query_as(
            "SELECT count(*), coalesce(sum(changed), 0) FROM (
                 SELECT max(status = 'failed' AND coalesce(exit_code = 0, 0)) AS changed
                 FROM check_runs WHERE task_id = ? GROUP BY round
                 HAVING sum(status IN ('running', 'not_run')) = 0)",
        )
        .bind(task)
        .fetch_one(&self.pool)
        .await
        .map_err(failed)?;
        Ok(Rounds { finished, changed })
    }

    /// Writes the round down before any of it runs. The number of the round, and
    /// the id of each of its rows.
    pub(crate) async fn start_round(
        &self,
        claim: &Claim,
        checks: &[Check],
    ) -> Result<(u32, Vec<String>), Error> {
        let mut tx = self.held_by(claim).await?;
        let round: u32 = sqlx::query_scalar(
            "SELECT coalesce(max(round), 0) + 1 FROM check_runs WHERE task_id = ?",
        )
        .bind(&claim.task.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(failed)?;
        let mut ids = Vec::new();
        for (position, check) in checks.iter().enumerate() {
            let id = new_id();
            sqlx::query(
                "INSERT INTO check_runs (id, task_id, round, position, name, command, status)
                 VALUES (?, ?, ?, ?, ?, ?, 'not_run')",
            )
            .bind(&id)
            .bind(&claim.task.id)
            .bind(round)
            .bind(position as i64)
            .bind(&check.name)
            .bind(&check.command)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
            ids.push(id);
        }
        tx.commit().await.map_err(failed)?;
        Ok((round, ids))
    }

    pub(crate) async fn start_check(&self, claim: &Claim, id: &str) -> Result<(), Error> {
        let mut tx = self.held_by(claim).await?;
        sqlx::query("UPDATE check_runs SET status = 'running', started_at = ? WHERE id = ?")
            .bind(now_ms())
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        tx.commit().await.map_err(failed)
    }

    pub(crate) async fn finish_check(
        &self,
        claim: &Claim,
        run: &CheckRun,
        duration_ms: i64,
    ) -> Result<(), Error> {
        let mut tx = self.held_by(claim).await?;
        sqlx::query(
            "UPDATE check_runs SET status = ?, exit_code = ?, output = ?, duration_ms = ?
             WHERE id = ?",
        )
        .bind(&run.status)
        .bind(run.exit_code)
        .bind(&run.output)
        .bind(duration_ms)
        .bind(&run.id)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
        let kind = EventKind::CheckFinished {
            round: run.round,
            name: run.name.clone(),
            status: run.status.clone(),
            duration_ms,
        };
        append(&mut tx, &claim.task.id, Actor::System, kind).await?;
        tx.commit().await.map_err(failed)
    }
}
