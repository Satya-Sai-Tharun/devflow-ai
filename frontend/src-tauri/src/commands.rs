//! One command for each row of docs/API_CONTRACTS.md. Each takes `input` and
//! asks the engine.

use std::path::Path;
use std::sync::Arc;

use devflow_engine::app::NewRequest;
use devflow_engine::error::{Error, ErrorCode};
use devflow_engine::provider::ModelInfo;
use devflow_engine::provider::presets::presets;
use devflow_engine::repo::changes::FileDiff;
use devflow_engine::repo::{FolderInfo, inspect};
use devflow_engine::secrets::ApiKey;
use devflow_engine::store::projects::{CommandRule, Project};
use devflow_engine::store::settings::Settings;
use devflow_engine::store::{ChangeSet, Task};
use devflow_engine::wire::*;
use devflow_engine::{Continue, Engine};
use tauri::ipc::Channel;
use tauri::{Builder, Runtime, State};

use crate::follow::Follows;

type Result<T> = std::result::Result<T, Error>;

/// What to ask before the window closes while tasks run. `None` when none does.
pub fn closing_question(working: usize) -> Option<String> {
    match working {
        0 => None,
        1 => Some("1 task is working. It will pause and you can continue it later.".into()),
        n => Some(format!(
            "{n} tasks are working. They will pause and you can continue them later."
        )),
    }
}
type App<'a> = State<'a, Arc<Engine>>;

fn invalid(message: &str) -> Error {
    Error {
        code: ErrorCode::InvalidInput,
        message: message.into(),
        detail: None,
    }
}

#[tauri::command]
async fn app_status(engine: App<'_>) -> Result<AppStatus> {
    engine.status(env!("CARGO_PKG_VERSION")).await
}

#[tauri::command]
async fn list_providers(engine: App<'_>) -> Result<Vec<ProviderView>> {
    engine.provider_views().await
}

#[tauri::command]
async fn save_provider(engine: App<'_>, input: SaveProvider) -> Result<ProviderView> {
    let key = input.key.as_deref().map(ApiKey::new).transpose()?;
    engine.add_provider(input.provider, key).await
}

#[tauri::command]
async fn test_provider(engine: App<'_>, input: ProviderId) -> Result<Vec<ModelInfo>> {
    engine.test_provider(&input.provider_id).await
}

#[tauri::command]
async fn delete_provider(engine: App<'_>, input: ProviderId) -> Result<()> {
    let keys = engine.keys();
    engine
        .store()
        .delete_provider(&input.provider_id, keys)
        .await
}

#[tauri::command]
async fn open_key_page(input: PresetId) -> Result<()> {
    // The window names a preset and never an address.
    let page = presets()
        .iter()
        .find(|preset| preset.id == input.preset)
        .and_then(|preset| preset.key_page)
        .ok_or_else(|| invalid("This provider has no key page."))?;
    open::that(page).map_err(|_| invalid("The browser could not be opened."))
}

#[tauri::command]
async fn inspect_folder(input: Folder) -> Result<FolderInfo> {
    inspect(Path::new(&input.path)).await
}

#[tauri::command]
async fn add_project(engine: App<'_>, input: ProjectInput) -> Result<Project> {
    let project = Project {
        id: String::new(),
        ..input.project
    };
    engine.store().save_project(project).await
}

#[tauri::command]
async fn update_project(engine: App<'_>, input: ProjectInput) -> Result<Project> {
    // A project that is not saved yet is added with `add_project`.
    engine.store().project(&input.project.id).await?;
    engine.store().save_project(input.project).await
}

#[tauri::command]
async fn list_projects(engine: App<'_>) -> Result<Vec<ProjectView>> {
    engine.project_views().await
}

#[tauri::command]
async fn remove_project(engine: App<'_>, input: ProjectId) -> Result<()> {
    engine.store().delete_project(&input.project_id).await
}

#[tauri::command]
async fn list_rules(engine: App<'_>, input: ProjectId) -> Result<Vec<CommandRule>> {
    engine.store().rules(&input.project_id).await
}

#[tauri::command]
async fn delete_rule(engine: App<'_>, input: RuleId) -> Result<()> {
    engine.store().delete_rule(&input.rule_id).await
}

#[tauri::command]
async fn create_task(engine: App<'_>, input: NewRequest) -> Result<Task> {
    engine.new_task(input).await
}

#[tauri::command]
async fn list_tasks(engine: App<'_>, input: ListTasks) -> Result<Vec<TaskRow>> {
    let (project, before) = (input.project_id.as_deref(), input.before.as_deref());
    let limit = input.limit.unwrap_or(100);
    engine.task_rows(project, before, limit).await
}

