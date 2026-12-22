//! Running one command in a container, through Docker or Podman (ADR 0024).
//! One container for each command, so that removing it ends everything in it.

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use tokio::process::Command;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::command::{self, CommandResult, End, shorten, watch, without_keys};
use crate::error::{Error, ErrorCode};
use crate::store::new_id;

/// Time for the runtime to answer a question about itself or remove a container.
const ANSWER: Duration = Duration::from_secs(30);
/// Time to keep what setup installed.
const KEEPING: Duration = Duration::from_secs(600);
const MEMORY: &str = "4g";
const PROCESSES: &str = "512";

/// The container of one task's commands.
#[derive(Debug, Clone)]
pub struct Container {
    /// `docker` or `podman`.
    pub runtime: String,
    pub image: String,
    /// The name of the task's copy, to find what belongs to it.
    pub task: String,
    pub network: bool,
}

/// Where the commands of a task run.
#[derive(Debug, Clone)]
pub enum Place {
    Computer,
    Container(Container),
}

impl Place {
    pub async fn run(
        &self,
        command: &str,
        folder: &Path,
        limit: Duration,
        cancel: &CancellationToken,
        on_output: &mut (dyn FnMut(&str) + Send),
    ) -> Result<CommandResult, Error> {
        match self {
            Self::Computer => command::run(command, folder, limit, cancel, on_output).await,
            Self::Container(it) => it.run(command, folder, limit, cancel, on_output).await,
        }
    }
}

/// The first of Docker and Podman that answers.
pub async fn find_runtime() -> Result<String, Error> {
    for name in ["docker", "podman"] {
        if answer(name, &["version"]).await.is_ok() {
            return Ok(name.into());
        }
    }
    Err(unavailable(
        "This project runs its commands in a container, and neither Docker nor Podman answers.",
        None,
    ))
}

impl Container {
    /// As `command::run`, with `folder` as the only thing of this computer inside.
    pub async fn run(
        &self,
        command: &str,
        folder: &Path,
        limit: Duration,
        cancel: &CancellationToken,
        on_output: &mut (dyn FnMut(&str) + Send),
    ) -> Result<CommandResult, Error> {
        self.one(command, folder, limit, cancel, on_output, false)
            .await
    }

    /// `run`, and when the command succeeds, keeps what it installed: the
    /// container becomes the task's own image.
    pub async fn set_up(
        &self,
        command: &str,
        folder: &Path,
        limit: Duration,
        cancel: &CancellationToken,
        on_output: &mut (dyn FnMut(&str) + Send),
    ) -> Result<CommandResult, Error> {
        self.one(command, folder, limit, cancel, on_output, true)
            .await
    }

    /// The name of the task's own image.
    pub fn tag(&self) -> String {
        format!("devflow-task:{}", self.task)
    }

    /// Whether setup left an image, made from the image the project names now.
    pub async fn is_set_up(&self) -> bool {
        let format = "{{index .Config.Labels \"devflow.base\"}}";
        answer(
            &self.runtime,
            &["image", "inspect", "--format", format, &self.tag()],
        )
        .await
        .is_ok_and(|base| base.trim() == self.image)
    }

    /// Fetches the image when it is not on this computer. `false` when cancelled
    /// or out of time.
    pub async fn fetch(&self, limit: Duration, cancel: &CancellationToken) -> Result<bool, Error> {
        if answer(&self.runtime, &["image", "inspect", &self.image])
            .await
            .is_ok()
        {
            return Ok(true);
        }
        let mut pull = self.program();
        pull.args(["pull", &self.image]);
        let pulled = watch(pull, limit, cancel, &mut |_| {}).await?;
        match (pulled.end, pulled.exit_code) {
            (End::Exited, Some(0)) => Ok(true),
            (End::Exited, _) => Err(unavailable(
                "The container image could not be fetched.",
                Some(shorten(&pulled.output, 2000)),
            )),
            _ => Ok(false),
        }
    }

    async fn one(
        &self,
        command: &str,
        folder: &Path,
        limit: Duration,
        cancel: &CancellationToken,
        on_output: &mut (dyn FnMut(&str) + Send),
        keep: bool,
    ) -> Result<CommandResult, Error> {
        let git = folder.join(".git");
        // The host's Git reads it, so no command may change what it says.
        let kept =
            std::fs::read(&git).map_err(|e| broken("The task's copy has no readable .git.", e))?;
        let name = format!("devflow-{}", new_id());
        let started = Instant::now();

        // Made first, so that there is a container to remove before anything runs.
        // Pulling a missing image happens here.
        let create = self.create(&name, command, folder, &git)?;
        let made = watch(create, limit, cancel, &mut |_| {}).await?;
        if made.end != End::Exited {
            self.remove(&name).await;
            return Ok(made);
        }
        if made.exit_code != Some(0) {
            return Err(unavailable(
                "The container could not be made.",
                Some(shorten(&made.output, 2000)),
            ));
        }

        let mut start = self.program();
        start.args(["start", "--attach", &name]);
        let left = limit.saturating_sub(started.elapsed());
        let result = watch(start, left, cancel, on_output).await;
        let succeeded = matches!(&result, Ok(done) if done.exit_code == Some(0));
        let kept_as_image = if keep && succeeded {
            let base = format!("LABEL devflow.base={}", self.image);
            let commit = ["commit", "--change", &base, &name, &self.tag()];
            answer_within(KEEPING, &self.runtime, &commit)
                .await
                .map(drop)
        } else {
            Ok(())
        };
        self.remove(&name).await;
        // The mount does not cover every way to it: a folder that ignores letter
        // case has other names for the file.
        if std::fs::read(&git).ok().as_deref() != Some(&kept[..]) {
            let _ = std::fs::remove_file(&git);
            std::fs::write(&git, &kept).map_err(|e| broken(".git could not be restored.", e))?;
        }
        kept_as_image?;
        result
    }

