//! Whether a command may run (docs/AGENT_RUNTIME.md, "Permission"; docs/SECURITY.md,
//! S3 to S5). Only what the user saved or decided is looked at, never what the
//! model, a file or a command's output says.

use crate::store::projects::{CommandRule, Project};

/// The longest command that can be saved as a rule, and so asked about.
const MOST_CHARS: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Permission {
    Allow,
    Ask,
    /// The reason, which the model is told.
    Refuse(String),
}

/// `declined` holds the commands the user declined in this task.
pub fn check_command(
    command: &str,
    project: &Project,
    rules: &[CommandRule],
    declined: &[String],
) -> Permission {
    // Nothing else is changed before texts are compared.
    let command = command.trim();
    let refuse = |why: &str| Permission::Refuse(why.into());
    if command.is_empty() {
        return refuse("The command is empty.");
    }
    if command.chars().count() > MOST_CHARS {
        return refuse("The command is longer than 2,000 characters.");
    }
    if command.chars().any(hides) {
        return refuse(
            "The command holds characters the user could not see, such as a line break. \
             Write it on one line with plain spaces.",
        );
    }
    if declined.iter().any(|no| no.trim() == command) {
        return refuse("The user declined this command. Go on without it.");
    }
    let saved = rules
        .iter()
        .map(|rule| rule.command.as_str())
        .chain(project.checks.iter().map(|check| check.command.as_str()))
        .chain(project.setup_command.as_deref())
        .any(|saved| saved.trim() == command);
    if saved {
        Permission::Allow
    } else {
        Permission::Ask
    }
}

/// Control characters, text direction and other characters that show as nothing,
/// and spaces that are not the plain one.
fn hides(c: char) -> bool {
    c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}'
            | '\u{16fe4}' | '\u{1d159}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// Text from a model, a file or a command, made safe to print: nothing in it can
/// move the cursor, change colours or turn the direction of the line.
pub fn visible(text: &str) -> String {
    text.chars()
        .filter(|c| matches!(c, '\n' | '\t') || *c == ' ' || !hides(*c))
        .collect()
}
