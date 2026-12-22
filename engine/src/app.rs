//! What the window and the command line both ask for, so that neither holds rules
//! of its own.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;
use ts_rs::TS;

use crate::Engine;
use crate::error::{Error, ErrorCode};
use crate::provider::ProviderError;
use crate::repo::git_version;
use crate::secrets::ApiKey;
use crate::store::providers::{Provider, check_base_url};
use crate::store::{NewTask, Task, now_ms};
use crate::wire::{AppStatus, FollowEvent, ProjectView, ProviderView, TaskRow, TaskView};

/// How often a follower looks for stored events, also those another program wrote.
const FOLLOW: Duration = Duration::from_millis(200);
/// Lines of the newest log that go into a diagnostics file.
const LOG_LINES: usize = 200;

/// A task as it is asked for. What is left out comes from the project, its
/// provider and the settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct NewRequest {
    pub project_id: String,
    pub prompt: String,
    #[ts(optional)]
    pub provider_id: Option<String>,
    #[ts(optional)]
    pub model: Option<String>,
    #[ts(optional)]
    pub token_limit: Option<i64>,
    #[ts(optional)]
    pub cost_limit_microusd: Option<i64>,
}

fn missing(field: &str, message: &str) -> Error {
    Error {
        code: ErrorCode::InvalidInput,
        message: message.into(),
        detail: Some(field.into()),
    }
}