#[tauri::command]
async fn get_task(engine: App<'_>, input: TaskId) -> Result<TaskView> {
    engine.task_view(&input.task_id).await
}

#[tauri::command]
async fn get_diff(engine: App<'_>, input: GetDiff) -> Result<Vec<FileDiff>> {
    let mut files = engine.diff_of(&input.task_id).await?;
    // Without a path only the files are listed, so that a large change stays small.
    match &input.path {
        Some(path) => files.retain(|file| &file.path == path),
        None => files.iter_mut().for_each(|file| file.text.clear()),
    }
    Ok(files)
}

#[tauri::command]
async fn cancel_task(engine: App<'_>, input: TaskId) -> Result<Task> {
    engine.cancel_task(&input.task_id).await
}

#[tauri::command]
async fn continue_task(engine: App<'_>, input: ContinueTask) -> Result<Task> {
    let change = Continue {
        token_limit: input.token_limit,
        cost_limit_microusd: input.cost_limit_microusd.map(Some),
        provider_id: input.provider_id,
        model: input.model,
    };
    engine.continue_task(&input.task_id, change).await
}

#[tauri::command]
async fn follow_up(engine: App<'_>, input: FollowUp) -> Result<Task> {
    engine.follow_up(&input.task_id, &input.prompt).await
}

#[tauri::command]
async fn decide_approval(engine: App<'_>, input: Decide) -> Result<Task> {
    engine
        .decide_approval(&input.approval_id, input.decision)
        .await
}

#[tauri::command]
async fn apply_changes(engine: App<'_>, input: TaskId) -> Result<ChangeSet> {
    engine.apply_changes(&input.task_id).await
}

#[tauri::command]
async fn keep_branch(engine: App<'_>, input: TaskId) -> Result<ChangeSet> {
    engine.keep_branch(&input.task_id).await
}

#[tauri::command]
async fn discard_changes(engine: App<'_>, input: TaskId) -> Result<ChangeSet> {
    engine.discard_changes(&input.task_id).await
}

#[tauri::command]
async fn delete_task(engine: App<'_>, input: TaskId) -> Result<()> {
    engine.delete_task(&input.task_id).await
}

#[tauri::command]
async fn follow_task(
    engine: App<'_>,
    follows: State<'_, Follows>,
    input: FollowTask,
    channel: Channel<FollowEvent>,
) -> Result<u32> {
    engine.store().task(&input.task_id).await?;
    let engine = engine.inner().clone();
    Ok(follows.start(engine, input.task_id, input.after_seq, channel))
}

#[tauri::command]
async fn unfollow_task(follows: State<'_, Follows>, input: FollowId) -> Result<()> {
    follows.stop(input.follow_id);
    Ok(())
}

#[tauri::command]
async fn get_settings(engine: App<'_>) -> Result<Settings> {
    engine.store().settings().await
}

#[tauri::command]
async fn save_settings(engine: App<'_>, input: SaveSettings) -> Result<Settings> {
    engine.store().save_settings(&input.settings).await?;
    engine.store().settings().await
}

#[tauri::command]
async fn preview_diagnostics(engine: App<'_>) -> Result<String> {
    engine.preview_diagnostics(env!("CARGO_PKG_VERSION")).await
}

#[tauri::command]
async fn save_diagnostics(engine: App<'_>, input: SavePath) -> Result<String> {
    engine.save_diagnostics(input.path.as_ref()).await
}

#[tauri::command]
async fn delete_all_data(engine: App<'_>) -> Result<()> {
    engine.delete_all_data().await
}

/// Puts the commands, and what they keep between calls, on the app.
pub fn register<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder
        .invoke_handler(tauri::generate_handler![
            app_status,
            list_providers,
            save_provider,
            test_provider,
            delete_provider,
            open_key_page,
            inspect_folder,
            add_project,
            update_project,
            list_projects,
            remove_project,
            list_rules,
            delete_rule,
            create_task,
            list_tasks,
            get_task,
            get_diff,
            cancel_task,
            continue_task,
            follow_up,
            decide_approval,
            apply_changes,
            keep_branch,
            discard_changes,
            delete_task,
            follow_task,
            unfollow_task,
            get_settings,
            save_settings,
            preview_diagnostics,
            save_diagnostics,
            delete_all_data
        ])
        .manage(Follows::default())
}

#[cfg(test)]
mod tests;
