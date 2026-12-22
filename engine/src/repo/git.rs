//! The one way the engine runs Git (docs/SECURITY.md, S9 and S13).

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use uuid::Uuid;

use crate::error::{Error, ErrorCode};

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

impl From<GitError> for Error {
    fn from(failure: GitError) -> Self {
        if failure.missing {
            return Error {
                code: ErrorCode::GitMissing,
                message: "Git is not installed.".into(),
                detail: None,
            };
        }
        Error {
            detail: Some(failure.stderr),
            ..Error::internal("Git failed.")
        }
    }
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
    /// Works with this index, not the folder's.
    index: Option<PathBuf>,
}

impl Drop for Git {
    fn drop(&mut self) {
        // Git LFS writes its hooks into it.
        let _ = fs::remove_dir_all(&self.hooks);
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
            index: None,
        })
    }

    /// Where a short-lived file can be. No name of a hook.
    pub fn scratch(&self, name: &str) -> PathBuf {
        self.hooks.join(name)
    }

    /// From now on `add` and the like leave the index of the folder alone.
    pub fn use_own_index(&mut self) {
        self.index = Some(self.scratch("index"));
    }

    /// `run` for arguments that are text.
    pub async fn text(&self, args: &[&str]) -> Result<Vec<u8>, GitError> {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        self.run(&args).await
    }

    /// What Git printed, or why it failed.
    pub async fn run(&self, args: &[&OsStr]) -> Result<Vec<u8>, GitError> {
        // Read each time: a command of a task can write `.git/config`.
        let reads_only = args
            .first()
            .is_some_and(|name| ["status", "diff", "diff-tree"].iter().any(|n| *name == *n));
        let filters = overrides(&self.program_config().await?, reads_only)?;
        // An older Git would ignore the settings below without a word.
        if !filters.is_empty() && !git_version().await.is_some_and(|v| reads_env_config(&v)) {
            return Err(GitError::other(
                "This repository names programs of its own. Git 2.31 or newer is needed to turn them off.",
            ));
        }
        let mut command = command();
        let mut settings = filters;
        // Git LFS downloads with its own client, which `GIT_ALLOW_PROTOCOL` does not
        // stop. Content that is not on this computer stays a pointer file.
        // A port nothing can listen on. It has to be `http`: Git LFS takes other
        // schemes for SSH and starts the program that does it.
        settings.push(("lfs.url".into(), "http://127.0.0.1:0/".into()));
        settings.push(("http.proxy".into(), String::new()));
        settings.push(("lfs.skipdownloaderrors".into(), "true".into()));
        // Who commits in a task's copy, whatever the user has configured.
        for who in ["user", "author", "committer"] {
            settings.push((format!("{who}.name"), "DevFlow".into()));
            settings.push((format!("{who}.email"), "devflow@localhost".into()));
        }
        // Not `-c`, which would split a filter name that has `=` in it.
        command.env("GIT_CONFIG_COUNT", settings.len().to_string());
        for (n, (key, value)) in settings.iter().enumerate() {
            command.env(format!("GIT_CONFIG_KEY_{n}"), key);
            command.env(format!("GIT_CONFIG_VALUE_{n}"), value);
        }
        command.arg("-C").arg(&self.folder);
        if let Some(index) = &self.index {
            command.env("GIT_INDEX_FILE", index);
        }
        let mut hooks = std::ffi::OsString::from("core.hooksPath=");
        hooks.push(&self.hooks);
        command.arg("-c").arg(hooks);
        for setting in [
            "core.fsmonitor=false",
            "core.quotePath=false",
            "core.longpaths=true",
            "commit.gpgSign=false",
            // Would fail `add` over line endings the user's checkout converts anyway.
            "core.safecrlf=false",
        ] {
            command.args(["-c", setting]);
        }
        if let Some((name, rest)) = args.split_first() {
            command.arg(name);
            if ["diff", "log", "show"].iter().any(|diff| *name == *diff) {
                command.args(["--no-ext-diff", "--no-textconv"]);
            }
            // Inside a submodule its own filters would run, which are not read here.
            if ["diff", "status"].iter().any(|look| *name == *look) {
                command.arg("--ignore-submodules=dirty");
            }
            command.args(rest);
        }
        finish(command).await
    }

    /// The settings of every scope that name programs. Reading them runs nothing.
    async fn program_config(&self) -> Result<Vec<u8>, GitError> {
        let mut command = command();
        command.arg("-C").arg(&self.folder).args([
            "config",
            "--includes",
            "--show-scope",
            "-z",
            "--get-regexp",
            r"^(filter\..*\.(clean|smudge|process)|hook\..*\.(command|event)|lfs\.(extension|customtransfer)\..*)$",
        ]);
        match finish(command).await {
            // Nothing is set.
            Err(GitError { code: Some(1), .. }) => Ok(Vec::new()),
            found => found,
        }
    }
}

/// `GIT_CONFIG_COUNT` came with Git 2.31.
fn reads_env_config(version: &str) -> bool {
    let mut parts = version.split('.').map(|part| part.parse::<u32>().ok());
    (parts.next().flatten(), parts.next().flatten()) >= (Some(2), Some(31))
}

/// What a repository may set itself: the commands of `git lfs install --local`.
const LFS: [&str; 5] = [
    "git-lfs clean -- %f",
    "git-lfs smudge -- %f",
    "git-lfs smudge --skip -- %f",
    "git-lfs filter-process",
    "git-lfs filter-process --skip",
];

