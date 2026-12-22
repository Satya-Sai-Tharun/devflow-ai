//! What a task changed in its copy, and bringing it to the user's folder. Only
//! `apply` writes there, and it commits nothing (docs/SECURITY.md, S1).

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use super::git::Git;
use super::worktree::Worktree;
use crate::error::{Error, ErrorCode};

/// The most of one file's diff that is returned.
const MOST_DIFF: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    /// Where a renamed file was.
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    pub insertions: u32,
    pub deletions: u32,
    pub binary: bool,
    /// A test, or what decides how tests run: worth a look when checks pass.
    pub is_test: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDiff {
    pub path: String,
    /// A unified diff of this file.
    pub text: String,
    pub truncated: bool,
}

/// Commits what is not ignored, as DevFlow. `None` when there was nothing new.
pub async fn commit_all(tree: &Worktree, message: &str) -> Result<Option<String>, Error> {
    let git = Git::new(&tree.path)?;
    git.text(&["add", "-A"]).await?;
    match git.text(&["diff", "--cached", "--quiet"]).await {
        Ok(_) => return Ok(None),
        Err(e) if e.code == Some(1) => {}
        Err(e) => return Err(e.into()),
    }
    git.text(&["commit", "-q", "--no-verify", "-m", message])
        .await?;
    Ok(Some(line(git.text(&["rev-parse", "HEAD"]).await?)))
}

/// The id of everything in the copy that is not ignored, committed or not. The
/// same content has the same id.
pub async fn tree_id(tree: &Worktree) -> Result<String, Error> {
    let mut git = Git::new(&tree.path)?;
    git.use_own_index();
    // Every file is read again: the dates in a copied index could hide a change.
    git.text(&["read-tree", "HEAD"]).await?;
    git.text(&["add", "-A"]).await?;
    Ok(line(git.text(&["write-tree"]).await?))
}

pub async fn summary(tree: &Worktree) -> Result<Vec<FileChange>, Error> {
    let now = tree_id(tree).await?;
    changes(&Git::new(&tree.path)?, &tree.base_commit, &now).await
}

pub async fn file_diff(tree: &Worktree, path: &str) -> Result<FileDiff, Error> {
    let now = tree_id(tree).await?;
    let git = Git::new(&tree.path)?;
    // Only a changed file, so that no pattern and no other path gets through.
    let change = changes(&git, &tree.base_commit, &now)
        .await?
        .into_iter()
        .find(|c| c.path == path)
        .ok_or_else(|| error(ErrorCode::NotFound, "That file was not changed.".into()))?;
    let names: Vec<String> = [change.old_path, Some(change.path)]
        .into_iter()
        .flatten()
        .map(|name| format!(":(literal){name}"))
        .collect();
    let mut args = vec!["diff", "-M", "--src-prefix=a/", "--dst-prefix=b/"];
    args.extend([tree.base_commit.as_str(), &now, "--"]);
    args.extend(names.iter().map(String::as_str));
    let mut text = String::from_utf8_lossy(&git.text(&args).await?).into_owned();
    let truncated = text.len() > MOST_DIFF;
    if truncated {
        text.truncate(text.floor_char_boundary(MOST_DIFF));
    }
    Ok(FileDiff {
        path: path.into(),
        text,
        truncated,
    })
}

