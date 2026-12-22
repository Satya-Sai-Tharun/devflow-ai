//! `devflow`: the engine on the command line. It holds no rules of its own: it
//! reads what was typed, asks the engine and prints.

mod args;
mod ask;
mod print;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;

use args::{Approve, Cli, Command, Commands, DataCommand, ProjectCommand, ProviderCommand};
use clap::Parser;
use devflow_engine::app::NewRequest;
use devflow_engine::error::{Error, ErrorCode};
use devflow_engine::paths::DataDir;
use devflow_engine::provider::presets::{build, presets};
use devflow_engine::repo::inspect;
use devflow_engine::secrets::{ApiKey, KeyStore};
use devflow_engine::store::projects::{Check, Project};
use devflow_engine::store::providers::{Provider, check_base_url};
use devflow_engine::store::{Store, Task};
use devflow_engine::task::State;
use devflow_engine::{Continue, Decision, Engine, EngineOptions, Scope};
use print::{Out, short};
use tokio::sync::Notify;

/// A check that is added without a limit of its own.
const CHECK_SECONDS: u32 = 600;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let out = Out { json: cli.json };
    match run(cli.command, &out).await {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("devflow: {}", error.message);
            ExitCode::from(match error.code {
                ErrorCode::InvalidInput => 2,
                _ => 1,
            })
        }
    }
}

struct App {
    engine: Arc<Engine>,
    keys: Arc<dyn KeyStore>,
    store: Store,
}

fn usage(message: impl Into<String>) -> Error {
    Error {
        code: ErrorCode::InvalidInput,
        message: message.into(),
        detail: None,
    }
}

async fn run(command: Command, out: &Out) -> Result<u8, Error> {
    let data_dir = DataDir::resolve()?;
    let _log = devflow_engine::logging::init_logging(&data_dir)?;
    let (keys, providers) = devflow_engine::system::keys_and_providers()?;
    let engine = Engine::open(EngineOptions {
        data_dir,
        keys: keys.clone(),
        providers,
    })
    .await?;
    let app = App {
        store: engine.store().clone(),
        engine,
        keys,
    };
    let code = dispatch(&app, command, out).await;
    app.engine.shutdown().await;
    code
}

async fn dispatch(app: &App, command: Command, out: &Out) -> Result<u8, Error> {
    match command {
        Command::Provider(command) => provider(app, command, out).await,
        Command::Project(command) => project(app, command, out).await,
        Command::Data { command: None } => {
            let status = app.engine.status(env!("CARGO_PKG_VERSION")).await?;
            out.say(status.data_folder);
            out.say(format!("{:.1} MB", status.data_bytes as f64 / 1_048_576.0));
            Ok(0)
        }
        Command::Data {
            command: Some(DataCommand::Delete { yes }),
        } => {
            let question = "Delete every task, project, provider and key? This cannot be undone.";
            if !yes && !(ask::terminal() && ask::yes(question)) {
                return Err(usage("Nothing was deleted. Use --yes without a terminal."));
            }
            app.engine.delete_all_data().await?;
            out.say("Deleted. Your folders and the branches you kept are as they were.");
            Ok(0)
        }
        Command::Diagnostics { save } => {
            let report = app
                .engine
                .preview_diagnostics(env!("CARGO_PKG_VERSION"))
                .await?;
            out.say(report);
            if let Some(path) = save {
                app.engine.save_diagnostics(&path).await?;
            }
            Ok(0)
        }
        Command::Run {
            prompt,
            project,
            model,
            max_cost,
            approve,
        } => {
            let task = new_task(app, prompt, project, model, max_cost, out).await?;
            follow(app, &task.id, &approve, out).await
        }
        Command::Tasks { project } => {
            let project = match project {
                Some(path) => Some(known(app, Some(path)).await?.id),
                None => None,
            };
            for task in app.store.tasks(project.as_deref(), None, 100).await? {
                out.line(&task);
            }
            Ok(0)
        }
        Command::Show { task, diff } => {
            let task = app.store.find_task(&task).await?;
            report(app, &task, out).await?;
            if diff {
                show_diff(app, &task, out).await?;
            }
            Ok(0)
        }
        Command::Continue {
            task,
            prompt,
            max_cost,
            max_tokens,
            approve,
        } => {
            let task = app.store.find_task(&task).await?;
            let change = Continue {
                token_limit: max_tokens,
                cost_limit_microusd: max_cost.map(microusd).transpose()?.map(Some),
                ..Continue::default()
            };
            let id = go_on(app, &task, prompt, change).await?;
            follow(app, &id, &approve, out).await
        }
        Command::Cancel { task } => {
            let task = app.store.find_task(&task).await?;
            let task = app.engine.cancel_task(&task.id).await?;
            out.line(&task);
            Ok(0)
        }
        Command::Apply { task } => {
            let task = app.store.find_task(&task).await?;
            let change = app.engine.apply_changes(&task.id).await?;
            done(out, &change, "Applied to your folder, not committed.");
            Ok(0)
        }
        Command::Keep { task } => {
            let task = app.store.find_task(&task).await?;
            let change = app.engine.keep_branch(&task.id).await?;
            let branch = task.branch.as_deref().unwrap_or_default();
            done(out, &change, &format!("Kept as the branch {branch}."));
            Ok(0)
        }
        Command::Discard { task, yes } => {
            let task = app.store.find_task(&task).await?;
            if !yes {
                if !ask::terminal() {
                    return Err(usage("Discarding cannot be undone. Add --yes to do it."));
                }
                let question = format!("Throw away the changes of \"{}\"?", task.title);
                if !ask::yes(&devflow_engine::permission::visible(&question)) {
                    out.say("Nothing was removed.");
                    return Ok(0);
                }
            }
            let change = app.engine.discard_changes(&task.id).await?;
            done(out, &change, "Discarded: the copy and its branch are gone.");
            Ok(0)
        }
    }
}