    /// Removes the containers of this task that a stopped or killed run left.
    pub async fn remove_leftovers(&self) -> Result<(), Error> {
        let filter = format!("label=devflow.task={}", self.task);
        let ids = answer(&self.runtime, &["ps", "-aq", "--filter", &filter]).await?;
        for id in ids.lines() {
            self.remove(id).await;
        }
        Ok(())
    }

    async fn remove(&self, name: &str) {
        // Nothing to do when it fails: the next run of the task tries again.
        let _ = answer(&self.runtime, &["rm", "--force", name]).await;
    }

    fn program(&self) -> Command {
        program(&self.runtime)
    }

    fn create(
        &self,
        name: &str,
        command: &str,
        folder: &Path,
        git: &Path,
    ) -> Result<Command, Error> {
        let mount = |from: &Path, to: &str| match from.to_str() {
            // The comma parts the fields of `--mount`.
            Some(from) if !from.contains(',') => Ok(format!("type=bind,source={from},target={to}")),
            _ => Err(unavailable(
                "A folder with a comma in its name cannot be used in a container.",
                None,
            )),
        };
        let mut create = self.program();
        create
            .args(["create", "--name", name])
            .args(["--label", &format!("devflow.task={}", self.task)])
            // Or the shell is process 1 and ignores signals.
            .arg("--init")
            .args(["--memory", MEMORY, "--pids-limit", PROCESSES])
            .args(["--cap-drop", "ALL", "--security-opt", "no-new-privileges"])
            .args(["--mount", &mount(folder, "/work")?])
            .args([
                "--mount",
                &format!("{},readonly", mount(git, "/work/.git")?),
            ])
            .args(["--workdir", "/work", "--env", "HOME=/tmp"]);
        if !self.network {
            create.args(["--network", "none"]);
        }
        // Or the files a command makes belong to root.
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;
            let owner = std::fs::metadata(folder)
                .map_err(|e| broken("The task's copy cannot be read.", e))?;
            if self.runtime.ends_with("podman") {
                create.arg("--userns=keep-id");
            }
            create.args(["--user", &format!("{}:{}", owner.uid(), owner.gid())]);
        }
        // The image's own entry point would otherwise get the command.
        create
            .args(["--entrypoint", "/bin/sh"])
            .arg(&self.image)
            .args(["-c", command]);
        Ok(create)
    }
}

/// Removes the image of the task whose copy is at `tree`.
pub(crate) async fn forget_image_of(tree: &Path) {
    let Some(task) = tree.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    if let Ok(runtime) = find_runtime().await {
        // A task that never ran setup has none.
        let tag = format!("devflow-task:{task}");
        let _ = answer(&runtime, &["rmi", "--force", &tag]).await;
    }
}

fn program(runtime: &str) -> Command {
    let mut command = Command::new(runtime);
    without_keys(&mut command);
    command
}

/// What the runtime printed for a short question.
async fn answer(runtime: &str, args: &[&str]) -> Result<String, Error> {
    answer_within(ANSWER, runtime, args).await
}

async fn answer_within(limit: Duration, runtime: &str, args: &[&str]) -> Result<String, Error> {
    let failed = |detail: String| unavailable("Docker or Podman did not answer.", Some(detail));
    let mut command = program(runtime);
    command.args(args).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let out = timeout(limit, command.output())
        .await
        .map_err(|_| failed("No answer in time.".into()))?
        .map_err(|e| failed(e.to_string()))?;
    if !out.status.success() {
        return Err(failed(shorten(&String::from_utf8_lossy(&out.stderr), 2000)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn unavailable(message: &str, detail: Option<String>) -> Error {
    Error {
        // Not `InvalidInput`, which the loop hands to the model as a failed call:
        // without its container a task stops.
        code: ErrorCode::Internal,
        message: message.into(),
        detail,
    }
}

fn broken(message: &str, cause: std::io::Error) -> Error {
    Error {
        detail: Some(cause.to_string()),
        ..Error::internal(message)
    }
}
