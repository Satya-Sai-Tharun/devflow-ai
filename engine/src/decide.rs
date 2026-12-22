//! What the user does with what a task changed (SPEC.md, "Changes").

use crate::error::{Error, ErrorCode};
use crate::repo::changes::{self, FileDiff};
use crate::repo::worktree::{self, Worktree};
use crate::runner::Engine;
use crate::store::{ChangeSet, ChangeStatus, Task};
use crate::task::State;

enum Choice {
    Apply,
    Keep,
    Discard,
}

impl Engine {
    /// What the task changed. A task that failed or was cancelled has its change
    /// recorded here, the first time it is asked for. `None` when nothing changed,
    /// or while the task can still go on.
    pub async fn change_of(&self, task_id: &str) -> Result<Option<ChangeSet>, Error> {
        let task = self.store().task(task_id).await?;
        match self.store().change_set(task_id).await {
            Ok(change) => return Ok(Some(change)),
            Err(e) if e.code == ErrorCode::NotFound => {}
            Err(e) => return Err(e),
        }
        let ended = matches!(
            task.state,
            State::Completed | State::Failed | State::Cancelled
        );
        let Some(tree) = tree(&task).filter(|tree| ended && tree.path.join(".git").exists()) else {
            return Ok(None);
        };
        changes::commit_all(&tree, &task.title).await?;
        let changed = changes::summary(&tree).await?;
        if changed.is_empty() {
            return Ok(None);
        }
        let head = changes::head(&tree).await?;
        let insertions = changed.iter().map(|c| c.insertions).sum();
        let deletions = changed.iter().map(|c| c.deletions).sum();
        self.store()
            .put_change_set(task_id, &head, changed.len() as u32, insertions, deletions)
            .await
            .map(Some)
    }

    /// The changed files with their differences, from where the work began.
    pub async fn diff_of(&self, task_id: &str) -> Result<Vec<FileDiff>, Error> {
        let task = self.store().task(task_id).await?;
        // Nothing was changed before there is a copy.
        if task.started_at.is_none() {
            return Ok(Vec::new());
        }
        let gone = || missing("The copy of this task is gone, so its changes cannot be shown.");
        let tree = tree(&task)
            .filter(|tree| tree.path.join(".git").exists())
            .ok_or_else(gone)?;
        let mut diffs = Vec::new();
        for file in changes::summary(&tree).await? {
            diffs.push(changes::file_diff(&tree, &file.path).await?);
        }
        Ok(diffs)
    }

    /// Writes the change into the user's folder as uncommitted edits.
    pub async fn apply_changes(&self, task_id: &str) -> Result<ChangeSet, Error> {
        self.decide(task_id, Choice::Apply).await
    }

    /// Leaves the branch in the repository and removes the copy.
    pub async fn keep_branch(&self, task_id: &str) -> Result<ChangeSet, Error> {
        self.decide(task_id, Choice::Keep).await
    }

    /// Removes the copy and the branch. The caller has asked the user.
    pub async fn discard_changes(&self, task_id: &str) -> Result<ChangeSet, Error> {
        self.decide(task_id, Choice::Discard).await
    }

    async fn decide(&self, task_id: &str, choice: Choice) -> Result<ChangeSet, Error> {
        let nothing = || missing("This task changed nothing, or is not finished.");
        let open = self.change_of(task_id).await?.ok_or_else(nothing)?;
        self.store().decidable(task_id, open.status).await?;
        let task = self.store().task(task_id).await?;
        let tree = tree(&task).ok_or_else(nothing)?;
        let project = self.store().project(&task.project_id).await?;
        let contained = project.container_image.is_some();
        let project = project.path;
        let status = match choice {
            Choice::Apply => {
                changes::apply(&project, &tree).await?;
                // It happened, whatever began meanwhile.
                return self.store().record_applied(task_id).await;
            }
            Choice::Keep => ChangeStatus::BranchKept,
            Choice::Discard => ChangeStatus::Discarded,
        };
        // Decided first, so that nothing follows up work that is being removed.
        let decided = self.store().decide_change_set(task_id, status).await?;
        let keep = status == ChangeStatus::BranchKept;
        worktree::remove(&project, &tree, keep).await?;
        if contained {
            crate::tools::container::forget_image_of(&tree.path).await;
        }
        Ok(decided)
    }
}

fn tree(task: &Task) -> Option<Worktree> {
    Some(Worktree {
        path: task.worktree_path.as_ref()?.into(),
        branch: task.branch.clone()?,
        base_commit: task.base_commit.clone()?,
    })
}

fn missing(message: &str) -> Error {
    Error {
        code: ErrorCode::NotFound,
        message: message.into(),
        detail: None,
    }
}