fn done(out: &Out, change: &devflow_engine::store::ChangeSet, said: &str) {
    if out.json {
        out.value(&print::change_value(change));
    }
    out.say(said);
}

fn microusd(dollars: f64) -> Result<i64, Error> {
    if !(dollars > 0.0 && dollars < 1_000_000.0) {
        return Err(usage("The cost limit must be above 0."));
    }
    Ok((dollars * 1_000_000.0).round() as i64)
}

/// The task to follow after `continue`.
async fn go_on(
    app: &App,
    task: &Task,
    prompt: Option<String>,
    change: Continue,
) -> Result<String, Error> {
    let ended = matches!(
        task.state,
        State::Completed | State::Failed | State::Cancelled
    );
    match (ended, prompt) {
        (true, Some(prompt)) => Ok(app.engine.follow_up(&task.id, &prompt).await?.id),
        (true, None) => Err(usage("This task has ended. Say what to do next.")),
        (false, Some(_)) => Err(usage(
            "Only a task that has ended takes a new request. Continue it without one.",
        )),
        (false, None) => {
            if task.state == State::Blocked {
                app.engine.continue_task(&task.id, change).await?;
            }
            Ok(task.id.clone())
        }
    }
}

/// Runs the task here until it stops, asking about commands on the way.
async fn follow(app: &App, id: &str, approve: &Approve, out: &Out) -> Result<u8, Error> {
    let asking = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(Notify::new());
    listen_for_stop(asking.clone(), stop.clone());

    let before = app.store.events_after(id, 0).await?;
    let mut seq = before.last().map_or(0, |event| event.seq);
    out.say(format!("Task {}", short(id)));
    app.engine.start(Scope::Task(id.to_owned()));
    let mut warned = false;
    loop {
        for event in app.store.events_after(id, seq).await? {
            seq = event.seq;
            out.event(&event);
        }
        let task = app.store.task(id).await?;
        match task.state {
            State::Queued | State::Running => {}
            State::NeedsApproval => {
                let Some(approval) = app.store.open_approval(id).await? else {
                    continue;
                };
                let shown = print::command(&approval.detail);
                let named = approve.yes_to.iter().any(|y| y.trim() == approval.detail);
                let decision = if named {
                    Some(Decision::AllowOnce)
                } else if approve.decline_others {
                    Some(Decision::Decline)
                } else if ask::terminal() {
                    let project = app.store.project(&task.project_id).await?;
                    let place = match &project.container_image {
                        Some(image) => format!("in a container of {image}"),
                        None => "on your computer with your rights".into(),
                    };
                    let image = project.container_image.as_deref();
                    let mut settings = app.store.settings().await?;
                    // As the window: what was said for a container is not saved, so
                    // it never stands in for the warning about the computer.
                    let warn = !warned && (image.is_some() || !settings.command_notice_seen);
                    if warn {
                        out.say(print::notice(image, project.container_network));
                    }
                    asking.store(true, SeqCst);
                    let answer = ask::line(&format!(
                        "\nThe agent wants to run, {place}:\n  {shown}\n\
                         [y] once, [a] always, [n] no, [s] stop the task:"
                    ));
                    asking.store(false, SeqCst);
                    if warn && matches!(answer.as_str(), "y" | "a") {
                        warned = true;
                        if image.is_none() {
                            settings.command_notice_seen = true;
                            app.store.save_settings(&settings).await?;
                        }
                    }
                    Some(match answer.as_str() {
                        "y" => Decision::AllowOnce,
                        "a" => Decision::AllowAlways,
                        "s" => Decision::Stop,
                        _ => Decision::Decline,
                    })
                } else {
                    None
                };
                let Some(decision) = decision else {
                    report(app, &task, out).await?;
                    eprintln!(
                        "Waiting for your approval of:\n  {shown}\n\
                         Answer with: devflow continue {0}\n\
                         Or allow it: devflow continue {0} --yes-to \"{shown}\"",
                        short(id)
                    );
                    return Ok(3);
                };
                app.engine.decide_approval(&approval.id, decision).await?;
                continue;
            }
            _ => break,
        }
        tokio::select! {
            () = tokio::time::sleep(Duration::from_millis(100)) => {}
            () = stop.notified() => {
                // Ends the commands and marks the task as interrupted.
                app.engine.shutdown().await;
                eprintln!("Paused. Go on with: devflow continue {}", short(id));
                return Ok(3);
            }
        }
    }
    // What was written between the last look and the end.
    for event in app.store.events_after(id, seq).await? {
        out.event(&event);
    }
    let task = app.store.task(id).await?;
    report(app, &task, out).await?;
    Ok(match task.state {
        State::Completed => {
            out.say(format!(
                "\ndevflow show {0} --diff\ndevflow apply {0}",
                short(id)
            ));
            0
        }
        State::Blocked => {
            eprintln!("Go on with: devflow continue {}", short(id));
            3
        }
        _ => 1,
    })
}

