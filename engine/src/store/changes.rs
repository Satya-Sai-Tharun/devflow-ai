//! What a task changed, and what the user did with it (SPEC.md, "Changes").

use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use super::providers::{conflict, failed, invalid, not_found};
use super::{Store, now_ms};
use crate::error::Error;

const NEWER: &str = "A newer task continues this work. Decide on that one.";

words!(ChangeStatus {
    Open = "open",
    Applied = "applied",
    BranchKept = "branch_kept",
    Discarded = "discarded",
});

/// A row of `change_sets`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct ChangeSet {
    pub task_id: String,
    pub head_commit: String,
    pub files_changed: i64,
    pub insertions: i64,
    pub deletions: i64,
    pub status: ChangeStatus,
    pub created_at: i64,
    pub decided_at: Option<i64>,
}

fn change_set_from(row: &SqliteRow) -> Result<ChangeSet, Error> {
    let status: String = row.try_get("status").map_err(failed)?;
    Ok(ChangeSet {
        task_id: row.try_get("task_id").map_err(failed)?,
        head_commit: row.try_get("head_commit").map_err(failed)?,
        files_changed: row.try_get("files_changed").map_err(failed)?,
        insertions: row.try_get("insertions").map_err(failed)?,
        deletions: row.try_get("deletions").map_err(failed)?,
        status: ChangeStatus::parse(&status)
            .ok_or_else(|| Error::internal("A change has an unknown status."))?,
        created_at: row.try_get("created_at").map_err(failed)?,
        decided_at: row.try_get("decided_at").map_err(failed)?,
    })
}

impl Store {
    /// Records the size of the change. It can be measured again until it is decided.
    pub async fn put_change_set(
        &self,
        task_id: &str,
        head_commit: &str,
        files_changed: u32,
        insertions: u32,
        deletions: u32,
    ) -> Result<ChangeSet, Error> {
        let row = sqlx::query(
            "INSERT INTO change_sets
                 (task_id, head_commit, files_changed, insertions, deletions, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (task_id) DO UPDATE SET
                 head_commit = ?2, files_changed = ?3, insertions = ?4, deletions = ?5
             WHERE status = 'open'
             RETURNING *",
        )
        .bind(task_id)
        .bind(head_commit)
        .bind(files_changed)
        .bind(insertions)
        .bind(deletions)
        .bind(now_ms())
        .fetch_optional(&self.pool)
        .await
        .map_err(failed)?
        .ok_or_else(|| conflict("The change was decided already."))?;
        change_set_from(&row)
    }

    pub async fn change_set(&self, task_id: &str) -> Result<ChangeSet, Error> {
        let row = sqlx::query("SELECT * FROM change_sets WHERE task_id = ?")
            .bind(task_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(failed)?
            .ok_or_else(|| not_found("change"))?;
        change_set_from(&row)
    }

    /// Refuses a change that was decided, or that a newer task goes on from.
    pub(crate) async fn decidable(&self, task_id: &str, status: ChangeStatus) -> Result<(), Error> {
        if status != ChangeStatus::Open {
            return Err(conflict("The change was decided already."));
        }
        let newer: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM tasks t JOIN tasks n
                 ON n.worktree_path = t.worktree_path AND n.rowid > t.rowid WHERE t.id = ?)",
        )
        .bind(task_id)
        .fetch_one(&self.pool)
        .await
        .map_err(failed)?;
        if newer {
            return Err(conflict(NEWER));
        }
        Ok(())
    }

    /// The change is in the user's folder now.
    pub(crate) async fn record_applied(&self, task_id: &str) -> Result<ChangeSet, Error> {
        let row = sqlx::query(
            "UPDATE change_sets SET status = 'applied', decided_at = ?2
             WHERE task_id = ?1 AND status = 'open' RETURNING *",
        )
        .bind(task_id)
        .bind(now_ms())
        .fetch_optional(&self.pool)
        .await
        .map_err(failed)?
        .ok_or_else(|| conflict("The change was decided already."))?;
        change_set_from(&row)
    }

    /// Applied, kept or discarded: once.
    pub async fn decide_change_set(
        &self,
        task_id: &str,
        status: ChangeStatus,
    ) -> Result<ChangeSet, Error> {
        if status == ChangeStatus::Open {
            return Err(invalid(
                "status",
                "A decision does not leave the change open.",
            ));
        }
        // One statement, so that a follow-up cannot come between. A newer task's
        // worktree holds this one's work too.
        let newer = "EXISTS (SELECT 1 FROM tasks t JOIN tasks n
             ON n.worktree_path = t.worktree_path AND n.rowid > t.rowid WHERE t.id = ?1)";
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE change_sets SET status = ?2, decided_at = ?3
             WHERE task_id = ?1 AND status = 'open' AND NOT {newer} RETURNING *"
        )))
        .bind(task_id)
        .bind(status.as_str())
        .bind(now_ms())
        .fetch_optional(&self.pool)
        .await
        .map_err(failed)?;
        match row {
            Some(row) => change_set_from(&row),
            None => {
                if self.change_set(task_id).await?.status == ChangeStatus::Open {
                    return Err(conflict(NEWER));
                }
                Err(conflict("The change was decided already."))
            }
        }
    }
}
