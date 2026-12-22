//! What crosses to the window (docs/API_CONTRACTS.md). The stored types are sent
//! as they are; here is what is put together for the window, and the TypeScript
//! made from all of it.

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use ts_rs::{Config, TS};

use crate::app::NewRequest;
use crate::error::{Error, ErrorCode};
use crate::limits::Used;
use crate::provider::ModelInfo;
use crate::provider::presets::presets;
use crate::repo::FolderInfo;
use crate::repo::changes::FileDiff;
use crate::runner::Decision;
use crate::store::projects::{Check, CommandRule, Project};
use crate::store::providers::{Provider, ProviderKind};
use crate::store::settings::{Settings, Theme};
use crate::store::{
    Actor, Approval, ChangeSet, ChangeStatus, CheckRun, Event, EventKind, PlanStep, Stage, Task,
};
use crate::task::{BlockReason, State, TerminalReason};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct AppStatus {
    pub version: String,
    pub data_folder: String,
    pub data_bytes: u64,
    /// `None` when Git is not installed.
    pub git_version: Option<String>,
    /// There is a provider and a project.
    pub setup_done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct ProviderView {
    #[serde(flatten)]
    #[ts(flatten)]
    pub provider: Provider,
    pub has_key: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct ProjectView {
    #[serde(flatten)]
    #[ts(flatten)]
    pub project: Project,
    /// Tasks that wait for the user.
    pub waiting: u32,
}

/// A task in a list, with what the list says about its change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct TaskRow {
    #[serde(flatten)]
    #[ts(flatten)]
    pub task: Task,
    pub change: Option<ChangeSet>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct TaskView {
    pub task: Task,
    pub approval: Option<Approval>,
    /// Every round, oldest first.
    pub checks: Vec<CheckRun>,
    pub change: Option<ChangeSet>,
    pub used: Used,
}

/// What is sent while it happens and not stored. Losing one does no harm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum Live {
    /// A piece of the reply being written.
    TextDelta { text: String },
    /// The call is made again: drop the pieces of this reply.
    TextRestart,
    /// A piece of a running command's output.
    CommandOutput { text: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(untagged)]
pub enum FollowEvent {
    Stored(Event),
    Live(Live),
}

/// Declares what the window sends with a command.
macro_rules! inputs {
    ($($name:ident { $($(#[$meta:meta])* $field:ident: $type:ty),+ })+) => {$(
        #[derive(Debug, Clone, Deserialize, TS)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            $($(#[$meta])* pub $field: $type),+
        }
    )+};
}

inputs! {
    SaveProvider { provider: Provider, #[ts(optional)] key: Option<String> }
    ProviderId { provider_id: String }
    PresetId { preset: String }
    Folder { path: String }
    ProjectInput { project: Project }
    ProjectId { project_id: String }
    RuleId { rule_id: String }
    ListTasks {
        #[ts(optional)] project_id: Option<String>,
        #[ts(optional)] before: Option<String>,
        #[ts(optional)] limit: Option<u32>
    }
    TaskId { task_id: String }
    GetDiff { task_id: String, #[ts(optional)] path: Option<String> }
    ContinueTask {
        task_id: String,
        #[ts(optional)] token_limit: Option<i64>,
        #[ts(optional)] cost_limit_microusd: Option<i64>,
        #[ts(optional)] provider_id: Option<String>,
        #[ts(optional)] model: Option<String>
    }
    FollowUp { task_id: String, prompt: String }
    Decide { approval_id: String, decision: Decision }
    FollowTask { task_id: String, after_seq: i64 }
    FollowId { follow_id: u32 }
    SaveSettings { settings: Settings }
    SavePath { path: String }
}

/// Where a command's output goes while it runs.
pub(crate) fn output<'a>(
    live: &'a broadcast::Sender<(String, Live)>,
    task: &'a str,
) -> impl FnMut(&str) + Send + 'a {
    move |text| {
        // Nobody following is not an error.
        let piece = Live::CommandOutput { text: text.into() };
        let _ = live.send((task.to_owned(), piece));
    }
}

/// The TypeScript of every type above and the stored ones it holds.
pub fn typescript() -> String {
    // The numbers are times, sizes and counts, far below what a number can hold.
    let config = Config::new().with_large_int("number");
    let mut text =
        String::from("// Made by `engine/src/wire.rs`. Do not edit: see docs/API_CONTRACTS.md.\n");
    macro_rules! add {
        ($($name:ty),+ $(,)?) => {$(
            text.push_str("\nexport ");
            text.push_str(&<$name>::decl(&config));
            text.push('\n');
        )+};
    }
    add!(
        ErrorCode,
        Error,
        State,
        TerminalReason,
        BlockReason,
        Stage,
        Actor,
        ChangeStatus,
        ProviderKind,
        Theme,
        Task,
        Approval,
        ChangeSet,
        CheckRun,
        Used,
        PlanStep,
        EventKind,
        Event,
        Live,
        Check,
        Project,
        ProjectView,
        CommandRule,
        Provider,
        ProviderView,
        ModelInfo,
        FolderInfo,
        FileDiff,
        Settings,
        NewRequest,
        AppStatus,
        TaskRow,
        TaskView,
        Decision,
        SaveProvider,
        ProviderId,
        PresetId,
        Folder,
        ProjectInput,
        ProjectId,
        RuleId,
        ListTasks,
        TaskId,
        GetDiff,
        ContinueTask,
        FollowUp,
        Decide,
        FollowTask,
        FollowId,
        SaveSettings,
        SavePath,
    );
    text.push_str("\nexport type FollowEvent = Event | Live;\n");
    let presets: Vec<_> = presets()
        .iter()
        .map(|p| {
            serde_json::json!({
                "id": p.id, "name": p.name, "kind": p.kind, "base_url": p.base_url,
                "needs_key": p.needs_key, "key_page": p.key_page,
            })
        })
        .collect();
    text.push_str("\nexport const presets = ");
    text.push_str(&serde_json::to_string_pretty(&presets).unwrap_or_default());
    text.push_str(" as const;\n");
    text
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn types_are_up_to_date() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../frontend/lib/engine-types.ts");
        if std::env::var_os("DEVFLOW_EXPORT_TYPES").is_some() {
            std::fs::write(&file, super::typescript()).unwrap();
        }
        let saved = std::fs::read_to_string(&file).unwrap_or_default();
        assert!(
            saved.replace("\r\n", "\n") == super::typescript(),
            "run: DEVFLOW_EXPORT_TYPES=1 cargo test -p devflow-engine types_are_up_to_date"
        );
    }
}
