//! Who works on which task: claiming, heartbeats, cancelling and shutting down.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use devflow_engine::error::{Error, ErrorCode};
use devflow_engine::paths::DataDir;
use devflow_engine::provider::{BoxFuture, Provider};
use devflow_engine::secrets::{ApiKey, OneKey};
use devflow_engine::store::projects::Project;
use devflow_engine::store::providers::{Provider as Saved, ProviderKind};
use devflow_engine::store::{self, NewTask, Store, Task};
use devflow_engine::task::{BlockReason, State, TerminalReason};
use devflow_engine::testing::{Claim, Ending, Timing, Work, engine};
use devflow_engine::{Continue, Engine, EngineOptions, ProviderSource, Scope};
use sqlx::Connection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};

const TIMING: Timing = Timing {
    poll: Duration::from_millis(20),
    heartbeat: Duration::from_millis(50),
    stale: Duration::from_secs(5),
};

/// What the stub does with a task it was given.
#[derive(Clone, Copy)]
enum Does {
    Finish,
    /// Works until it is told to stop, and takes a moment to do so.
    UntilCancelled,
    IgnoresCancel,
    Panics,
}

struct Stub {
    does: Does,
    runs: Mutex<HashMap<String, u32>>,
    now: AtomicUsize,
    most: AtomicUsize,
    stopped: AtomicBool,
}

fn stub(does: Does) -> Arc<Stub> {
    Arc::new(Stub {
        does,
        runs: Default::default(),
        now: Default::default(),
        most: Default::default(),
        stopped: Default::default(),
    })
}

impl Stub {
    fn runs(&self) -> usize {
        self.runs.lock().unwrap().len()
    }
}

impl Work for Stub {
    fn run<'a>(&'a self, claim: &'a Claim) -> BoxFuture<'a, Result<Ending, Error>> {
        Box::pin(async move {
            *self
                .runs
                .lock()
                .unwrap()
                .entry(claim.task.id.clone())
                .or_default() += 1;
            let now = self.now.fetch_add(1, SeqCst) + 1;
            self.most.fetch_max(now, SeqCst);
            let ending = match self.does {
                Does::Finish => {
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    Ending::Finished(TerminalReason::CompletedPartial)
                }
                Does::UntilCancelled => {
                    claim.cancel.cancelled().await;
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    self.stopped.store(true, SeqCst);
                    Ending::Cancelled
                }
                Does::IgnoresCancel => {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                    Ending::Cancelled
                }
                Does::Panics => panic!("the work broke"),
            };
            self.now.fetch_sub(1, SeqCst);
            Ok(ending)
        })
    }
}

struct NoProviders;

impl ProviderSource for NoProviders {
    fn build(&self, _: &Saved) -> Result<Box<dyn Provider>, Error> {
        Err(Error {
            code: ErrorCode::Internal,
            message: "No provider in this test.".into(),
            detail: None,
        })
    }
}

struct World {
    _tmp: tempfile::TempDir,
    dir: DataDir,
    store: Store,
    project: String,
    provider: String,
}

async fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let dir = DataDir::at(tmp.path().join("data")).unwrap();
    let store = Store::open(&dir).await.unwrap();
    let keys = Arc::new(OneKey::new(ApiKey::new("k").unwrap()));
    let provider = store
        .save_provider(
            Saved {
                id: String::new(),
                kind: ProviderKind::Anthropic,
                name: "p".into(),
                base_url: "https://example.com".into(),
                needs_key: false,
                default_model: None,
                last_checked_at: None,
                last_check_error: None,
                created_at: 0,
            },
            keys,
        )
        .await
        .unwrap();
    let folder = tmp.path().join("project");
    std::fs::create_dir(&folder).unwrap();
    let project = store
        .save_project(Project {
            id: String::new(),
            name: "p".into(),
            path: folder,
            provider_id: None,
            model: None,
            setup_command: None,
            container_image: None,
            container_network: false,
            created_at: 0,
            last_opened_at: 0,
            checks: Vec::new(),
        })
        .await
        .unwrap();
    World {
        _tmp: tmp,
        dir,
        store,
        project: project.id,
        provider: provider.id,
    }
}

