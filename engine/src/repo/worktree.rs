//! A task's own copy of the repository. The user's folder is not touched.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use super::git::Git;
use crate::error::{Error, ErrorCode};
use crate::paths::DataDir;

/// Every branch DevFlow makes starts with this, and it removes no other.
const PREFIX: &str = "devflow/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
    pub base_commit: String,
}

/// Checks `base` out into a new folder on a new branch. Only committed files are there.
pub async fn create(
    project: &Path,
    dir: &DataDir,
    task_id: &str,
    title: &str,
    base: &str,
    lf: bool,
) -> Result<Worktree, Error> {
    // The id becomes a folder name.
    if task_id.is_empty()
        || !task_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(invalid("The task id cannot name a folder."));
    }
    let git = Git::new(project)?;
    let commit = format!("{base}^{{commit}}");
    let base_commit = git
        .text(&["rev-parse", "--verify", "-q", "--end-of-options", &commit])
        .await
        .map_err(|e| match e.code {
            Some(1) => invalid("There is no such commit."),
            _ => e.into(),
        })?;
    let base_commit = String::from_utf8_lossy(&base_commit).trim().to_owned();

    let path = dir.worktrees().join(task_id);
    clear(&git, &path, &base_commit).await?;

    // The end of the id: the start of a time-ordered one is the same for a minute.
    let id: String = task_id.chars().rev().take(8).collect();
    let id: String = id.chars().rev().collect();
    let wanted = format!("{PREFIX}{id}-{}", slug(title));
    let mut branch = wanted.clone();
    let mut number = 1;
    while exists(&git, &branch).await? {
        number += 1;
        if number > 100 {
            return Err(Error {
                code: ErrorCode::Conflict,
                message: "Too many branches have this name already.".into(),
                detail: None,
            });
        }
        branch = format!("{wanted}-{number}");
    }

    let mut args = Vec::new();
    // A Linux container reads these files, and Git for Windows would otherwise
    // end their lines for Windows. What is committed is the same either way.
    if lf {
        args.extend(["-c", "core.autocrlf=false", "-c", "core.eol=lf"].map(OsStr::new));
    }
    args.extend(["worktree", "add", "-q", "-b", &branch].map(OsStr::new));
    args.extend([path.as_os_str(), OsStr::new(&base_commit)]);
    git.run(&args).await?;
    Ok(Worktree {
        path,
        branch,
        base_commit,
    })
}

/// Removes the folder, and the branch unless it is kept. What is gone already is fine.
pub async fn remove(project: &Path, tree: &Worktree, keep_branch: bool) -> Result<(), Error> {
    let git = Git::new(project)?;
    unregister(&git, &tree.path).await?;
    if !keep_branch && tree.branch.starts_with(PREFIX) && exists(&git, &tree.branch).await? {
        git.text(&["branch", "-q", "-D", &tree.branch]).await?;
    }
    Ok(())
}

/// Deletes the folders in `worktrees/` that no task names, and counts them.
pub async fn sweep(dir: &DataDir, known: &HashSet<PathBuf>) -> Result<u32, Error> {
    let failed = |_| Error::internal("The folder of the task copies could not be read.");
    let mut removed = 0;
    for entry in fs::read_dir(dir.worktrees()).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        // The type of a link is not a folder, so no link is followed.
        // By name, which is a task's id: the data folder can be spelled another way
        // than when a path was saved.
        let named = known
            .iter()
            .any(|path| path.file_name() == Some(entry.file_name().as_os_str()));
        if entry.file_type().map_err(failed)?.is_dir() && !named {
            // One that is in use is tried again at the next start.
            removed += u32::from(fs::remove_dir_all(entry.path()).is_ok());
        }
    }
    Ok(removed)
}

/// Takes the folder away, and Git's note of it. No `worktree prune`, which would
/// also forget worktrees of the user whose disk is not connected.
async fn unregister(git: &Git, path: &Path) -> Result<(), Error> {
    let args = ["worktree", "remove", "--force"].map(OsStr::new);
    let mut args = args.to_vec();
    args.push(path.as_os_str());
    let removed = git.run(&args).await;
    if path.exists() {
        fs::remove_dir_all(path)
            .map_err(|_| Error::internal("The copy of the task could not be removed."))?;
        // Git can forget it now that the folder is gone.
        if removed.is_err() {
            let _ = git.run(&args).await;
        }
    }
    Ok(())
}

/// Removes what an earlier try of the same task left, with its branch if nothing
/// was committed on it.
async fn clear(git: &Git, path: &Path, base_commit: &str) -> Result<(), Error> {
    if !path.exists() {
        return Ok(());
    }
    let inside = Git::new(path)?;
    let mut old = None;
    // A half made folder may be no worktree, and then Git would look above it.
    if path.join(".git").is_file()
        && let Ok(name) = inside
            .text(&["symbolic-ref", "-q", "--short", "HEAD"])
            .await
        && let Ok(tip) = inside.text(&["rev-parse", "HEAD"]).await
        && String::from_utf8_lossy(&tip).trim() == base_commit
    {
        old = Some(String::from_utf8_lossy(&name).trim().to_owned());
    }
    unregister(git, path).await?;
    if let Some(branch) = old.filter(|b| b.starts_with(PREFIX)) {
        git.text(&["branch", "-q", "-D", &branch]).await?;
    }
    Ok(())
}

async fn exists(git: &Git, branch: &str) -> Result<bool, Error> {
    let name = format!("refs/heads/{branch}");
    match git.text(&["show-ref", "--verify", "-q", &name]).await {
        Ok(_) => Ok(true),
        Err(e) if e.code == Some(1) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Letters and digits of any language, the rest as single dashes, at most 40 long.
fn slug(title: &str) -> String {
    let dashed: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let words: Vec<&str> = dashed.split('-').filter(|w| !w.is_empty()).collect();
    let short: String = words.join("-").chars().take(40).collect();
    match short.trim_end_matches('-') {
        "" => "task".into(),
        short => short.into(),
    }
}

fn invalid(message: &str) -> Error {
    Error {
        code: ErrorCode::InvalidInput,
        message: message.into(),
        detail: None,
    }
}