/// The first Ctrl+C pauses the task, the second ends at once.
fn listen_for_stop(asking: Arc<AtomicBool>, stop: Arc<Notify>) {
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_err() {
            return;
        }
        // At a question nothing is running, and the read cannot be given up.
        if asking.load(SeqCst) {
            std::process::exit(3);
        }
        stop.notify_one();
        if tokio::signal::ctrl_c().await.is_ok() {
            std::process::exit(130);
        }
    });
}

async fn report(app: &App, task: &Task, out: &Out) -> Result<(), Error> {
    let checks = app.store.check_runs(&task.id).await?;
    let change = app.engine.change_of(&task.id).await?;
    let used = app.store.used(&task.id).await?;
    out.task(task, &checks, change.as_ref(), &used);
    Ok(())
}

async fn show_diff(app: &App, task: &Task, out: &Out) -> Result<(), Error> {
    for mut diff in app.engine.diff_of(&task.id).await? {
        if diff.truncated {
            diff.text.push_str("\n[the rest is left out]");
        }
        if out.json {
            let value = serde_json::json!({
                "kind": "diff", "path": diff.path, "patch": diff.text,
            });
            out.value(&value);
        }
        out.say(diff.text);
    }
    Ok(())
}

/// The saved project of a folder, or `None`. The folder has to be a repository.
async fn find(app: &App, path: &Path) -> Result<Option<Project>, Error> {
    let root = inspect(path).await?.root;
    let same =
        |other: &Path| std::fs::canonicalize(other).ok() == std::fs::canonicalize(&root).ok();
    Ok(app
        .store
        .projects()
        .await?
        .into_iter()
        .find(|project| same(Path::new(&project.path))))
}

fn folder(path: Option<PathBuf>) -> Result<PathBuf, Error> {
    match path {
        Some(path) => Ok(path),
        None => std::env::current_dir().map_err(|_| usage("The current folder cannot be read.")),
    }
}

