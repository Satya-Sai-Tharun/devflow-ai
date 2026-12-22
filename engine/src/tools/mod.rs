//! What the model can ask for, and the answer it gets (docs/AGENT_RUNTIME.md, section 3).

pub mod command;
pub mod container;
pub mod files;
pub(crate) mod path;
pub mod search;

use std::collections::HashMap;
use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::provider::ToolSpec;
use crate::store::PlanStep;

/// The task's copy of the repository.
pub struct Workspace {
    pub root: PathBuf,
    /// SHA-256 of the files the agent has read, by their path in the tree.
    pub seen: HashMap<String, [u8; 32]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: String,
    pub is_error: bool,
    pub exit_code: Option<i32>,
}

impl ToolOutput {
    pub(crate) fn ok(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: false,
            exit_code: None,
        }
    }
}

/// All are shown to the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolError {
    Refused(String),
    Invalid(String),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(
    tag = "name",
    content = "input",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum ToolCall {
    ListFiles {
        path: String,
        glob: Option<String>,
    },
    ReadFile {
        path: String,
        start_line: Option<u32>,
        line_count: Option<u32>,
    },
    Search {
        pattern: String,
        glob: Option<String>,
    },
    EditFile {
        path: String,
        old_text: String,
        new_text: String,
    },
    WriteFile {
        path: String,
        content: String,
    },
    DeleteFile {
        path: String,
    },
    RunCommand {
        command: String,
        timeout_s: Option<u32>,
    },
    UpdatePlan {
        steps: Vec<PlanStep>,
    },
    Finish {
        summary: String,
    },
}

pub fn parse(name: &str, input: &Value) -> Result<ToolCall, ToolError> {
    // Serde would also take a list, in the order of the fields.
    if !input.is_object() {
        return Err(ToolError::Invalid(
            "The arguments must be an object.".into(),
        ));
    }
    serde_json::from_value(json!({ "name": name, "input": input })).map_err(|e| {
        // Both can echo what the model sent, however long.
        let short = |text: &str| text.chars().take(100).collect::<String>();
        let (name, why) = (short(name), short(&e.to_string()));
        ToolError::Invalid(format!("The call of `{name}` is not valid: {why}."))
    })
}

pub fn specs() -> Vec<ToolSpec> {
    let text = |about: &str| json!({ "type": "string", "description": about });
    let number = |about: &str| json!({ "type": "integer", "minimum": 1, "description": about });
    let path =
        || text("A path inside the project, relative to its top folder, with forward slashes.");
    let spec = |name: &str, description: &str, properties: Value, required: &[&str]| ToolSpec {
        name: name.into(),
        description: description.into(),
        input_schema: json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        }),
    };
    vec![
        spec(
            "list_files",
            "List the files under a folder, without those .gitignore names. Use search to find text inside files. At most 1000 files.",
            json!({ "path": text("A folder of the project; \".\" for all of it."), "glob": text("Keep only paths that match, for example \"**/*.rs\".") }),
            &["path"],
        ),
        spec(
            "read_file",
            "Read a text file of at most 1 MiB, up to 2000 numbered lines a call. Read a file before you edit or overwrite it.",
            json!({ "path": path(), "start_line": number("The first line, from 1."), "line_count": number("How many lines.") }),
            &["path"],
        ),
        spec(
            "search",
            "Find lines that match a regular expression, without the files .gitignore names. At most 200 matches.",
            json!({ "pattern": text("A regular expression, matched line by line."), "glob": text("Search only paths that match.") }),
            &["pattern"],
        ),
        spec(
            "edit_file",
            "Replace one piece of a file you have read. old_text must occur exactly once: include enough around it. Use write_file for a new file.",
            json!({ "path": path(), "old_text": text("The text to replace, exactly, without line numbers."), "new_text": text("What takes its place.") }),
            &["path", "old_text", "new_text"],
        ),
        spec(
            "write_file",
            "Create a file, or replace all of one you have read. Prefer edit_file to change part of a file.",
            json!({ "path": path(), "content": text("The whole content of the file.") }),
            &["path", "content"],
        ),
        spec(
            "delete_file",
            "Delete one file.",
            json!({ "path": path() }),
            &["path"],
        ),
        spec(
            "run_command",
            "Run a shell command in the project folder, for tests and builds. The user may have to allow it. Do not use it to read or edit files.",
            json!({ "command": text("The command."), "timeout_s": number("Seconds before it is ended.") }),
            &["command"],
        ),
        spec(
            "update_plan",
            "Show the user your plan. Send every step each time.",
            json!({ "steps": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": { "text": { "type": "string" }, "status": { "type": "string" } },
                    "required": ["text", "status"],
                    "additionalProperties": false,
                },
            } }),
            &["steps"],
        ),
        spec(
            "finish",
            "Say that the task is done, and what you changed.",
            json!({ "summary": text("What was done, for the user.") }),
            &["summary"],
        ),
    ]
}
