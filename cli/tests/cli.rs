//! Runs the built `devflow` with a scripted model, a data folder of its own and
//! a real repository.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

struct World {
    data: TempDir,
    repo: TempDir,
}

fn git(folder: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}");
    String::from_utf8(out.stdout).unwrap()
}

fn call(name: &str, input: Value) -> Value {
    json!({ "calls": [{ "name": name, "input": input }] })
}

fn write(path: &str) -> Value {
    call("write_file", json!({ "path": path, "content": "x\n" }))
}

fn finish(summary: &str) -> Value {
    call("finish", json!({ "summary": summary }))
}

fn run_command(command: &str) -> Value {
    call("run_command", json!({ "command": command }))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

impl World {
    /// A repository with one commit, a local provider and a project for it.
    fn new(check: Option<&str>) -> Self {
        let world = Self {
            data: tempfile::tempdir().unwrap(),
            repo: tempfile::tempdir().unwrap(),
        };
        let repo = world.repo.path();
        git(repo, &["init", "-q"]);
        git(repo, &["config", "user.name", "t"]);
        git(repo, &["config", "user.email", "t@example.invalid"]);
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        git(repo, &["add", "-A"]);
        git(repo, &["commit", "-qm", "first"]);
        world.ok(&["provider", "add", "ollama", "--model", "m"]);
        match check {
            Some(check) => world.ok(&["project", "add", "--check", &format!("t={check}")]),
            None => world.ok(&["project", "add"]),
        };
        world
    }

    fn command(&self, args: &[&str], script: &[Value]) -> Command {
        let path = self.data.path().join("script.json");
        std::fs::write(&path, serde_json::to_string(script).unwrap()).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_devflow"));
        command
            .args(args)
            .current_dir(self.repo.path())
            .env("DEVFLOW_DATA_DIR", self.data.path().join("data"))
            .env("DEVFLOW_FAKE_SCRIPT", path)
            .env_remove("DEVFLOW_API_KEY")
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str], script: &[Value]) -> Output {
        self.command(args, script).output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args, &[]);
        assert!(out.status.success(), "{args:?}: {}", text(&out.stderr));
        text(&out.stdout)
    }

    /// The short id of the newest task.
    fn last(&self) -> String {
        let tasks = self.ok(&["tasks"]);
        tasks.split_whitespace().next().unwrap().to_owned()
    }

    #[cfg(unix)]
    fn state(&self) -> String {
        let tasks = self.ok(&["--json", "tasks"]);
        let task: Value = serde_json::from_str(tasks.lines().next().unwrap()).unwrap();
        task["state"].as_str().unwrap().to_owned()
    }
}

fn code(out: &Output) -> i32 {
    out.status.code().unwrap()
}

#[test]
fn run_completes_and_exits_0() {
    let w = World::new(Some("exit 0"));

    let out = w.run(&["run", "Add b"], &[write("b.txt"), finish("Added b")]);

    assert_eq!(code(&out), 0, "{}", text(&out.stderr));
    let said = text(&out.stdout);
    assert!(
        said.contains("Added b") && said.contains("completed_verified"),
        "{said}"
    );
    assert!(!w.repo.path().join("b.txt").exists());
}

#[test]
fn a_failed_task_exits_1() {
    let w = World::new(Some("exit 1"));

    let out = w.run(&["run", "x"], &[finish("1"), finish("2"), finish("3")]);

    assert_eq!(code(&out), 1, "{}", text(&out.stdout));
}

#[test]
fn wrong_usage_exits_2() {
    let w = World::new(None);
    for args in [
        &["run"][..],
        &["nonsense"],
        &["run", "x", "--max-cost", "-1"],
        &["provider", "add", "nobody"],
    ] {
        let out = w.run(args, &[]);
        assert_eq!(code(&out), 2, "{args:?}: {}", text(&out.stderr));
    }
}