/// The settings that take the programs of the repository's own configuration out
/// of the filters and hooks, leaving the user's and Git LFS (docs/SECURITY.md, S13).
fn overrides(config: &[u8], reads_only: bool) -> Result<Vec<(String, String)>, GitError> {
    // A name read wrongly would be overridden wrongly, and its program would run.
    let utf8 = |bytes| {
        std::str::from_utf8(bytes)
            .map_err(|_| GitError::other("A setting of this repository is not UTF-8."))
    };
    // Per key: the value of the user or the system, and the one of the repository.
    let mut keys: BTreeMap<String, [Option<String>; 2]> = BTreeMap::new();
    let mut fields = config.split(|byte| *byte == 0);
    while let (Some(scope), Some(entry)) = (fields.next(), fields.next()) {
        let entry = utf8(entry)?;
        let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
        let repository = matches!(scope, b"local" | b"worktree");
        keys.entry(key.into()).or_default()[usize::from(repository)] = Some(value.into());
    }
    // Git LFS runs the programs named in these, so with them it cannot be trusted.
    // A transfer program runs only when content is fetched, which reading never does.
    let lfs_is_changed = keys.iter().any(|(key, [_, repository])| {
        repository.is_some()
            && (key.starts_with("lfs.extension.")
                || key.starts_with("lfs.customtransfer.") && !reads_only)
    });

    let mut out = Vec::new();
    for (key, [user, repository]) in &keys {
        if let Some(hook) = key.strip_prefix("hook.") {
            if repository.is_some() {
                let (hook, _) = hook.rsplit_once('.').expect("matched by the pattern");
                out.push((format!("hook.{hook}.enabled"), "false".into()));
            }
            continue;
        }
        let Some(name) = key.strip_prefix("filter.") else {
            continue;
        };
        let effective = repository.as_ref().or(user.as_ref());
        if lfs_is_changed && effective.is_some_and(|v| v.starts_with("git-lfs ")) {
            out.push((key.clone(), String::new()));
        } else if repository
            .as_ref()
            .is_some_and(|v| !LFS.contains(&v.as_str()))
        {
            out.push((key.clone(), user.clone().unwrap_or_default()));
        } else {
            continue;
        }
        // A required filter without a program is an error.
        if out.last().is_some_and(|(_, value)| value.is_empty()) {
            let (driver, _) = name.rsplit_once('.').expect("matched by the pattern");
            out.push((format!("filter.{driver}.required"), "false".into()));
        }
    }
    Ok(out)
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
        // A partial clone would fetch what it lacks, with a program it names.
        .env("GIT_NO_LAZY_FETCH", "1")
        // No command here uses the network. Also covers Git without the line above.
        .env("GIT_ALLOW_PROTOCOL", "none")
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

    fn config(entries: &[(&str, &str, &str)]) -> Vec<u8> {
        let entry = |(scope, key, value): &(&str, &str, &str)| format!("{scope}\0{key}\n{value}\0");
        entries.iter().map(entry).collect::<String>().into_bytes()
    }

    fn pairs(entries: &[(&str, &str)]) -> Vec<(String, String)> {
        entries
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect()
    }

    #[test]
    fn only_the_user_and_git_lfs_name_filter_programs() {
        let found = config(&[
            ("global", "filter.a.clean", "mine"),
            ("local", "filter.a.clean", "theirs"),
            ("worktree", "filter.b.smudge", "theirs"),
            ("global", "filter.c.clean", "mine"),
            ("local", "filter.lfs.clean", "git-lfs clean -- %f"),
            (
                "local",
                "filter.d.process",
                "git-lfs filter-process; theirs",
            ),
        ]);
        assert_eq!(
            overrides(&found, true).unwrap(),
            pairs(&[
                ("filter.a.clean", "mine"),
                ("filter.b.smudge", ""),
                ("filter.b.required", "false"),
                ("filter.d.process", ""),
                ("filter.d.required", "false"),
            ])
        );
    }

    #[tokio::test]
    async fn hooks_named_in_the_repository_do_not_run() {
        let folder = tempfile::tempdir().unwrap();
        let git = Git::new(folder.path()).unwrap();
        let run = async |args: &[&str]| {
            let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
            git.run(&args).await.unwrap()
        };
        run(&["init", "-q"]).await;
        run(&["config", "hook.x.command", "echo ran >> marker"]).await;
        run(&["config", "hook.x.event", "post-index-change"]).await;
        fs::write(folder.path().join("a"), "one\n").unwrap();

        run(&["add", "a"]).await;

        assert!(!folder.path().join("marker").exists());
    }

    #[test]
    fn the_hooks_folder_goes_with_its_files() {
        let git = Git::new(Path::new(".")).unwrap();
        let hooks = git.hooks.clone();
        // Git LFS writes its hooks there.
        fs::write(hooks.join("post-checkout"), "x").unwrap();

        drop(git);

        assert!(!hooks.exists());
    }

    #[test]
    fn old_git_is_known() {
        assert!(reads_env_config("2.31.0"));
        assert!(reads_env_config("2.55.0.windows.3"));
        assert!(!reads_env_config("2.30.9"));
        assert!(!reads_env_config("unknown"));
    }

    #[test]
    fn programs_for_git_lfs_in_the_repository_turn_it_off() {
        let found = config(&[
            ("global", "filter.lfs.clean", "git-lfs clean -- %f"),
            ("local", "lfs.extension.x.clean", "theirs"),
        ]);
        let off = pairs(&[("filter.lfs.clean", ""), ("filter.lfs.required", "false")]);
        assert_eq!(overrides(&found, true).unwrap(), off);

        let transfer = config(&[
            ("global", "filter.lfs.clean", "git-lfs clean -- %f"),
            ("local", "lfs.customtransfer.x.path", "theirs"),
        ]);
        assert_eq!(overrides(&transfer, true).unwrap(), pairs(&[]));
        assert_eq!(overrides(&transfer, false).unwrap(), off);
    }
}
