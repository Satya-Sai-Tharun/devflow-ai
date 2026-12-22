//! Who works on which task. A task is claimed in the database, so that the app
//! and the command line never work on one task together.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::sync::{Notify, broadcast};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::agent::Agent;
use crate::error::Error;
use crate::paths::DataDir;
use crate::provider::{BoxFuture, Provider};
use crate::repo::worktree;
use crate::secrets::KeyStore;
use crate::store::providers::Provider as Saved;
use crate::store::{Store, Task, new_id, now_ms};
use crate::task::{BlockReason, State, TerminalReason};
use crate::wire::Live;

/// How long `shutdown` waits for work to stop on its own.
const STOP: Duration = Duration::from_secs(4);
/// A follower that is this far behind loses pieces, never stored events.
const LIVE: usize = 256;

pub struct EngineOptions {
    pub data_dir: DataDir,
    pub keys: Arc<dyn KeyStore>,
    pub providers: Arc<dyn ProviderSource>,
}

pub trait ProviderSource: Send + Sync {
    fn build(&self, provider: &Saved) -> Result<Box<dyn Provider>, Error>;
}

/// Which tasks this engine runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Every queued task, for the app.
    All,
    /// One task, for the command line.
    Task(String),
}

/// What the user changes when continuing a paused task.
#[derive(Debug, Clone, Default)]
pub struct Continue {
    pub token_limit: Option<i64>,
    /// `Some(None)` removes the limit.
    pub cost_limit_microusd: Option<Option<i64>>,
    pub provider_id: Option<String>,
    pub model: Option<String>,
}

/// The user's answer to a question about a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    AllowOnce,
    AllowAlways,
    Decline,
    Stop,
}

/// A task this process holds.
#[derive(Debug, Clone)]
pub struct Claim {
    pub task: Task,
    pub runner_id: String,
    /// Set when the work must stop: cancelled, shut down or no longer held.
    pub cancel: CancellationToken,
}

/// What is done with a claimed task.
pub trait Work: Send + Sync {
    fn run<'a>(&'a self, claim: &'a Claim) -> BoxFuture<'a, Result<Ending, Error>>;
}

/// How the work on a task stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Finished(TerminalReason),
    Blocked(BlockReason),
    /// For the user's decision.
    Waiting,
    Cancelled,
}

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// How often to look for work and for requests to stop.
    pub poll: Duration,
    pub heartbeat: Duration,
    /// A task not heard of for this long is interrupted.
    pub stale: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            poll: Duration::from_secs(1),
            heartbeat: Duration::from_secs(5),
            stale: Duration::from_secs(30),
        }
    }
}

struct Run {
    cancel: CancellationToken,
    /// Ends the work when it does not stop when asked.
    work: tokio::task::AbortHandle,
    supervisor: JoinHandle<()>,
}

pub struct Engine {
    options: EngineOptions,
    store: Store,
    id: String,
    work: Arc<dyn Work>,
    timing: Timing,
    /// Pieces of replies and output, to whoever follows a task.
    pub(crate) live: broadcast::Sender<(String, Live)>,
    wake: Notify,
    stopping: CancellationToken,
    runs: Mutex<HashMap<String, Run>>,
    looking: Mutex<Option<JoinHandle<()>>>,
    /// The diagnostics the user was last shown, which alone can be saved.
    shown: Mutex<Option<String>>,
}

/// An engine that gives its tasks to `work`.
#[cfg(feature = "fake-provider")]
pub async fn engine(
    options: EngineOptions,
    work: Arc<dyn Work>,
    timing: Timing,
) -> Result<Arc<Engine>, Error> {
    let store = Store::open(&options.data_dir).await?;
    let live = broadcast::Sender::new(LIVE);
    Ok(assemble(options, store, work, timing, live))
}

fn assemble(
    options: EngineOptions,
    store: Store,
    work: Arc<dyn Work>,
    timing: Timing,
    live: broadcast::Sender<(String, Live)>,
) -> Arc<Engine> {
    Arc::new(Engine {
        options,
        store,
        id: new_id(),
        work,
        timing,
        live,
        wake: Notify::new(),
        shown: Mutex::new(None),
        stopping: CancellationToken::new(),
        runs: Default::default(),
        looking: Default::default(),
    })
}

