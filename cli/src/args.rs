//! What can be typed (SPEC.md, "Command line").

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

/// DevFlow: coding tasks in your own repository, with your own key.
#[derive(Parser)]
#[command(name = "devflow", version)]
pub struct Cli {
    /// Print one JSON object per line.
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Where models come from.
    #[command(subcommand)]
    Provider(ProviderCommand),
    /// The repositories DevFlow works on.
    #[command(subcommand)]
    Project(ProjectCommand),
    /// Where DevFlow keeps its data, and how large it is.
    Data {
        #[command(subcommand)]
        command: Option<DataCommand>,
    },
    /// What helps find a defect. No key, prompt or reply.
    Diagnostics {
        /// Also write it to this file.
        #[arg(long, value_name = "FILE")]
        save: Option<PathBuf>,
    },
    /// Do a task and stay until it ends.
    Run {
        prompt: String,
        /// The repository; the current folder without this.
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        model: Option<String>,
        /// In US dollars.
        #[arg(long, value_name = "USD")]
        max_cost: Option<f64>,
        #[command(flatten)]
        approve: Approve,
    },
    /// The tasks, newest first.
    Tasks {
        #[arg(long)]
        project: Option<PathBuf>,
    },
    /// One task.
    Show {
        task: String,
        /// Its changes, line by line.
        #[arg(long)]
        diff: bool,
    },
    /// Go on with a paused or waiting task, or ask more of a finished one.
    Continue {
        task: String,
        prompt: Option<String>,
        /// In US dollars.
        #[arg(long, value_name = "USD")]
        max_cost: Option<f64>,
        #[arg(long, value_name = "TOKENS")]
        max_tokens: Option<i64>,
        #[command(flatten)]
        approve: Approve,
    },
    /// Stop a task.
    Cancel { task: String },
    /// Write a task's changes into your folder.
    Apply { task: String },
    /// Keep a task's changes as a branch.
    Keep { task: String },
    /// Throw a task's changes away.
    Discard {
        task: String,
        /// Do not ask.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Args)]
pub struct Approve {
    /// Allow exactly this command, for this run only. Can be repeated.
    #[arg(long = "yes-to", value_name = "COMMAND")]
    pub yes_to: Vec<String>,
    /// Refuse every other command and go on, instead of waiting to be asked.
    #[arg(long)]
    pub decline_others: bool,
}

#[derive(Subcommand)]
pub enum ProviderCommand {
    /// Set one up. A key is asked for, never given here.
    Add {
        /// anthropic, openai, gemini, openrouter, ollama or lmstudio.
        preset: String,
        #[arg(long)]
        name: Option<String>,
        /// The server's address, when it is not the usual one.
        #[arg(long)]
        url: Option<String>,
        /// The model used when none is named.
        #[arg(long)]
        model: Option<String>,
    },
    List,
    /// Ask it for its models.
    Test {
        name: String,
    },
    Remove {
        name: String,
    },
}

#[derive(Args)]
pub struct Commands {
    /// Run once in each task's copy, before the work.
    #[arg(long, value_name = "COMMAND")]
    pub setup: Option<String>,
    /// NAME=COMMAND, run to verify a task. Can be repeated.
    #[arg(long = "check", value_name = "NAME=COMMAND")]
    pub checks: Vec<String>,
    /// The container image the commands are to run in. An empty one is none.
    #[arg(long, value_name = "IMAGE")]
    pub image: Option<String>,
    /// Whether checks and the agent's commands may use the network in the container.
    #[arg(long, value_name = "BOOL")]
    pub image_network: Option<bool>,
    #[arg(long)]
    pub provider: Option<String>,
    #[arg(long)]
    pub model: Option<String>,
}

#[derive(Subcommand)]
pub enum DataCommand {
    /// Remove every task, project, provider and key. Your folders stay.
    Delete {
        /// Without being asked.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub enum ProjectCommand {
    /// Add a repository.
    Add {
        path: Option<PathBuf>,
        /// Save the suggested commands without asking.
        #[arg(long)]
        accept: bool,
        #[command(flatten)]
        commands: Commands,
    },
    List,
    /// Change its commands, provider or model.
    Set {
        path: Option<PathBuf>,
        #[command(flatten)]
        commands: Commands,
    },
    /// Forget it. The repository itself is not touched.
    Remove {
        path: Option<PathBuf>,
    },
}
