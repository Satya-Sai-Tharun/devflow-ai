//! What a folder holds. Everything here only reads.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::git::{Git, GitError};
use crate::error::{Error, ErrorCode};
use crate::store::projects::Check;

/// What a folder holds, read without running anything of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderInfo {
    pub root: PathBuf,
    pub name: String,
    /// `None` when `HEAD` is detached.
    pub branch: Option<String>,
    pub head: String,
    pub dirty_files: u32,
    pub submodules: bool,
    /// Suggested from the files. The user decides.
    pub setup: Option<String>,
    pub checks: Vec<Check>,
}

pub async fn inspect(path: &Path) -> Result<FolderInfo, Error> {
    if !path.is_dir() {
        return Err(error(ErrorCode::NotFound, "The folder does not exist."));
    }
    let top = git(&Git::new(path)?, &["rev-parse", "--show-toplevel"])
        .await
        .map_err(|e| {
            refused(
                e,
                ErrorCode::NotARepository,
                "This is not a Git repository.",
            )
        })?;
    let root = PathBuf::from(os_string(line(top)));
    // `core.worktree` of the repository could name any folder of this computer.
    if !is_the_folder_of(&root, path) {
        return Err(error(
            ErrorCode::NotARepository,
            "The repository says its files are in another folder.",
        ));
    }
    let repo = Git::new(&root)?;
    if !owns_its_data(&repo, &root).await.map_err(broken)? {
        return Err(error(
            ErrorCode::NotARepository,
            "The repository keeps its history in a folder that does not point back to it.",
        ));
    }

    let head = git(&repo, &["rev-parse", "--verify", "-q", "HEAD"])
        .await
        .map_err(|e| refused(e, ErrorCode::NoCommits, "The repository has no commit yet."))?;
    let branch = match git(&repo, &["symbolic-ref", "-q", "--short", "HEAD"]).await {
        Ok(name) => Some(String::from_utf8_lossy(&line(name)).into_owned()),
        // Code 1 with `-q`: `HEAD` is detached.
        Err(GitError { code: Some(1), .. }) => None,
        Err(e) => return Err(broken(e)),
    };
    let status = git(
        &repo,
        &["status", "--porcelain", "-z", "--untracked-files=all"],
    )
    .await
    .map_err(broken)?;

    let name = root.file_name().unwrap_or(root.as_os_str());
    let (setup, checks) = suggestions(&root);
    Ok(FolderInfo {
        name: name.to_string_lossy().into_owned(),
        branch,
        head: String::from_utf8_lossy(&line(head)).into_owned(),
        dirty_files: count(&status),
        submodules: root.join(".gitmodules").is_file(),
        setup,
        checks,
        root,
    })
}

/// Whether the nearest folder at or above `path` that has `.git` is `root`.
fn is_the_folder_of(root: &Path, path: &Path) -> bool {
    let (Ok(root), Ok(path)) = (root.canonicalize(), path.canonicalize()) else {
        return false;
    };
    let nearest = path.ancestors().find(|folder| folder.join(".git").exists());
    nearest == Some(root.as_path())
}

/// A `.git` file or `commondir` can name the history of any repository here. Data
/// outside the folder has to say that it belongs to it, as a linked worktree and
/// a submodule do.
async fn owns_its_data(repo: &Git, root: &Path) -> Result<bool, GitError> {
    let path = async |args: &[&str]| {
        let out = git(repo, args).await?;
        Ok::<_, GitError>(root.join(os_string(line(out))).canonicalize().ok())
    };
    let data = path(&["rev-parse", "--git-dir"]).await?;
    let common = path(&["rev-parse", "--git-common-dir"]).await?;
    let (Some(data), Some(common), Ok(root)) = (data, common, root.canonicalize()) else {
        return Ok(false);
    };
    if data.starts_with(&root) {
        return Ok(common.starts_with(&root));
    }
    // A linked worktree: `<main>/.git/worktrees/<name>/gitdir` names our `.git`.
    if let Some(back) = text(&data, "gitdir") {
        let back = Path::new(back.trim_end()).canonicalize().ok();
        return Ok(back == Some(root.join(".git")) && data.starts_with(&common));
    }
    // A submodule: `core.worktree` of its data names the folder.
    let back = git(repo, &["config", "--get", "core.worktree"]).await;
    Ok(data == common
        && back.is_ok_and(|out| data.join(os_string(line(out))).canonicalize().ok() == Some(root)))
}