impl World {
    async fn task(&self) -> String {
        let new = NewTask {
            project_id: self.project.clone(),
            parent_id: None,
            prompt: "x".into(),
            provider_id: self.provider.clone(),
            model: "m".into(),
            token_limit: 1000,
            cost_limit_microusd: None,
        };
        self.store.create_task(new).await.unwrap().id
    }

    async fn engine(&self, work: Arc<Stub>) -> Arc<Engine> {
        let options = EngineOptions {
            data_dir: self.dir.clone(),
            keys: Arc::new(OneKey::new(ApiKey::new("k").unwrap())),
            providers: Arc::new(NoProviders),
        };
        engine(options, work, TIMING).await.unwrap()
    }

    async fn sql(&self, statement: String) {
        let options = SqliteConnectOptions::new()
            .filename(self.dir.database())
            .busy_timeout(Duration::from_secs(5));
        let mut db = SqliteConnection::connect_with(&options).await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
            .execute(&mut db)
            .await
            .unwrap();
        db.close().await.unwrap();
    }

    /// As another process left it: running, last heard of at `heartbeat`.
    async fn held_elsewhere(&self, task: &str, heartbeat: i64) {
        self.sql(format!(
            "UPDATE tasks SET state = 'running', runner_id = 'other',
                 heartbeat_at = {heartbeat} WHERE id = '{task}'"
        ))
        .await;
    }

    async fn state(&self, task: &str) -> Task {
        self.store.task(task).await.unwrap()
    }