/// Writes the change into the user's folder as uncommitted edits, all of it or
/// nothing.
pub async fn apply(project: &Path, tree: &Worktree) -> Result<(), Error> {
    let now = tree_id(tree).await?;
    let base = tree.base_commit.as_str();
    let inside = Git::new(&tree.path)?;
    let touched = touched(&inside, base, &now).await?;
    if touched.is_empty() {
        return Ok(());
    }
    let git = Git::new(project)?;
    refuse_local_work(&git, &touched).await?;

    let patch = inside
        .text(&[
            "diff",
            "--binary",
            "--full-index",
            "--no-renames",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            base,
            &now,
        ])
        .await?;
    let file = git.scratch("patch");
    fs::write(&file, patch).map_err(|_| Error::internal("The change could not be written."))?;
    let patch_args = |check: bool| {
        let mut args = vec![OsStr::new("apply"), OsStr::new("--whitespace=nowarn")];
        args.extend(check.then_some(OsStr::new("--check")));
        args.push(file.as_os_str());
        args
    };
    if let Err(e) = git.run(&patch_args(true)).await {
        return Err(Error {
            detail: Some(e.stderr),
            ..error(
                ErrorCode::ApplyConflict,
                "The change does not fit the current code.".into(),
            )
        });
    }

    let backups = Backups::take(project, &touched, &git)?;
    let applied = git.run(&patch_args(false)).await;
    if let Err(failure) = applied {
        let lost = backups.restore();
        let message = if lost.is_empty() {
            "The change could not be written. Nothing was changed.".into()
        } else {
            format!(
                "The change could not be written, and these files could not be restored: {}.",
                lost.join(", ")
            )
        };
        return Err(Error {
            detail: Some(failure.stderr),
            ..error(ErrorCode::ApplyConflict, message)
        });
    }
    Ok(())
}

fn error(code: ErrorCode, message: String) -> Error {
    Error {
        code,
        message,
        detail: None,
    }
}

