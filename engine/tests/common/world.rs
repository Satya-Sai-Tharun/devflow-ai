//! An engine with a scripted model and a real repository.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use devflow_engine::error::Error;
use devflow_engine::paths::DataDir;
use devflow_engine::provider::fake::{Fake, Step};
use devflow_engine::provider::{
    Block, BoxFuture, ModelInfo, Provider, ProviderError, Reply, Request, Stop, Usage,
};
use devflow_engine::secrets::{ApiKey, OneKey};
use devflow_engine::store::projects::Project;
use devflow_engine::store::providers::{Provider as Saved, ProviderKind};
use devflow_engine::store::{EventKind, NewTask, Store, Task};
use devflow_engine::task::State;
use devflow_engine::{Engine, EngineOptions, ProviderSource, Scope};
use serde_json::{Value, json};
use sqlx::Connection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};

use super::repo;

pub struct Shared(Arc<Fake>);

impl Provider for Shared {
    fn complete<'a>(
        &'a self,
        request: &'a Request,
        on_text: &'a mut (dyn FnMut(&str) + Send),
    ) -> BoxFuture<'a, Result<Reply, ProviderError>> {
        self.0.complete(request, on_text)
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, ProviderError>> {
        self.0.models()
    }
}

pub struct Source(Arc<Fake>);

impl Source {
    pub fn new(fake: Arc<Fake>) -> Self {
        Self(fake)
    }
}

impl ProviderSource for Source {
    fn build(&self, _: &Saved) -> Result<Box<dyn Provider>, Error> {
        Ok(Box::new(Shared(self.0.clone())))
    }
}

pub fn reply(stop: Stop, content: Vec<Block>) -> Step {
    Step::Reply(Reply {
        content,
        stop,
        usage: Usage {
            input: 10,
            output: 5,
            ..Usage::default()
        },
    })
}

pub fn text(text: &str) -> Block {
    Block::Text { text: text.into() }
}

pub fn call(id: &str, name: &str, input: Value) -> Block {
    Block::ToolUse {
        id: id.into(),
        name: name.into(),
        input,
    }
}

pub fn tools(blocks: Vec<Block>) -> Step {
    reply(Stop::ToolUse, blocks)
}

pub fn finish(summary: &str) -> Step {
    tools(vec![call("f", "finish", json!({ "summary": summary }))])
}

pub fn write_call(id: &str, path: &str, content: &str) -> Block {
    call(
        id,
        "write_file",
        json!({ "path": path, "content": content }),
    )
}

pub struct World {
    pub tmp: tempfile::TempDir,
    pub user: tempfile::TempDir,
    pub store: Store,
    pub engine: Arc<Engine>,
    pub fake: Arc<Fake>,
    pub project: Project,
    pub provider: String,
}

/// A repository with `files`, a project for it, and an engine that hears `script`.
pub async fn world(files: &[(&str, &str)], script: Vec<Step>, setup: Option<&str>) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let user = repo(files);
    let dir = DataDir::at(tmp.path().join("data")).unwrap();
    let store = Store::open(&dir).await.unwrap();
    let fake = Arc::new(Fake::new(script));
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
            keys.clone(),
        )
        .await
        .unwrap();
    let project = store
        .save_project(Project {
            id: String::new(),
            name: "p".into(),
            path: user.path().to_owned(),
            provider_id: None,
            model: None,
            setup_command: setup.map(Into::into),
            container_image: None,
            container_network: false,
            created_at: 0,
            last_opened_at: 0,
            checks: Vec::new(),
        })
        .await
        .unwrap();
    let engine = Engine::open(EngineOptions {
        data_dir: dir,
        keys,
        providers: Arc::new(Source(fake.clone())),
    })
    .await
    .unwrap();
    World {
        tmp,
        user,
        store,
        engine,
        fake,
        project,
        provider: provider.id,
    }
}

impl World {
    pub fn new_task(&self) -> NewTask {
        NewTask {
            project_id: self.project.id.clone(),
            parent_id: None,
            prompt: "Do the thing".into(),
            provider_id: self.provider.clone(),
            model: "m".into(),
            token_limit: 1_000_000,
            cost_limit_microusd: None,
        }
    }

    pub async fn start(&self) -> String {
        let id = self.store.create_task(self.new_task()).await.unwrap().id;
        self.engine.start(Scope::All);
        id
    }

    pub async fn ended(&self, id: &str) -> Task {
        for _ in 0..3000 {
            let task = self.store.task(id).await.unwrap();
            if !matches!(task.state, State::Queued | State::Running) {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the task did not stop");
    }

    pub async fn run(&self) -> Task {
        let id = self.start().await;
        self.ended(&id).await
    }

    /// The results the model was given with its request number `n`.
    pub fn results(&self, n: usize) -> Vec<(String, bool)> {
        let request = &self.fake.requests()[n];
        request
            .messages
            .last()
            .unwrap()
            .content
            .iter()
            .filter_map(|block| match block {
                Block::ToolResult {
                    output, is_error, ..
                } => Some((output.clone(), *is_error)),
                _ => None,
            })
            .collect()
    }

    pub async fn kinds(&self, task: &str) -> Vec<&'static str> {
        let events = self.store.events_after(task, 0).await.unwrap();
        events
            .iter()
            // One after every model call; tests/limits.rs looks at them.
            .filter(|event| !matches!(event.kind, EventKind::Usage { .. }))
            .map(|event| match event.kind {
                EventKind::StatusChanged { .. } => "status",
                EventKind::StageChanged { .. } => "stage",
                EventKind::AgentText { .. } => "text",
                EventKind::ToolStarted { .. } => "started",
                EventKind::ToolFinished { .. } => "finished",
                EventKind::ChangesUpdated { .. } => "changes",
                EventKind::CheckFinished { .. } => "check",
                _ => "other",
            })
            .collect()
    }

    pub fn options(&self) -> EngineOptions {
        EngineOptions {
            data_dir: DataDir::at(self.tmp.path().join("data")).unwrap(),
            keys: Arc::new(OneKey::new(ApiKey::new("k").unwrap())),
            providers: Arc::new(Source(self.fake.clone())),
        }
    }

    pub async fn sql(&self, statement: &str) {
        let options = SqliteConnectOptions::new()
            .filename(self.tmp.path().join("data/devflow.db"))
            .busy_timeout(Duration::from_secs(5));
        let mut db = SqliteConnection::connect_with(&options).await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement.to_owned()))
            .execute(&mut db)
            .await
            .unwrap();
        db.close().await.unwrap();
    }
}

pub fn git_output(folder: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(args)
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}
