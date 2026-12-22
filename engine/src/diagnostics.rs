//! What DevFlow knows about itself, and deleting all it keeps (ADR 0022).

use std::path::Path;

use crate::Engine;
use crate::error::{Error, ErrorCode};
use crate::repo::git_version;
use crate::repo::worktree;
use crate::store::settings::Settings;

/// Lines of the newest log that go into a diagnostics file.
const LOG_LINES: usize = 200;

impl Engine {
    /// The diagnostics file, to be read before it is saved.
    pub async fn preview_diagnostics(&self, version: &str) -> Result<String, Error> {
        let report = self.report(version).await?;
        *self.shown() = Some(report.clone());
        Ok(report)
    }

    /// Writes what the last preview showed, and nothing else.
    pub async fn save_diagnostics(&self, path: &Path) -> Result<String, Error> {
        let report = self.shown().clone().ok_or_else(|| Error {
            code: ErrorCode::InvalidInput,
            message: "Look at the diagnostics file before saving it.".into(),
            detail: None,
        })?;
        std::fs::write(path, &report).map_err(|_| Error {
            code: ErrorCode::InvalidInput,
            message: "The file could not be written.".into(),
            detail: None,
        })?;
        Ok(report)
    }

    /// Removes every task, project, provider and key, the copies and their
    /// branches, the logs and the backups. A project's folder and a branch the
    /// user kept stay.
    pub async fn delete_all_data(&self) -> Result<(), Error> {
        let store = self.store();
        if store.any_running(None).await? {
            return Err(Error {
                code: ErrorCode::Conflict,
                message: "Cancel the running tasks first.".into(),
                detail: None,
            });
        }
        // Oldest first: work that a later task goes on with is deleted from its start.
        for id in store.task_ids(None).await? {
            self.delete_task(&id).await?;
        }
        for project in store.projects().await? {
            store.delete_project(&project.id).await?;
        }
        for provider in store.providers().await? {
            store.delete_provider(&provider.id, self.keys()).await?;
        }
        store.save_settings(&Settings::default()).await?;
        let data = self.data_dir();
        worktree::sweep(data, &Default::default()).await?;
        for folder in [data.logs(), data.backups()] {
            for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                // Today's log may be open. It holds no content.
                let _ = std::fs::remove_file(file.path());
            }
        }
        store.forget_deleted().await
    }

    /// What helps find a defect: versions, settings, counts and the end of the
    /// newest log. No key, prompt, reply, path of a repository or server address.
    async fn report(&self, version: &str) -> Result<String, Error> {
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