    async fn until(&self, task: &str, state: State) -> Task {
        for _ in 0..1000 {
            let task = self.state(task).await;
            if task.state == state {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!(
            "the task stayed {:?}, not {state:?}",
            self.state(task).await.state
        );
    }
}

async fn wait_for(condition: impl Fn() -> bool) {
    for _ in 0..1000 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("it did not happen");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_engines_never_hold_one_task() {
    let w = world().await;
    let mut tasks = Vec::new();
    for _ in 0..50 {
        tasks.push(w.task().await);
    }
    let work = stub(Does::Finish);
    let (a, b) = (w.engine(work.clone()).await, w.engine(work.clone()).await);

    a.start(Scope::All);
    b.start(Scope::All);

    for task in &tasks {
        let done = w.until(task, State::Completed).await;
        assert_eq!(done.runner_id, None);
    }
    let runs = work.runs.lock().unwrap().clone();
    assert_eq!(runs.len(), 50);
    assert!(runs.values().all(|n| *n == 1), "{runs:?}");
    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn at_most_the_set_number_run_at_once() {
    let w = world().await;
    let mut tasks = Vec::new();
    for _ in 0..10 {
        tasks.push(w.task().await);
    }
    let work = stub(Does::Finish);
    let (a, b) = (w.engine(work.clone()).await, w.engine(work.clone()).await);

    a.start(Scope::All);
    b.start(Scope::All);

    for task in &tasks {
        w.until(task, State::Completed).await;
    }
    assert_eq!(work.most.load(SeqCst), 2);
    a.shutdown().await;
    b.shutdown().await;
}

#[tokio::test]
async fn a_stale_heartbeat_becomes_interrupted() {
    let w = world().await;
    let task = w.task().await;
    w.held_elsewhere(&task, store::now_ms() - 60_000).await;
    let engine = w.engine(stub(Does::Finish)).await;

    engine.start(Scope::All);

    let blocked = w.until(&task, State::Blocked).await;
    assert_eq!(blocked.block_reason, Some(BlockReason::Interrupted));
    assert_eq!(blocked.runner_id, None);
    engine.shutdown().await;
}

#[tokio::test]
async fn a_fresh_one_is_left_alone() {
    let w = world().await;
    let task = w.task().await;
    w.held_elsewhere(&task, store::now_ms() + 3_600_000).await;
    let engine = w.engine(stub(Does::Finish)).await;

    engine.start(Scope::All);
    tokio::time::sleep(Duration::from_millis(300)).await;

    let kept = w.state(&task).await;
    assert_eq!(kept.state, State::Running);
    assert_eq!(kept.runner_id.as_deref(), Some("other"));
    engine.shutdown().await;
}

#[tokio::test]
async fn a_runner_that_lost_its_claim_writes_nothing_more() {
    let w = world().await;
    let task = w.task().await;
    let work = stub(Does::UntilCancelled);
    let engine = w.engine(work.clone()).await;
    engine.start(Scope::All);
    wait_for(|| work.runs() == 1).await;

    w.held_elsewhere(&task, store::now_ms() + 3_600_000).await;
    let events = w.store.events_after(&task, 0).await.unwrap().len();

    // It is told to stop, and records nothing about it.
    wait_for(|| work.stopped.load(SeqCst)).await;
    engine.shutdown().await;
    assert_eq!(w.state(&task).await.state, State::Running);
    assert_eq!(w.store.events_after(&task, 0).await.unwrap().len(), events);
}

#[tokio::test]
async fn cancel_stops_running_work_and_records_it_after_it_stopped() {
    let w = world().await;
    let task = w.task().await;
    let work = stub(Does::UntilCancelled);
    let engine = w.engine(work.clone()).await;
    engine.start(Scope::All);
    wait_for(|| work.runs() == 1).await;

    let asked = engine.cancel_task(&task).await.unwrap();

    assert_eq!(asked.state, State::Running);
    assert!(asked.cancel_requested_at.is_some());
    let ended = w.until(&task, State::Cancelled).await;
    assert!(work.stopped.load(SeqCst));
    assert_eq!(
        ended.terminal_reason,
        Some(TerminalReason::CancelledByRequest)
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn cancel_from_another_process_stops_the_work() {
    let w = world().await;
    let task = w.task().await;
    let work = stub(Does::UntilCancelled);
    let engine = w.engine(work.clone()).await;
    let other = w.engine(stub(Does::Finish)).await;
    engine.start(Scope::All);
    wait_for(|| work.runs() == 1).await;

    other.cancel_task(&task).await.unwrap();

    w.until(&task, State::Cancelled).await;
    engine.shutdown().await;
}

#[tokio::test]
async fn cancel_is_immediate_when_nobody_holds_the_task() {
    let w = world().await;
    let engine = w.engine(stub(Does::Finish)).await;
    let [queued, asking, blocked] = [w.task().await, w.task().await, w.task().await];
    w.sql(format!(
        "UPDATE tasks SET state = 'needs_approval' WHERE id = '{asking}';
         UPDATE tasks SET state = 'blocked', block_reason = 'interrupted' WHERE id = '{blocked}';"
    ))
    .await;

    for task in [queued, asking, blocked] {
        let ended = engine.cancel_task(&task).await.unwrap();
        assert_eq!(ended.state, State::Cancelled);
    }
}

#[tokio::test]
async fn cancelling_an_ended_task_is_a_conflict() {
    let w = world().await;
    let engine = w.engine(stub(Does::Finish)).await;
    let task = w.task().await;
    engine.cancel_task(&task).await.unwrap();

    let error = engine.cancel_task(&task).await.unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict);
}

#[tokio::test]
async fn continuing_queues_a_blocked_task_with_what_was_changed() {
    let w = world().await;
    let engine = w.engine(stub(Does::Finish)).await;
    let task = w.task().await;
    let error = engine.continue_task(&task, Continue::default()).await;
    assert_eq!(error.unwrap_err().code, ErrorCode::Conflict);
    w.sql(format!(
        "UPDATE tasks SET state = 'blocked', block_reason = 'budget_reached' WHERE id = '{task}'"
    ))
    .await;

    let change = Continue {
        token_limit: Some(5000),
        model: Some("other".into()),
        ..Default::default()
    };
    let queued = engine.continue_task(&task, change).await.unwrap();

    assert_eq!(queued.state, State::Queued);
    assert_eq!((queued.token_limit, queued.model.as_str()), (5000, "other"));
    assert_eq!(queued.block_reason, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_marks_running_tasks_interrupted_within_5_seconds() {
    for does in [Does::UntilCancelled, Does::IgnoresCancel] {
        let w = world().await;
        let task = w.task().await;
        let work = stub(does);
        let engine = w.engine(work.clone()).await;
        engine.start(Scope::All);
        wait_for(|| work.runs() == 1).await;
        let asked = std::time::Instant::now();

        engine.shutdown().await;

        assert!(asked.elapsed() < Duration::from_secs(6));
        let blocked = w.state(&task).await;
        assert_eq!(blocked.state, State::Blocked);
        assert_eq!(blocked.block_reason, Some(BlockReason::Interrupted));
    }
}

#[tokio::test]
async fn a_panic_in_work_fails_the_task_with_internal_error() {
    let w = world().await;
    let task = w.task().await;
    let engine = w.engine(stub(Does::Panics)).await;

    engine.start(Scope::All);

    let failed = w.until(&task, State::Failed).await;
    assert_eq!(failed.terminal_reason, Some(TerminalReason::InternalError));
    engine.shutdown().await;
}

#[tokio::test]
async fn a_task_scope_runs_only_that_task() {
    let w = world().await;
    let (first, mine) = (w.task().await, w.task().await);
    let work = stub(Does::Finish);
    let engine = w.engine(work.clone()).await;

    engine.start(Scope::Task(mine.clone()));

    w.until(&mine, State::Completed).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(w.state(&first).await.state, State::Queued);
    assert_eq!(work.runs(), 1);
    engine.shutdown().await;
}

/// Lets go of its task and is slow to return, as a task that asked a question and
/// got the answer at once is.
struct LetsGo {
    db: std::path::PathBuf,
    runs: AtomicUsize,
    now: AtomicUsize,
    most: AtomicUsize,
}

impl Work for LetsGo {
    fn run<'a>(&'a self, claim: &'a Claim) -> BoxFuture<'a, Result<Ending, Error>> {
        Box::pin(async move {
            let now = self.now.fetch_add(1, SeqCst) + 1;
            self.most.fetch_max(now, SeqCst);
            let first = self.runs.fetch_add(1, SeqCst) == 0;
            if first {
                let options = SqliteConnectOptions::new()
                    .filename(&self.db)
                    .busy_timeout(Duration::from_secs(5));
                let mut db = SqliteConnection::connect_with(&options).await.unwrap();
                sqlx::query("UPDATE tasks SET runner_id = NULL, heartbeat_at = NULL WHERE id = ?")
                    .bind(&claim.task.id)
                    .execute(&mut db)
                    .await
                    .unwrap();
                db.close().await.unwrap();
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            self.now.fetch_sub(1, SeqCst);
            Ok(if first {
                Ending::Waiting
            } else {
                Ending::Finished(TerminalReason::CompletedPartial)
            })
        })
    }
}

#[tokio::test]
async fn a_task_is_not_taken_up_again_before_its_last_run_has_ended() {
    let w = world().await;
    let work = Arc::new(LetsGo {
        db: w.dir.database(),
        runs: Default::default(),
        now: Default::default(),
        most: Default::default(),
    });
    let options = EngineOptions {
        data_dir: w.dir.clone(),
        keys: Arc::new(OneKey::new(ApiKey::new("k").unwrap())),
        providers: Arc::new(NoProviders),
    };
    let engine = engine(options, work.clone(), TIMING).await.unwrap();
    let task = w.task().await;

    engine.start(Scope::All);

    for _ in 0..500 {
        if w.store.task(&task).await.unwrap().state == State::Completed {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(w.store.task(&task).await.unwrap().state, State::Completed);
    assert_eq!(work.most.load(SeqCst), 1);
    assert_eq!(work.runs.load(SeqCst), 2);
    engine.shutdown().await;
}