fn line(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

/// The NUL-ended fields of `-z` output.
fn fields(bytes: &[u8]) -> impl Iterator<Item = String> {
    let mut bytes = bytes.split(|b| *b == 0).collect::<Vec<_>>();
    // What follows the last NUL.
    bytes.pop();
    bytes
        .into_iter()
        .map(|field| String::from_utf8_lossy(field).into_owned())
}

async fn changes(git: &Git, base: &str, now: &str) -> Result<Vec<FileChange>, Error> {
    let numbers = git
        .text(&["diff", "-z", "-M", "--numstat", base, now])
        .await?;
    let mut numbers = fields(&numbers);
    // Per new path: the lines added and removed, `None` for a binary file.
    let mut counts = HashMap::new();
    while let Some(entry) = numbers.next() {
        let mut parts = entry.splitn(3, '\t');
        let added = parts.next().and_then(|n| n.parse::<u32>().ok());
        let removed = parts.next().and_then(|n| n.parse::<u32>().ok());
        let mut path = parts.next().unwrap_or_default().to_owned();
        // A rename has its two names in the next two fields.
        if path.is_empty() {
            numbers.next();
            path = numbers.next().unwrap_or_default();
        }
        counts.insert(path, added.zip(removed));
    }

    let names = git
        .text(&["diff", "-z", "-M", "--name-status", base, now])
        .await?;
    let mut names = fields(&names);
    let mut changes = Vec::new();
    while let Some(status) = names.next() {
        let kind = match status.as_bytes().first() {
            Some(b'A') => ChangeKind::Added,
            Some(b'D') => ChangeKind::Deleted,
            Some(b'R') => ChangeKind::Renamed,
            _ => ChangeKind::Modified,
        };
        let old_path = (kind == ChangeKind::Renamed)
            .then(|| names.next())
            .flatten();
        let path = names.next().unwrap_or_default();
        let count = counts.get(&path).copied().flatten();
        changes.push(FileChange {
            is_test: is_test(&path) || old_path.as_deref().is_some_and(is_test),
            binary: count.is_none(),
            insertions: count.map_or(0, |c| c.0),
            deletions: count.map_or(0, |c| c.1),
            path,
            old_path,
            kind,
        });
    }
    Ok(changes)
}

fn is_test(path: &str) -> bool {
    let path = path.to_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    path.split('/')
        .any(|part| ["test", "tests", "__tests__", "spec"].contains(&part))
        || [".test.", ".spec.", "_test.", "test_"]
            .iter()
            .any(|mark| name.contains(mark))
        || path.starts_with(".github/workflows/")
        || [
            "jest.config.",
            "vitest.config.",
            "playwright.config.",
            "karma.conf.",
            ".mocharc",
        ]
        .iter()
        .any(|start| name.starts_with(start))
        || [
            ".gitlab-ci.yml",
            "azure-pipelines.yml",
            "conftest.py",
            "pytest.ini",
            "tox.ini",
        ]
        .contains(&name)
}

/// Every path the change writes or removes.
async fn touched(git: &Git, base: &str, now: &str) -> Result<HashSet<String>, Error> {
    let raw = git
        .text(&["diff", "-z", "--raw", "--no-renames", base, now])
        .await?;
    let mut raw = fields(&raw);
    let mut paths = HashSet::new();
    while let (Some(about), Some(path)) = (raw.next(), raw.next()) {
        // `:<old mode> <new mode> …`; 160000 is another repository.
        if about
            .split(' ')
            .take(2)
            .any(|mode| mode.ends_with("160000"))
        {
            return Err(error(
                ErrorCode::ApplyConflict,
                format!("The change holds another repository, which cannot be applied: {path}"),
            ));
        }
        paths.insert(path);
    }
    Ok(paths)
}

/// Refuses when a file the change touches has work that is not committed.
async fn refuse_local_work(git: &Git, touched: &HashSet<String>) -> Result<(), Error> {
    let status = git
        .text(&[
            "status",
            "--porcelain",
            "-z",
            "--no-renames",
            "--untracked-files=all",
        ])
        .await?;
    let (mut dirty, mut untracked) = (Vec::new(), Vec::new());
    for entry in fields(&status) {
        let Some((state, path)) = entry.split_at_checked(3) else {
            continue;
        };
        if touched.contains(path) {
            let list = if state == "?? " {
                &mut untracked
            } else {
                &mut dirty
            };
            list.push(path.to_owned());
        }
    }
    if !dirty.is_empty() {
        let message = format!(
            "Commit or set aside your changes first: {}",
            dirty.join(", ")
        );
        return Err(error(ErrorCode::ApplyDirty, message));
    }
    if !untracked.is_empty() {
        let message = format!("Files of yours are in the way: {}", untracked.join(", "));
        return Err(error(ErrorCode::ApplyConflict, message));
    }
    Ok(())
}

/// Copies of the files a patch is about to touch.
struct Backups {
    /// The path, and its copy when it was there.
    files: Vec<(PathBuf, Option<PathBuf>)>,
}

impl Backups {
    fn take(project: &Path, touched: &HashSet<String>, git: &Git) -> Result<Self, Error> {
        let failed = |_| Error::internal("A copy of your files could not be made.");
        let mut files = Vec::new();
        for (n, name) in touched.iter().enumerate() {
            let path = project.join(name);
            let copy = if path.is_file() {
                let copy = git.scratch(&format!("copy-{n}"));
                fs::copy(&path, &copy).map_err(failed)?;
                Some(copy)
            } else {
                None
            };
            files.push((path, copy));
        }
        Ok(Self { files })
    }

    /// Puts everything back, and names what could not be.
    fn restore(&self) -> Vec<String> {
        let mut lost = Vec::new();
        // Added files first: one could be in the way of a file to bring back.
        for (path, _) in self.files.iter().filter(|(_, copy)| copy.is_none()) {
            if path.is_file() && fs::remove_file(path).is_err() {
                lost.push(path.display().to_string());
            }
        }
        for (path, copy) in &self.files {
            let Some(copy) = copy else { continue };
            // What was not touched needs nothing, and may refuse to be written.
            if fs::read(path).ok() == fs::read(copy).ok() {
                continue;
            }
            let folder = path.parent().map(fs::create_dir_all);
            if folder.is_none_or(|made| made.is_err()) || fs::copy(copy, path).is_err() {
                lost.push(path.display().to_string());
            }
        }
        lost
    }
}