#[test]
fn a_paused_task_exits_3() {
    let w = World::new(None);

    let out = w.run(&["run", "x"], &[write("b.txt"), json!({ "error": true })]);

    assert_eq!(code(&out), 3, "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("devflow continue"));
}

#[test]
fn without_a_terminal_an_approval_exits_3_and_says_how_to_continue() {
    let w = World::new(None);

    let out = w.run(&["run", "x"], &[run_command("echo hi> made.txt")]);

    assert_eq!(code(&out), 3, "{}", text(&out.stderr));
    let told = text(&out.stderr);
    assert!(told.contains("echo hi> made.txt"), "{told}");
    assert!(told.contains("devflow continue"), "{told}");

    let id = w.last();
    let out = w.run(
        &["continue", &id, "--yes-to", "echo hi> made.txt"],
        &[finish("done")],
    );
    assert_eq!(code(&out), 0, "{}", text(&out.stderr));
}

#[test]
fn yes_to_allows_exactly_that_command_for_this_run_and_saves_no_rule() {
    let w = World::new(None);
    let script = [run_command("echo hi> made.txt"), finish("done")];
    let other = w.run(&["run", "x", "--yes-to", "echo hi>made.txt"], &script);
    assert_eq!(code(&other), 3);

    let out = w.run(&["run", "x", "--yes-to", "echo hi> made.txt"], &script);

    assert_eq!(code(&out), 0, "{}", text(&out.stderr));
    // The next run is asked again.
    let again = w.run(&["run", "x"], &script);
    assert_eq!(code(&again), 3);
}

#[test]
fn json_prints_one_object_per_line() {
    let w = World::new(Some("exit 0"));

    let out = w.run(&["--json", "run", "x"], &[write("b.txt"), finish("done")]);

    assert_eq!(code(&out), 0, "{}", text(&out.stderr));
    let lines: Vec<Value> = text(&out.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("{line}")))
        .collect();
    assert!(lines.len() > 3);
    let last = lines.last().unwrap();
    assert_eq!(last["kind"], "task");
    assert_eq!(last["terminal_reason"], "completed_verified");
}

#[test]
fn the_key_is_read_from_the_input_and_never_taken_as_an_argument() {
    let w = World::new(None);
    let out = w.run(&["provider", "add", "openai", "--key", "sk-secret"], &[]);
    assert_eq!(code(&out), 2);

    let mut child = w
        .command(&["provider", "add", "openai"], &[])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"sk-secret\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();

    assert_eq!(code(&out), 0, "{}", text(&out.stderr));
    let printed = text(&out.stdout) + &text(&out.stderr);
    assert!(!printed.contains("sk-secret"), "{printed}");
}

#[test]
fn a_short_id_that_fits_two_tasks_is_refused() {
    let w = World::new(None);
    for _ in 0..2 {
        w.run(&["run", "x"], &[finish("done")]);
    }

    // Both ids are of this time, so they begin alike.
    let out = w.run(&["show", "0"], &[]);

    assert_ne!(code(&out), 0);
    let told = text(&out.stderr);
    assert!(told.contains("More than one"), "{told}");
}

#[test]
fn apply_and_discard_say_what_they_did_and_discard_asks_first() {
    let w = World::new(None);
    w.run(&["run", "Add b"], &[write("b.txt"), finish("done")]);
    let first = w.last();
    assert!(w.ok(&["show", &first, "--diff"]).contains("+x"));

    let out = w.run(&["discard", &first], &[]);
    assert_eq!(code(&out), 2, "{}", text(&out.stderr));

    let said = w.ok(&["apply", &first]);
    assert!(said.contains("Applied"), "{said}");
    assert!(w.repo.path().join("b.txt").exists());

    w.run(&["run", "Add c"], &[write("c.txt"), finish("done")]);
    let second = w.last();
    let said = w.ok(&["discard", &second, "--yes"]);
    assert!(said.contains("Discarded"), "{said}");
    assert!(!w.repo.path().join("c.txt").exists());
}

