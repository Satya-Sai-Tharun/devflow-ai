//! Running commands.

use std::path::Path;
use std::time::{Duration, Instant};

use devflow_engine::tools::command::{CommandResult, End, run, shorten};
use tokio_util::sync::CancellationToken;

fn child(args: &str) -> String {
    format!("\"{}\" {args}", env!("CARGO_BIN_EXE_test-child"))
}

async fn in_folder(command: &str, folder: &Path, limit: u64) -> CommandResult {
    let cancel = CancellationToken::new();
    let limit = Duration::from_secs(limit);
    run(command, folder, limit, &cancel, &mut |_| {})
        .await
        .unwrap()
}

async fn output(args: &str) -> CommandResult {
    in_folder(&child(args), Path::new("."), 30).await
}

/// Waits until the heartbeat starts, then says whether it has stopped.
async fn stops(file: &Path) -> bool {
    let size = || std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let before = size();
    tokio::time::sleep(Duration::from_secs(1)).await;
    before > 0 && size() == before
}

#[tokio::test]
async fn exit_code_and_joined_output_are_returned() {
    let folder = tempfile::tempdir().unwrap();
    let cancel = CancellationToken::new();
    let mut seen = String::new();
    let result = run(
        &child("exit 3"),
        folder.path(),
        Duration::from_secs(30),
        &cancel,
        &mut |text| seen.push_str(text),
    )
    .await
    .unwrap();
    assert_eq!(result.exit_code, Some(3));
    assert_eq!(result.end, End::Exited);
    assert_eq!(result.output.replace("\r\n", "\n"), "one\ntwo\nthree\n");
    assert_eq!(seen, result.output);
    assert!(result.duration_ms >= 0);

    // The shell runs it, in the folder.
    let listed = in_folder("echo hi> made && echo done", folder.path(), 30).await;
    assert_eq!(listed.exit_code, Some(0));
    assert!(folder.path().join("made").exists());
}

#[tokio::test]
async fn timeout_ends_the_whole_tree() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("beats");
    let started = Instant::now();
    let result = in_folder(&child("tree beats"), folder.path(), 2).await;
    assert_eq!(result.end, End::TimedOut);
    assert_eq!(result.exit_code, None);
    assert!(result.output.contains("started"));
    assert!(started.elapsed() < Duration::from_secs(8));
    assert!(stops(&file).await);
}

#[tokio::test]
async fn cancel_ends_the_whole_tree() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("beats");
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(2)).await;
        stop.cancel();
    });
    let result = run(
        &child("tree beats"),
        folder.path(),
        Duration::from_secs(30),
        &cancel,
        &mut |_| {},
    )
    .await
    .unwrap();
    assert_eq!(result.end, End::Cancelled);
    assert!(stops(&file).await);
}

#[tokio::test]
async fn dropping_the_run_ends_the_whole_tree() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("beats");
    let cancel = CancellationToken::new();
    let command = child("tree beats");
    let mut sink = |_: &str| {};
    let running = run(
        &command,
        folder.path(),
        Duration::from_secs(30),
        &cancel,
        &mut sink,
    );
    let dropped = tokio::time::timeout(Duration::from_secs(2), running).await;
    assert!(dropped.is_err());
    assert!(stops(&file).await);
}

#[tokio::test]
async fn a_child_left_in_the_background_does_not_hang_the_run() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("beats");
    let started = Instant::now();
    let result = in_folder(&child("background beats"), folder.path(), 30).await;
    assert_eq!(result.end, End::Exited);
    assert_eq!(result.exit_code, Some(0));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(stops(&file).await || !file.exists());
}

#[tokio::test]
async fn stdin_is_closed() {
    let result = output("read").await;
    assert_eq!(result.output.trim(), "got 0");
}

#[tokio::test]
async fn keys_are_not_in_the_environment() {
    let secrets = ["DEVFLOW_X", "OPENAI_API_KEY", "MY_TOKEN", "app_secret"];
    if std::env::var_os("MY_TOKEN").is_none() {
        // Changing the variables of this process would change them for every test.
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "keys_are_not_in_the_environment"])
            .envs(secrets.map(|name| (name, "secret")))
            .env("HOME", "/somewhere")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && text.contains("1 passed"), "{text}");
        return;
    }
    let result = output("env").await;
    let names: Vec<String> = result.output.lines().map(str::to_uppercase).collect();
    for name in secrets {
        assert!(!names.contains(&name.to_uppercase()), "{name}");
    }
    assert!(names.contains(&"PATH".into()) && names.contains(&"HOME".into()));
}

#[tokio::test]
async fn endless_output_is_limited() {
    let result = output("flood").await;
    assert_eq!(result.end, End::Exited);
    // 20 MB were written.
    assert!(result.output.len() < 200_100, "{}", result.output.len());
    assert!(result.output.starts_with("xxx"));
    assert!(result.output.trim_end().ends_with("the end"));
    assert!(result.output.contains("bytes left out"));
}

#[tokio::test]
async fn output_that_is_not_utf8_is_shown() {
    let result = output("bytes").await;
    assert_eq!(result.output.trim_end(), "a\u{fffd}b\u{e9}");
}

#[tokio::test]
async fn colour_codes_are_removed() {
    let result = output("colour").await;
    assert_eq!(result.output.trim_end(), "red plain");
}

#[tokio::test]
async fn a_broken_code_hides_nothing_after_its_line() {
    let result = output("codes").await;
    assert_eq!(result.output, "before\n\nafter\nok\n");
}

/// `cmd` would run the first line only, and report success.
#[cfg(windows)]
#[tokio::test]
async fn a_command_of_several_lines_is_refused() {
    let cancel = CancellationToken::new();
    let limit = Duration::from_secs(30);
    let result = run(
        "echo one\necho two",
        Path::new("."),
        limit,
        &cancel,
        &mut |_| {},
    )
    .await;
    assert!(result.is_err());
}

#[test]
fn shorten_keeps_both_ends() {
    assert_eq!(shorten("short", 30_000), "short");
    let long = format!("start{}end", "é".repeat(40_000));
    let short = shorten(&long, 30_000);
    assert!(short.starts_with("start") && short.ends_with("end"));
    assert!(
        short.contains("10008 characters left out"),
        "{}",
        &short[29_000..31_000]
    );
    assert!(short.chars().count() < 30_100);
}