async fn known(app: &App, path: Option<PathBuf>) -> Result<Project, Error> {
    find(app, &folder(path)?)
        .await?
        .ok_or_else(|| usage("This folder is not a project yet. Add it: devflow project add"))
}

async fn new_task(
    app: &App,
    prompt: String,
    path: Option<PathBuf>,
    model: Option<String>,
    max_cost: Option<f64>,
    out: &Out,
) -> Result<Task, Error> {
    let path = folder(path)?;
    let project = match find(app, &path).await? {
        Some(project) => project,
        None if ask::terminal() => add(app, &path, false, None, out).await?,
        None => {
            return Err(usage(
                "This folder is not a project yet. Add it: devflow project add",
            ));
        }
    };
    let asked = NewRequest {
        project_id: project.id,
        prompt,
        model,
        cost_limit_microusd: max_cost.map(microusd).transpose()?,
        ..NewRequest::default()
    };
    app.engine.new_task(asked).await.map_err(|mut error| {
        let how = match error.detail.as_deref() {
            Some("provider") => " Run: devflow provider add",
            Some("provider_id") => " Run: devflow project set --provider NAME",
            Some("model") => " Name one with --model.",
            _ => "",
        };
        error.message.push_str(how);
        error
    })
}

async fn named(app: &App, name: &str) -> Result<Provider, Error> {
    app.store
        .providers()
        .await?
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| usage(format!("There is no provider named \"{name}\".")))
}

async fn provider(app: &App, command: ProviderCommand, out: &Out) -> Result<u8, Error> {
    match command {
        ProviderCommand::Add {
            preset,
            name,
            url,
            model,
        } => {
            let preset = presets().iter().find(|p| p.id == preset).ok_or_else(|| {
                let known: Vec<_> = presets().iter().map(|p| p.id).collect();
                usage(format!("Choose one of: {}.", known.join(", ")))
            })?;
            let url = url.unwrap_or_else(|| preset.base_url.into());
            check_base_url(&url)?;
            // `DEVFLOW_API_KEY` is for one run: it is not asked for and never stored.
            // A key is read before anything is saved, so that a bad one leaves no provider.
            let from_environment = std::env::var_os("DEVFLOW_API_KEY").is_some();
            let key = if preset.needs_key && !from_environment {
                if let Some(page) = preset.key_page {
                    eprintln!("Make a key at {page}");
                }
                let text = ask::key().map_err(|_| usage("The key could not be read."))?;
                Some(ApiKey::new(&text)?)
            } else {
                None
            };
            let provider = Provider {
                id: String::new(),
                kind: preset.kind,
                name: name.unwrap_or_else(|| preset.name.into()),
                base_url: url,
                needs_key: preset.needs_key,
                default_model: model,
                last_checked_at: None,
                last_check_error: None,
                created_at: 0,
            };
            let saved = app.engine.add_provider(provider, key).await?.provider;
            out.say(format!("Added {}.", saved.name));
        }
        ProviderCommand::List => {
            for p in app.store.providers().await? {
                let model = p.default_model.as_deref().unwrap_or("no default model");
                if out.json {
                    out.value(&serde_json::json!({
                        "name": p.name, "base_url": p.base_url, "model": p.default_model,
                    }));
                }
                out.say(format!("{}  {}  {model}", p.name, p.base_url));
            }
        }
        ProviderCommand::Test { name } => {
            let saved = named(app, &name).await?;
            let client = build(&saved, &*app.keys)?;
            let models = client.models().await.map_err(|e| Error {
                code: ErrorCode::ProviderUnavailable,
                message: e.to_string(),
                detail: None,
            })?;
            out.say(format!("It answers, with {} model(s).", models.len()));
            for model in models {
                out.say(format!("  {}", model.id));
            }
        }
        ProviderCommand::Remove { name } => {
            let saved = named(app, &name).await?;
            app.store
                .delete_provider(&saved.id, app.keys.clone())
                .await?;
            out.say(format!("Removed {}.", saved.name));
        }
    }
    Ok(0)
}