async fn git(repo: &Git, args: &[&str]) -> Result<Vec<u8>, GitError> {
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    repo.run(&args).await
}

fn error(code: ErrorCode, message: &str) -> Error {
    Error {
        code,
        message: message.into(),
        detail: None,
    }
}

/// Git ran and said no, which here means `code`.
fn refused(failure: GitError, code: ErrorCode, message: &str) -> Error {
    if failure.missing || failure.code.is_none() {
        return broken(failure);
    }
    Error {
        detail: Some(failure.stderr),
        ..error(code, message)
    }
}

fn broken(failure: GitError) -> Error {
    if failure.missing {
        return error(ErrorCode::GitMissing, "Git is not installed.");
    }
    Error {
        detail: Some(failure.stderr),
        ..Error::internal("Git failed.")
    }
}

/// The output without its final line break.
fn line(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes.pop_if(|byte| *byte == b'\n');
    bytes
}

#[cfg(unix)]
fn os_string(bytes: Vec<u8>) -> OsString {
    std::os::unix::ffi::OsStringExt::from_vec(bytes)
}

/// Git prints UTF-8 on Windows.
#[cfg(not(unix))]
fn os_string(bytes: Vec<u8>) -> OsString {
    String::from_utf8_lossy(&bytes).into_owned().into()
}

/// The files in `status --porcelain -z`. A rename or a copy has its old name as
/// one more field.
fn count(status: &[u8]) -> u32 {
    let mut fields = status.split(|byte| *byte == 0).filter(|f| !f.is_empty());
    let mut files = 0;
    while let Some(field) = fields.next() {
        files += 1;
        if field.iter().take(2).any(|x| matches!(x, b'R' | b'C')) {
            fields.next();
        }
    }
    files
}

/// The text of a file in the top folder, up to 1 MiB of it.
fn text(root: &Path, name: &str) -> Option<String> {
    let path = root.join(name);
    // A pipe or a device would never end.
    if !path.is_file() {
        return None;
    }
    let mut got = Vec::new();
    File::open(path)
        .ok()?
        .take(1 << 20)
        .read_to_end(&mut got)
        .ok()?;
    Some(String::from_utf8_lossy(&got).into_owned())
}

/// The table in docs/milestones/M3-workspace.md, task 3.1.
fn suggestions(root: &Path) -> (Option<String>, Vec<Check>) {
    let has = |name: &str| root.join(name).is_file();
    let mut setup = Vec::new();
    let mut checks = Vec::new();

    let node = [
        ("package-lock.json", "npm ci", "npm run"),
        (
            "pnpm-lock.yaml",
            "pnpm install --frozen-lockfile",
            "pnpm run",
        ),
        ("yarn.lock", "yarn install --immutable", "yarn run"),
    ];
    if let Some((_, install, run)) = node.into_iter().find(|(lock, ..)| has(lock)) {
        setup.push(install);
        let package: serde_json::Value = text(root, "package.json")
            .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default();
        for script in ["lint", "typecheck", "test"] {
            match package["scripts"][script].as_str() {
                Some(body) if !body.contains("no test specified") => {
                    checks.push(format!("{run} {script}"));
                }
                _ => {}
            }
        }
    }
    if has("Cargo.toml") {
        checks.push("cargo test".into());
    }
    if has("uv.lock") {
        setup.push("uv sync --locked");
        if text(root, "pyproject.toml").is_some_and(|t| t.contains("pytest")) {
            checks.push("uv run pytest".into());
        }
    }
    if has("go.mod") {
        checks.extend(["go vet ./...".into(), "go test ./...".into()]);
    }

    let checks = checks
        .into_iter()
        .map(|command: String| Check {
            name: command.clone(),
            command,
            timeout_s: 600,
        })
        .collect();
    ((!setup.is_empty()).then(|| setup.join(" && ")), checks)
}
