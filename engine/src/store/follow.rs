//! A task that continues another, and deleting a task.

use std::path::PathBuf;

use sqlx::sqlite::SqliteConnection;

use super::messages::insert_message;
use super::providers::{conflict, failed};
use super::tasks::{insert, read};
use super::{NewTask, Store, Task};
use crate::error::Error;
use crate::provider::{Block, Role};
use crate::repo::worktree::Worktree;
use crate::task::State;

/// What is left of a deleted task for the caller to remove.
pub(crate) struct Left {
    pub project: PathBuf,
    pub tree: Worktree,
    pub keep_branch: bool,
}

impl Store {
    /// A new task on the work and the conversation of a finished one.
    pub(crate) async fn follow_up(&self, parent: &str, prompt: &str) -> Result<Task, Error> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(failed)?;
        let old = read(&mut tx, parent).await?;
        if !matches!(
            old.state,
            State::Completed | State::Failed | State::Cancelled
        ) {
            return Err(conflict("Only a task that has ended can be continued."));
        }
        let (newer, decided): (bool, bool) = sqlx::query_as(
            "SELECT
                 EXISTS (SELECT 1 FROM tasks n JOIN tasks t ON n.worktree_path = t.worktree_path
                     AND n.rowid > t.rowid WHERE t.id = ?2),
                 EXISTS (SELECT 1 FROM change_sets c JOIN tasks t ON t.id = c.task_id
                     WHERE t.worktree_path = ?1 AND c.status <> 'open')",
        )
        .bind(&old.worktree_path)
        .bind(parent)
        .fetch_one(&mut *tx)
        .await
        .map_err(failed)?;
        if newer {
            return Err(conflict("A newer task continues this work already."));
        }
        if decided {
            return Err(conflict("The change was applied, kept or discarded."));
        }

        let new = NewTask {
            project_id: old.project_id.clone(),
            parent_id: Some(old.id.clone()),
            prompt: prompt.into(),
            provider_id: old.provider_id.clone().unwrap_or_default(),
            model: old.model.clone(),
            token_limit: old.token_limit,
            cost_limit_microusd: old.cost_limit_microusd,
        };
        let id = insert(&mut tx, new).await?;
        sqlx::query(
            "UPDATE tasks SET (provider_id, base_commit, branch, worktree_path) =
                 (SELECT provider_id, base_commit, branch, worktree_path FROM tasks WHERE id = ?1)
             WHERE id = ?2",
        )
        .bind(parent)
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
        continue_conversation(&mut tx, parent, &id, prompt).await?;
        let task = read(&mut tx, &id).await?;
        tx.commit().await.map_err(failed)?;
        Ok(task)
    }

    /// Removes a task and what belongs to it alone. `None` when nothing on disk
    /// is its own.
    /// The tasks of a project, or every task, the oldest first.
    pub(crate) async fn task_ids(&self, project: Option<&str>) -> Result<Vec<String>, Error> {
        sqlx::query_scalar(
            "SELECT id FROM tasks WHERE ?1 IS NULL OR project_id = ?1 ORDER BY rowid",
        )
        .bind(project)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)
    }

    pub(crate) async fn any_running(&self, project: Option<&str>) -> Result<bool, Error> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM tasks
                 WHERE state = 'running' AND (?1 IS NULL OR project_id = ?1))",
        )
        .bind(project)
        .fetch_one(&self.pool)
        .await
        .map_err(failed)
    }

    pub(crate) async fn delete_task(&self, id: &str) -> Result<Option<Left>, Error> {
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(failed)?;
        let task = read(&mut tx, id).await?;
        if task.state == State::Running {
            return Err(conflict("Cancel the task before deleting it."));
        }
        let (shared, has_newer, kept, project): (bool, bool, bool, String) = sqlx::query_as(
            "SELECT
                 EXISTS (SELECT 1 FROM tasks WHERE worktree_path = ?1 AND id <> ?2),
                 EXISTS (SELECT 1 FROM tasks n JOIN tasks t ON n.worktree_path = t.worktree_path
                     AND n.rowid > t.rowid WHERE t.id = ?2),
                 EXISTS (SELECT 1 FROM change_sets WHERE task_id = ?2 AND status = 'branch_kept'),
                 (SELECT path FROM projects WHERE id = ?3)",
        )
        .bind(&task.worktree_path)
        .bind(id)
        .bind(&task.project_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(failed)?;
        // The newest task of shared work holds what was decided about it, and its
        // edits are in the copy, where an older task would pass them off as its own.
        if shared && !has_newer {
            return Err(conflict("Delete the earlier tasks of this work first."));
        }
        sqlx::query("DELETE FROM tasks WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(failed)?;
        tx.commit().await.map_err(failed)?;
        self.forget_deleted().await?;
        let left = match (task.worktree_path, task.branch, task.base_commit) {
            (Some(path), Some(branch), Some(base_commit)) if !shared => Some(Left {
                project: project.into(),
                tree: Worktree {
                    path: path.into(),
                    branch,
                    base_commit,
                },
                keep_branch: kept,
            }),
            _ => None,
        };
        Ok(left)
    }
}

/// Copies the messages, so that deleting the parent does no harm, and adds the
/// new prompt after them. A task that never began has none, and begins as any
/// other does.
async fn continue_conversation(
    tx: &mut SqliteConnection,
    parent: &str,
    task: &str,
    prompt: &str,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO messages (task_id, seq, role, content, sent_as, compacted, at)
         SELECT ?2, seq, role, content, sent_as, compacted, at FROM messages WHERE task_id = ?1",
    )
    .bind(parent)
    .bind(task)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    let last: Option<(i64, String)> = sqlx::query_as(
        "SELECT seq, role FROM messages WHERE task_id = ? ORDER BY seq DESC LIMIT 1",
    )
    .bind(parent)
    .fetch_optional(&mut *tx)
    .await
    .map_err(failed)?;
    let Some((seq, role)) = last else {
        return Ok(());
    };
    let mut content = Vec::new();
    if role == Role::Assistant.as_str() {
        // It stopped before its calls were answered, and each needs an answer.
        let calls: Vec<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT call_id, status, output FROM tool_calls
             WHERE task_id = ? AND message_seq = ? ORDER BY rowid",
        )
        .bind(parent)
        .bind(seq)
        .fetch_all(&mut *tx)
        .await
        .map_err(failed)?;
        content.extend(
            calls
                .into_iter()
                .map(|(id, status, output)| Block::ToolResult {
                    id,
                    output: output.unwrap_or_else(|| {
                        match status.as_str() {
                            // Cut off by a kill, and the task was not continued.
                            "running" => {
                                "The app stopped while this ran. Whether it took effect is unknown."
                            }
                            _ => "Not run: the task ended first.",
                        }
                        .into()
                    }),
                    is_error: status != "succeeded",
                }),
        );
    }
    content.push(Block::Text {
        text: prompt.into(),
    });
    insert_message(tx, task, Role::User, &content).await?;
    Ok(())
}