/// A poisoned lock still holds what it held.
fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Engine {
    pub async fn open(options: EngineOptions) -> Result<Arc<Engine>, Error> {
        let store = Store::open(&options.data_dir).await?;
        let live = broadcast::Sender::new(LIVE);
        let agent = Arc::new(Agent {
            store: store.clone(),
            data_dir: options.data_dir.clone(),
            providers: options.providers.clone(),
            live: live.clone(),
        });
        Ok(assemble(options, store, agent, Timing::default(), live))
    }

    pub fn data_dir(&self) -> &DataDir {
        &self.options.data_dir
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn keys(&self) -> Arc<dyn KeyStore> {
        self.options.keys.clone()
    }

    pub fn providers(&self) -> Arc<dyn ProviderSource> {
        self.options.providers.clone()
    }

    /// Looks for work until `shutdown`. Called once.
    pub fn start(self: &Arc<Self>, scope: Scope) {
        let engine = self.clone();
        let looking = tokio::spawn(async move { engine.look(scope).await });
        *held(&self.looking) = Some(looking);
    }

    async fn look(self: Arc<Self>, scope: Scope) {
        self.sweep().await;
        let mut beat = Instant::now();
        while !self.stopping.is_cancelled() {
            if beat.elapsed() >= self.timing.heartbeat {
                beat = Instant::now();
                // Only for work that is running: a task whose end could not be
                // recorded goes stale, and is then interrupted.
                for id in self.running() {
                    report(self.store.heartbeat(&id, &self.id).await);
                }
            }
            let stale = self.timing.stale.as_millis() as i64;
            report(self.store.interrupt_stale(now_ms() - stale).await);
            report(self.store.expire_approvals().await);
            self.heed().await;
            report(self.take(&scope).await);
            tokio::select! {
                () = tokio::time::sleep(self.timing.poll) => {}
                () = self.wake.notified() => {}
                () = self.stopping.cancelled() => {}
            }
        }
    }

    /// Removes the worktrees of tasks that are gone.
    async fn sweep(&self) {
        let dir = &self.options.data_dir;
        match self.store.worktree_folders(dir.worktrees()).await {
            Ok(known) => {
                let known: HashSet<_> = known.into_iter().collect();
                report(worktree::sweep(dir, &known).await.map(drop));
            }
            Err(error) => report(Err(error)),
        }
    }

    /// How many tasks this process is working on.
    pub fn working(&self) -> usize {
        held(&self.runs).len()
    }

    fn running(&self) -> Vec<String> {
        held(&self.runs).keys().cloned().collect()
    }

    /// Stops the work on tasks that were cancelled or taken from this engine.
    async fn heed(&self) {
        for id in self.running() {
            let Ok(task) = self.store.task(&id).await else {
                continue;
            };
            let ours = task.state == State::Running && task.runner_id.as_deref() == Some(&self.id);
            if (!ours || task.cancel_requested_at.is_some())
                && let Some(run) = held(&self.runs).get(&id)
            {
                run.cancel.cancel();
            }
        }
    }

    /// Claims and starts tasks while there is room.
    async fn take(self: &Arc<Self>, scope: &Scope) -> Result<(), Error> {
        let only = match scope {
            Scope::All => None,
            Scope::Task(id) => Some(id.as_str()),
        };
        let most = self.store.settings().await?.max_running;
        while !self.stopping.is_cancelled() {
            // Never one whose last run here has not ended: its ending would be
            // recorded for the new one.
            let ours = self.running();
            let Some(task) = self.store.claim_next(&self.id, only, most, &ours).await? else {
                break;
            };
            self.launch(task);
        }
        Ok(())
    }

    fn launch(self: &Arc<Self>, task: Task) {
        let id = task.id.clone();
        let claim = Claim {
            task,
            runner_id: self.id.clone(),
            cancel: CancellationToken::new(),
        };
        let cancel = claim.cancel.clone();
        let work = self.work.clone();
        // A task of its own, so that a panic ends only it.
        let running = tokio::spawn(async move { work.run(&claim).await });
        let abort = running.abort_handle();
        let engine = self.clone();
        // Held while the supervisor starts, so that it cannot remove the entry first.
        let mut runs = held(&self.runs);
        let of = id.clone();
        let supervisor = tokio::spawn(async move {
            let ended = running.await;
            let stopping = engine.stopping.is_cancelled();
            let ending = match ended {
                // Stopped because DevFlow closes, not because the user cancelled.
                Ok(Ok(Ending::Cancelled)) | Ok(Err(_)) | Err(_) if stopping => {
                    Ending::Blocked(BlockReason::Interrupted)
                }
                Ok(Ok(ending)) => ending,
                Ok(Err(error)) => {
                    tracing::error!(task = %of, code = error.code.as_str(), "the task failed");
                    Ending::Finished(TerminalReason::InternalError)
                }
                Err(_) => {
                    tracing::error!(task = %of, "the work on a task panicked");
                    Ending::Finished(TerminalReason::InternalError)
                }
            };
            report(engine.store.end_run(&of, &engine.id, ending).await);
            held(&engine.runs).remove(&of);
            // There is room for another one.
            engine.wake.notify_one();
        });
        runs.insert(
            id,
            Run {
                cancel,
                work: abort,
                supervisor,
            },
        );
    }

    /// Stops the work and records its tasks as interrupted.
    pub async fn shutdown(&self) {
        self.stopping.cancel();
        let looking = held(&self.looking).take();
        if let Some(looking) = looking {
            let _ = looking.await;
        }
        let runs: Vec<Run> = held(&self.runs).drain().map(|(_, run)| run).collect();
        for run in &runs {
            run.cancel.cancel();
        }
        let deadline = Instant::now() + STOP;
        for mut run in runs {
            if tokio::time::timeout_at(deadline, &mut run.supervisor)
                .await
                .is_err()
            {
                // The supervisor sees the end and records it.
                run.work.abort();
                let _ = tokio::time::timeout(Duration::from_millis(500), run.supervisor).await;
            }
        }
    }

    pub async fn cancel_task(&self, id: &str) -> Result<Task, Error> {
        let task = self.store.request_cancel(id).await?;
        if let Some(run) = held(&self.runs).get(id) {
            run.cancel.cancel();
        }
        Ok(task)
    }

    /// Only ever called for the user: no part of the agent reaches it (S4).
    pub async fn decide_approval(
        &self,
        approval_id: &str,
        decision: Decision,
    ) -> Result<Task, Error> {
        let task = self.store.decide(approval_id, decision).await;
        self.wake.notify_one();
        self.store.task(&task?).await
    }

    /// A new task that goes on where a finished one ended.
    pub async fn follow_up(&self, task_id: &str, prompt: &str) -> Result<Task, Error> {
        let task = self.store.follow_up(task_id, prompt).await?;
        self.wake.notify_one();
        Ok(task)
    }

    /// Deletes a task that is not running, and its copy when no other task uses it.
    pub async fn delete_task(&self, task_id: &str) -> Result<(), Error> {
        if let Some(left) = self.store.delete_task(task_id).await? {
            // Only ever a folder of DevFlow's own, whatever the database says.
            if left.tree.path.parent() != Some(self.options.data_dir.worktrees().as_path()) {
                tracing::warn!("the task's folder is not in the data folder, and is left");
                return Ok(());
            }
            // A folder that stays is swept at a later start. Its branch stays too.
            if let Err(error) = worktree::remove(&left.project, &left.tree, left.keep_branch).await
            {
                tracing::warn!(branch = %left.tree.branch, "the copy could not be removed");
                report(Err(error));
            }
            // Also when the setting was cleared since the image was made.
            crate::tools::container::forget_image_of(&left.tree.path).await;
        }
        Ok(())
    }

    pub(crate) fn shown(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        held(&self.shown)
    }

    /// Removes a project and what its tasks made: copies, images and the
    /// branches the user did not keep. Its folder stays.
    pub async fn remove_project(&self, project_id: &str) -> Result<(), Error> {
        self.store.project(project_id).await?;
        if self.store.any_running(Some(project_id)).await? {
            return Err(Error {
                code: crate::error::ErrorCode::Conflict,
                message: "Cancel its running tasks first.".into(),
                detail: None,
            });
        }
        // Oldest first, as work that a later task goes on with is deleted from its start.
        for id in self.store.task_ids(Some(project_id)).await? {
            self.delete_task(&id).await?;
        }
        self.store.delete_project(project_id).await
    }

    pub async fn continue_task(&self, id: &str, change: Continue) -> Result<Task, Error> {
        let task = self.store.resume(id, change).await?;
        self.wake.notify_one();
        Ok(task)
    }
}

/// The loop goes on: what failed is tried again at the next look.
fn report(result: Result<(), Error>) {
    if let Err(error) = result {
        tracing::warn!(code = error.code.as_str(), "{}", error.message);
    }
}
