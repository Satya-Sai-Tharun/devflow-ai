//! The one way the engine runs Git (docs/SECURITY.md, S9 and S13).

use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use uuid::Uuid;

use crate::error::Error;

const LIMIT: Duration = Duration::from_secs(120);
/// The most bytes kept of each of stdout and stderr.
const MOST: usize = 32 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct GitError {
    /// `None` when Git did not finish.
    pub code: Option<i32>,
    pub stderr: String,
    /// There is no `git` to run.
    pub missing: bool,
}

impl GitError {
    fn other(stderr: impl Into<String>) -> Self {
        Self {
            code: None,
            stderr: stderr.into(),
            missing: false,
        }
    }
}

pub(crate) struct Git {
    folder: PathBuf,
    /// Empty, so that Git finds no hook.
    hooks: PathBuf,
}

impl Drop for Git {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.hooks);
    }
}

impl Git {
    pub fn new(folder: &Path) -> Result<Self, Error> {
        let hooks = std::env::temp_dir().join(format!("devflow-hooks-{}", Uuid::now_v7()));
        // Fails if the name is taken, so nobody else has put a hook in it.
        fs::create_dir(&hooks)
            .map_err(|_| Error::internal("A temporary folder could not be created."))?;
        Ok(Self {
            folder: folder.into(),
            hooks,
        })
    }

    /// What Git printed, or why it failed.
    pub async fn run(&self, args: &[&OsStr]) -> Result<Vec<u8>, GitError> {
        let mut command = command();
        command.arg("-C").arg(&self.folder);
        let mut hooks = std::ffi::OsString::from("core.hooksPath=");
        hooks.push(&self.hooks);
        command.arg("-c").arg(hooks);
        for setting in [
            "core.fsmonitor=false",
            "core.quotePath=false",
            "core.longpaths=true",
            "commit.gpgSign=false",
        ] {
            command.args(["-c", setting]);
        }
        if let Some((name, rest)) = args.split_first() {
            command.arg(name);
            if ["diff", "log", "show"].iter().any(|diff| *name == *diff) {
                command.args(["--no-ext-diff", "--no-textconv"]);
            }
            command.args(rest);
        }
        finish(command).await
    }
}

/// `git`, deaf to the `GIT_*` variables of whoever started DevFlow.
fn command() -> Command {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            command.env_remove(name);
        }
    }
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        // `status` would otherwise rewrite the index of the user's folder.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

async fn finish(mut command: Command) -> Result<Vec<u8>, GitError> {
    let mut child = command.spawn().map_err(|error| GitError {
        missing: error.kind() == ErrorKind::NotFound,
        ..GitError::other("Git could not be started.")
    })?;
    let stdout = child.stdout.take().expect("piped");
    let stderr = child.stderr.take().expect("piped");
    let run = async {
        let stderr = tokio::spawn(read(stderr));
        let stdout = read(stdout).await;
        // Dropping the pipes early would leave a talkative Git blocked.
        if stdout.len() > MOST {
            return Err(GitError::other("Git printed too much."));
        }
        let stderr = stderr.await.unwrap_or_default();
        let status = child
            .wait()
            .await
            .map_err(|_| GitError::other("Git could not be waited for."))?;
        if status.success() {
            return Ok(stdout);
        }
        Err(GitError {
            code: status.code(),
            ..GitError::other(String::from_utf8_lossy(&stderr).trim())
        })
    };
    tokio::time::timeout(LIMIT, run)
        .await
        .unwrap_or_else(|_| Err(GitError::other("Git did not finish in time.")))
}

/// At most one byte more than `MOST`, which tells the caller there was too much.
async fn read(pipe: impl AsyncRead + Unpin) -> Vec<u8> {
    let mut got = Vec::new();
    // A failed read shows as a failed exit status.
    let _ = pipe.take(MOST as u64 + 1).read_to_end(&mut got).await;
    got
}

/// The version of the installed Git, or `None` when there is none.
pub async fn git_version() -> Option<String> {
    let mut command = command();
    command.arg("--version");
    let text = String::from_utf8(finish(command).await.ok()?).ok()?;
    Some(text.trim().strip_prefix("git version ")?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_diff_runs_no_external_program() {
        let folder = tempfile::tempdir().unwrap();
        let git = Git::new(folder.path()).unwrap();
        let run = async |args: &[&str]| {
            let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
            git.run(&args).await
        };
        run(&["init", "-q"]).await.unwrap();
        fs::write(folder.path().join("a"), "one\n").unwrap();
        run(&["add", "a"]).await.unwrap();
        run(&["config", "diff.external", "no-such-program"])
            .await
            .unwrap();
        fs::write(folder.path().join("a"), "two\n").unwrap();

        let out = run(&["diff"]).await.unwrap();

        assert!(String::from_utf8_lossy(&out).contains("+two"));
    }
}