fn check(text: &str) -> Result<Check, Error> {
    let (name, command) = text
        .split_once('=')
        .filter(|(name, command)| !name.trim().is_empty() && !command.trim().is_empty())
        .ok_or_else(|| usage("Write a check as NAME=COMMAND."))?;
    Ok(Check {
        name: name.trim().into(),
        command: command.trim().into(),
        timeout_s: CHECK_SECONDS,
    })
}

/// Puts what was typed over what the project has.
async fn set(app: &App, project: &mut Project, commands: Commands) -> Result<(), Error> {
    if let Some(setup) = commands.setup {
        project.setup_command = Some(setup).filter(|s| !s.trim().is_empty());
    }
    if let Some(image) = commands.image {
        project.container_image = Some(image);
    }
    if let Some(network) = commands.image_network {
        project.container_network = network;
    }
    if !commands.checks.is_empty() {
        project.checks = commands
            .checks
            .iter()
            .map(|c| check(c))
            .collect::<Result<_, _>>()?;
    }
    if let Some(name) = commands.provider {
        project.provider_id = Some(named(app, &name).await?.id);
    }
    if let Some(model) = commands.model {
        project.model = Some(model);
    }
    Ok(())
}

/// Adds a folder. Suggested commands run later without asking, so they are saved
/// only when the user says so.
async fn add(
    app: &App,
    path: &Path,
    accept: bool,
    commands: Option<Commands>,
    out: &Out,
) -> Result<Project, Error> {
    let info = inspect(path).await?;
    let typed = commands
        .as_ref()
        .is_some_and(|c| c.setup.is_some() || !c.checks.is_empty());
    let mut save = accept;
    if !typed && (info.setup.is_some() || !info.checks.is_empty()) {
        out.say(format!("Suggested for {}:", info.name));
        if let Some(setup) = &info.setup {
            out.say(format!("  setup: {}", print::command(setup)));
        }
        for check in &info.checks {
            out.say(format!(
                "  check {}: {}",
                check.name,
                print::command(&check.command)
            ));
        }
        if !accept && ask::terminal() {
            save = ask::yes("Save these? DevFlow will run them without asking.");
        }
        if !save {
            out.say("They are not saved. Add your own with devflow project set --check.");
        }
    }
    let mut project = Project {
        id: String::new(),
        name: info.name,
        path: info.root,
        provider_id: None,
        model: None,
        setup_command: info.setup.filter(|_| save),
        container_image: None,
        container_network: false,
        created_at: 0,
        last_opened_at: 0,
        checks: if save { info.checks } else { Vec::new() },
    };
    if let Some(commands) = commands {
        set(app, &mut project, commands).await?;
    }
    let project = app.store.save_project(project).await?;
    out.say(format!("Added {}.", project.name));
    Ok(project)
}

async fn project(app: &App, command: ProjectCommand, out: &Out) -> Result<u8, Error> {
    match command {
        ProjectCommand::Add {
            path,
            accept,
            commands,
        } => {
            let path = folder(path)?;
            if let Some(there) = find(app, &path).await? {
                return Err(usage(format!(
                    "{} is a project already. Change it with devflow project set.",
                    there.name
                )));
            }
            add(app, &path, accept, Some(commands), out).await?;
        }
        ProjectCommand::List => {
            for p in app.store.projects().await? {
                if out.json {
                    out.value(&serde_json::json!({ "name": p.name, "path": p.path }));
                }
                out.say(format!("{}  {}", p.name, p.path.display()));
                if let Some(setup) = &p.setup_command {
                    out.say(format!("  setup: {setup}"));
                }
                if let Some(image) = &p.container_image {
                    let network = if p.container_network {
                        ", with network"
                    } else {
                        ""
                    };
                    out.say(format!("  image: {image}{network}"));
                }
                for check in &p.checks {
                    out.say(format!("  check {}: {}", check.name, check.command));
                }
            }
        }
        ProjectCommand::Set { path, commands } => {
            let mut project = known(app, path).await?;
            set(app, &mut project, commands).await?;
            app.store.save_project(project).await?;
            out.say("Saved.");
        }
        ProjectCommand::Remove { path } => {
            let project = known(app, path).await?;
            app.engine.remove_project(&project.id).await?;
            out.say(format!(
                "Removed {}. The repository is as it was.",
                project.name
            ));
        }
    }
    Ok(0)
}