#[test]
fn a_cancelled_task_keeps_what_it_changed() {
    let w = World::new(None);
    w.run(&["run", "x"], &[write("b.txt"), run_command("echo hi")]);
    let id = w.last();

    w.ok(&["cancel", &id]);
    let said = w.ok(&["keep", &id]);

    assert!(said.contains("devflow/"), "{said}");
    assert!(git(w.repo.path(), &["branch", "--list", "devflow/*"]).contains("devflow/"));
}

#[test]
fn text_from_the_model_cannot_control_the_terminal() {
    let w = World::new(None);
    let evil = "\u{1b}[2J\u{1b}]0;owned\u{7}hi\u{202e}there";
    let script = [json!({ "text": evil, "calls": [
        { "name": "finish", "input": { "summary": evil } }
    ] })];

    let out = w.run(&["run", "x"], &script);

    let printed = text(&out.stdout) + &text(&out.stderr);
    assert!(printed.contains("hi"), "{printed}");
    assert!(
        !printed.contains(['\u{1b}', '\u{7}', '\u{202e}']),
        "{printed:?}"
    );
}

#[cfg(unix)]
#[test]
fn ctrl_c_pauses_the_task() {
    use std::io::Read;

    let w = World::new(None);
    let mut child = w
        .command(&["run", "x"], &[json!({ "hang": true })])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Until the model is being asked.
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert_eq!(w.state(), "running");

    let sent = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(sent.success());

    let status = child.wait().unwrap();
    let mut told = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut told)
        .unwrap();
    assert_eq!(status.code(), Some(3), "{told}");
    assert!(told.contains("devflow continue"), "{told}");
    assert_eq!(w.state(), "blocked");
}

#[test]
fn a_key_from_the_environment_is_not_asked_for() {
    let w = World::new(None);

    let out = w
        .command(&["provider", "add", "openai"], &[])
        .env("DEVFLOW_API_KEY", "sk-from-ci")
        .output()
        .unwrap();

    assert_eq!(code(&out), 0, "{}", text(&out.stderr));
    let printed = text(&out.stdout) + &text(&out.stderr);
    assert!(!printed.contains("sk-from-ci"), "{printed}");
}

#[test]
fn data_is_shown_and_deleted_only_when_the_user_says_so() {
    let w = World::new(None);
    w.run(&["run", "Add b"], &[write("b.txt"), finish("Added b")]);

    assert!(w.ok(&["data"]).contains("MB"));
    // No terminal to ask on, and no --yes.
    assert_eq!(code(&w.run(&["data", "delete"], &[])), 2);
    assert!(!w.ok(&["tasks"]).is_empty());

    w.ok(&["data", "delete", "--yes"]);

    assert_eq!(w.ok(&["tasks"]), "");
    assert!(w.repo.path().join("a.txt").exists());
}

#[test]
fn diagnostics_are_shown_and_saved_as_shown() {
    let w = World::new(None);
    let file = w.data.path().join("report.txt");

    let shown = w.ok(&["diagnostics", "--save", file.to_str().unwrap()]);

    let saved = std::fs::read_to_string(file).unwrap();
    assert!(shown.starts_with(&saved), "{shown}");
}

fn last_json(out: &Output) -> Value {
    serde_json::from_str(text(&out.stdout).lines().last().unwrap()).unwrap()
}

#[test]
fn the_json_of_a_task_says_what_it_used() {
    let w = World::new(Some("exit 0"));

    let out = w.run(
        &["--json", "run", "Add b"],
        &[write("b.txt"), finish("Done")],
    );

    let used = &last_json(&out)["used"];
    assert_eq!(used["turns"], 2, "{used}");
    assert!(
        used["tokens"].is_i64() && used["cost_microusd"].is_i64(),
        "{used}"
    );
}

#[test]
fn decline_others_refuses_a_command_not_named_and_goes_on() {
    let w = World::new(Some("exit 0"));
    let script = [
        run_command("echo x > made.txt"),
        write("b.txt"),
        finish("Done"),
    ];

    let out = w.run(&["--json", "run", "Add b", "--decline-others"], &script);

    assert_eq!(code(&out), 0, "{}", text(&out.stderr));
    assert_eq!(last_json(&out)["change"]["files_changed"], 1);
}
