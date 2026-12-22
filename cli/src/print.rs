//! Everything on the screen. Text from a model, a file or a command goes through
//! `visible`, so that none of it can steer the terminal.

use devflow_engine::permission::visible;
use devflow_engine::store::{ChangeSet, CheckRun, Event, EventKind, Task};
use serde_json::{Value, json};

pub struct Out {
    pub json: bool,
}

/// The end of an id, which tells tasks of one minute apart.
pub fn short(id: &str) -> &str {
    &id[id.len().saturating_sub(8)..]
}

/// A command as it is asked about. Letters that are written right to left could
/// show it in another order than it runs in, so those are spelled out.
pub fn command(text: &str) -> String {
    visible(text)
        .chars()
        .map(|c| match c {
            '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' => {
                c.escape_unicode().to_string()
            }
            c => c.to_string(),
        })
        .collect()
}

fn outcome(task: &Task) -> String {
    let reason = task
        .terminal_reason
        .map(|r| r.as_str())
        .or(task.block_reason.map(|r| r.as_str()));
    match reason {
        Some(reason) => format!("{} ({reason})", task.state.as_str()),
        None => task.state.as_str().to_owned(),
    }
}

impl Out {
    /// A line for a person. Nothing with `--json`.
    pub fn say(&self, text: impl AsRef<str>) {
        if !self.json {
            println!("{}", visible(text.as_ref()));
        }
    }

    pub fn value(&self, value: &Value) {
        println!("{value}");
    }

    pub fn event(&self, event: &Event) {
        if self.json {
            let mut value = serde_json::to_value(&event.kind).unwrap_or_default();
            value["seq"] = event.seq.into();
            return self.value(&value);
        }
        match &event.kind {
            EventKind::AgentText { text } => self.say(text),
            EventKind::PlanUpdated { steps } => {
                for step in steps {
                    self.say(format!("  [{}] {}", step.status, step.text));
                }
            }
            EventKind::ToolStarted { description, .. } => {
                self.say(format!("> {}", command(description)));
            }
            EventKind::ToolFinished { status, .. } if status != "succeeded" => {
                self.say(format!("  {status}"));
            }
            EventKind::CheckFinished { name, status, .. } => {
                self.say(format!("Check \"{name}\": {status}"));
            }
            EventKind::ConversationCompacted { .. } => {
                self.say("The conversation was shortened.");
            }
            _ => {}
        }
    }

    pub fn line(&self, task: &Task) {
        if self.json {
            return self.value(&task_value(task));
        }
        self.say(format!(
            "{}  {}  {}",
            short(&task.id),
            outcome(task),
            task.title
        ));
    }

    pub fn task(&self, task: &Task, checks: &[CheckRun], change: Option<&ChangeSet>) {
        if self.json {
            let mut value = task_value(task);
            value["checks"] = checks
                .iter()
                .map(|c| json!({ "round": c.round, "name": c.name, "status": c.status }))
                .collect();
            value["change"] = change.map_or(Value::Null, change_value);
            return self.value(&value);
        }
        self.line(task);
        if let Some(summary) = &task.summary {
            self.say(format!("\n{summary}\n"));
        }
        for check in checks {
            self.say(format!(
                "Check \"{}\" (round {}): {}",
                check.name, check.round, check.status
            ));
        }
        if let Some(change) = change {
            self.say(format!(
                "Changed {} file(s), +{} -{} ({})",
                change.files_changed,
                change.insertions,
                change.deletions,
                change.status.as_str()
            ));
        }
    }
}

fn task_value(task: &Task) -> Value {
    json!({
        "kind": "task",
        "id": task.id,
        "title": task.title,
        "state": task.state.as_str(),
        "terminal_reason": task.terminal_reason.map(|r| r.as_str()),
        "block_reason": task.block_reason.map(|r| r.as_str()),
        "summary": task.summary,
    })
}

pub fn change_value(change: &ChangeSet) -> Value {
    json!({
        "files_changed": change.files_changed,
        "insertions": change.insertions,
        "deletions": change.deletions,
        "status": change.status.as_str(),
    })
}