/// The bytes of every file under `folder`. Links are not followed.
fn size(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => size(&entry.path()),
            Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

impl Engine {
    pub async fn status(&self, version: &str) -> Result<AppStatus, Error> {
        let folder = self.data_dir().path().to_owned();
        let setup_done = !self.store().providers().await?.is_empty()
            && !self.store().projects().await?.is_empty();
        let data_folder = folder.to_string_lossy().into_owned();
        let data_bytes = tokio::task::spawn_blocking(move || size(&folder))
            .await
            .unwrap_or_default();
        Ok(AppStatus {
            version: version.into(),
            data_folder,
            data_bytes,
            git_version: git_version().await,
            setup_done,
        })
    }

    fn has_key(&self, provider: &Provider) -> bool {
        provider.needs_key
            && check_base_url(&provider.base_url)
                .is_ok_and(|url| matches!(self.keys().get(&provider.id, &url), Ok(Some(_))))
    }

    pub async fn provider_views(&self) -> Result<Vec<ProviderView>, Error> {
        let providers = self.store().providers().await?;
        Ok(providers
            .into_iter()
            .map(|provider| ProviderView {
                has_key: self.has_key(&provider),
                provider,
            })
            .collect())
    }

    /// Saves a provider and, when one is given, its key. A new provider whose key
    /// cannot be stored is not kept.
    pub async fn add_provider(
        &self,
        provider: Provider,
        key: Option<ApiKey>,
    ) -> Result<ProviderView, Error> {
        let new = provider.id.is_empty();
        let address = check_base_url(&provider.base_url)?;
        let saved = self.store().save_provider(provider, self.keys()).await?;
        if let Some(key) = key
            && let Err(error) = self.keys().set(&saved.id, &address, &key)
        {
            if new {
                self.store()
                    .delete_provider(&saved.id, self.keys())
                    .await
                    .ok();
            }
            return Err(error);
        }
        Ok(ProviderView {
            has_key: self.has_key(&saved),
            provider: saved,
        })
    }

    /// Asks the provider for its models, and records how it went. No models is not
    /// connected: a server without the address answers like that.
    pub async fn test_provider(&self, id: &str) -> Result<Vec<crate::provider::ModelInfo>, Error> {
        let mut saved = self.store().provider(id).await?;
        let failed = |code, message: String| Error {
            code,
            message,
            detail: None,
        };
        let asked = match self.providers().build(&saved) {
            Ok(client) => match client.models().await {
                Ok(models) if models.is_empty() => Err(failed(
                    ErrorCode::ProviderRejected,
                    "The server offers no models. Check its address.".into(),
                )),
                Ok(models) => Ok(models),
                Err(error) => {
                    let code = match error {
                        ProviderError::Auth => ErrorCode::ProviderAuth,
                        ProviderError::Credit => ErrorCode::ProviderCredit,
                        ProviderError::Rejected { .. } => ErrorCode::ProviderRejected,
                        _ => ErrorCode::ProviderUnavailable,
                    };
                    Err(failed(code, error.to_string()))
                }
            },
            Err(error) => Err(error),
        };
        saved.last_checked_at = Some(now_ms());
        saved.last_check_error = asked.as_ref().err().map(|e| e.message.clone());
        // Changed meanwhile: the result is of the old one, and is not written.
        self.store().save_provider(saved, self.keys()).await.ok();
        asked
    }

    pub async fn project_views(&self) -> Result<Vec<ProjectView>, Error> {
        let waiting = self.store().waiting().await?;
        Ok(self
            .store()
            .projects()
            .await?
            .into_iter()
            .map(|project| ProjectView {
                waiting: waiting.get(&project.id).copied().unwrap_or_default(),
                project,
            })
            .collect())
    }

    pub async fn new_task(&self, asked: NewRequest) -> Result<Task, Error> {
        let project = self.store().project(&asked.project_id).await?;
        let chosen = asked.provider_id.or(project.provider_id);
        let provider = match chosen {
            Some(id) => self.store().provider(&id).await?,
            None => {
                let mut all = self.store().providers().await?;
                match all.len() {
                    1 => all.remove(0),
                    0 => {
                        return Err(missing(
                            "provider",
                            "There is no provider yet. Add one first.",
                        ));
                    }
                    _ => {
                        return Err(missing(
                            "provider_id",
                            "Choose the provider this project uses.",
                        ));
                    }
                }
            }
        };
        let model = asked
            .model
            .or(project.model)
            .or(provider.default_model)
            .ok_or_else(|| missing("model", "Choose a model."))?;
        let settings = self.store().settings().await?;
        let task = self
            .store()
            .create_task(NewTask {
                project_id: project.id,
                parent_id: None,
                prompt: asked.prompt,
                provider_id: provider.id,
                model,
                token_limit: asked.token_limit.unwrap_or(settings.token_limit),
                cost_limit_microusd: asked.cost_limit_microusd.or(settings.cost_limit_microusd),
            })
            .await?;
        Ok(task)
    }

    pub async fn task_rows(
        &self,
        project: Option<&str>,
        before: Option<&str>,
        limit: u32,
    ) -> Result<Vec<TaskRow>, Error> {
        let mut rows = Vec::new();
        // ponytail: one query for each task of the page; join them if a list gets slow.
        for task in self.store().tasks(project, before, limit).await? {
            // Only what is recorded: a list asked for every second runs no Git.
            let change = match self.store().change_set(&task.id).await {
                Ok(change) => Some(change),
                Err(e) if e.code == ErrorCode::NotFound => None,
                Err(e) => return Err(e),
            };
            rows.push(TaskRow { task, change });
        }
        Ok(rows)
    }

    pub async fn task_view(&self, id: &str) -> Result<TaskView, Error> {
        let change = self.change_of(id).await?;
        let task = self.store().task(id).await?;
        Ok(TaskView {
            approval: self.store().open_approval(id).await?,
            checks: self.store().check_runs(id).await?,
            used: self.store().used(id).await?,
            change,
            task,
        })
    }

    /// Sends every stored event after `after_seq`, then new ones as they happen,
    /// with the pieces that are not stored in between. Ends when `send` answers
    /// no, which is how a closed window says so.
    pub async fn follow(
        self: &Arc<Self>,
        task_id: &str,
        after_seq: i64,
        mut send: impl FnMut(FollowEvent) -> bool,
    ) -> Result<(), Error> {
        // Before the first look, so that nothing in between is lost.
        let mut pieces = self.live.subscribe();
        self.store().task(task_id).await?;
        let mut seq = after_seq;
        let mut look = Instant::now();
        loop {
            if Instant::now() >= look {
                for event in self.store().events_after(task_id, seq).await? {
                    seq = event.seq;
                    if !send(FollowEvent::Stored(event)) {
                        return Ok(());
                    }
                }
                look = Instant::now() + FOLLOW;
            }
            tokio::select! {
                piece = pieces.recv() => match piece {
                    Ok((id, piece)) if id == task_id => {
                        if !send(FollowEvent::Live(piece)) {
                            return Ok(());
                        }
                    }
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    // The engine is gone.
                    Err(RecvError::Closed) => return Ok(()),
                },
                () = tokio::time::sleep_until(look) => {}
            }
        }
    }

    /// What helps find a defect: versions, settings, counts and the end of the
    /// newest log. No key, prompt, reply, path of a repository or server address.
    pub async fn diagnostics(&self, version: &str) -> Result<String, Error> {
        let settings = self.store().settings().await?;
        let providers = self.store().providers().await?;
        let kinds: Vec<&str> = providers.iter().map(|p| p.kind.as_str()).collect();
        let mut report = format!(
            "DevFlow {version}\nSystem: {} {}\nGit: {}\nProviders: {}\nProjects: {}\n\
             Settings: {settings:?}\n\nLog:\n",
            std::env::consts::OS,
            std::env::consts::ARCH,
            git_version().await.as_deref().unwrap_or("not found"),
            kinds.join(", "),
            self.store().projects().await?.len(),
        );
        let logs = self.data_dir().logs();
        let newest = std::fs::read_dir(logs)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .max();
        if let Some(text) = newest.and_then(|path| std::fs::read_to_string(path).ok()) {
            let lines: Vec<&str> = text.lines().collect();
            for line in &lines[lines.len().saturating_sub(LOG_LINES)..] {
                report.push_str(line);
                report.push('\n');
            }
        }
        Ok(report)
    }
}
