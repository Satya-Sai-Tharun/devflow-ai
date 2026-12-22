//! Commands in a container (ADR 0024). They need Docker or Podman, so they are
//! run by name: `cargo test -p devflow-engine --test container -- --ignored`.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use devflow_engine::tools::command::{CommandResult, End};
use devflow_engine::tools::container::{Container, find_runtime};
use tokio_util::sync::CancellationToken;

/// A folder laid out as a task's worktree is.
fn worktree() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join(".git"), "gitdir: elsewhere\n").unwrap();
    folder
}

async fn container() -> Container {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Container {
        runtime: find_runtime().await.unwrap(),
        image: "busybox".into(),
        task: format!("test-{}-{next}", std::process::id()),
        network: false,
    }
}

async fn inside(container: &Container, command: &str, folder: &Path) -> CommandResult {
    let cancel = CancellationToken::new();
    container
        .run(
            command,
            folder,
            Duration::from_secs(120),
            &cancel,
            &mut |_| {},
        )
        .await
        .unwrap()
}

fn left(container: &Container) -> String {
    let filter = format!("label=devflow.task={}", container.task);
    let out = Command::new(&container.runtime)
        .args(["ps", "-aq", "--filter", &filter])
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

#[tokio::test]
#[ignore = "needs Docker or Podman"]
async fn the_command_works_on_the_worktree() {
    let folder = worktree();
    let container = container().await;

    let result = inside(
        &container,
        "echo hi > made; echo done; exit 3",
        folder.path(),
    )
    .await;

    assert_eq!((result.end, result.exit_code), (End::Exited, Some(3)));
    assert_eq!(result.output, "done\n");
    let made = std::fs::read_to_string(folder.path().join("made")).unwrap();
    assert_eq!(made, "hi\n");
    assert_eq!(left(&container), "");
}

#[tokio::test]
#[ignore = "needs Docker or Podman"]
async fn a_file_outside_the_worktree_cannot_be_read() {
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret");
    std::fs::write(&secret, "the secret words").unwrap();
    let folder = worktree();
    let path = secret.to_str().unwrap().replace('\\', "/");

    let command = format!("cat '{path}' || ls -R /work/..  | head -200");
    let result = inside(&container().await, &command, folder.path()).await;

    assert!(
        !result.output.contains("the secret words"),
        "{}",
        result.output
    );
    assert!(!result.output.contains("secret\n"), "{}", result.output);
}

#[tokio::test]
#[ignore = "needs Docker or Podman"]
async fn there_is_no_network() {
    let folder = worktree();
    let mut container = container().await;
    // Every interface but the one that reaches only the container itself.
    let command = "ls /sys/class/net | grep -vx lo || echo none";

    let closed = inside(&container, command, folder.path()).await;
    assert!(!closed.output.contains("eth"), "{}", closed.output);
    container.network = true;
    let open = inside(&container, command, folder.path()).await;
    assert!(open.output.contains("eth"), "{}", open.output);
}

#[tokio::test]
#[ignore = "needs Docker or Podman"]
async fn git_cannot_be_changed() {
    let folder = worktree();
    let command = "echo gitdir: /work/evil > .git; rm -f .git; mv .git moved; \
                   echo gitdir: /work/evil > .GIT; true";

    inside(&container().await, command, folder.path()).await;

    let git = std::fs::read_to_string(folder.path().join(".git")).unwrap();
    assert_eq!(git, "gitdir: elsewhere\n");
}

#[tokio::test]
#[ignore = "needs Docker or Podman"]
async fn no_variable_of_the_computer_is_in_the_environment() {
    let folder = worktree();

    let result = inside(&container().await, "env", folder.path()).await;

    // Cargo sets these for this test, so the computer has them.
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    assert!(!result.output.contains("CARGO_"), "{}", result.output);
}

#[tokio::test]
#[ignore = "needs Docker or Podman"]
async fn the_time_limit_ends_the_container() {
    let folder = worktree();
    let container = container().await;
    let cancel = CancellationToken::new();
    // The first run may pull the image, which must not count here.
    inside(&container, "true", folder.path()).await;

    let result = container
        .run(
            "sleep 60",
            folder.path(),
            Duration::from_secs(3),
            &cancel,
            &mut |_| {},
        )
        .await
        .unwrap();

    assert_eq!(result.end, End::TimedOut);
    assert_eq!(left(&container), "");
}

#[tokio::test]
#[ignore = "needs Docker or Podman"]
async fn cancelling_leaves_no_container() {
    let folder = worktree();
    let container = container().await;
    let cancel = CancellationToken::new();
    let stop = cancel.clone();

    let result = container
        .run(
            "echo up; sleep 60",
            folder.path(),
            Duration::from_secs(120),
            &cancel,
            &mut |text| {
                if text.contains("up") {
                    stop.cancel();
                }
            },
        )
        .await
        .unwrap();

    assert_eq!(result.end, End::Cancelled);
    assert_eq!(left(&container), "");
}

#[tokio::test]
#[ignore = "needs Docker or Podman"]
async fn a_dropped_run_leaves_no_container_behind_the_next_one() {
    let folder = worktree();
    let container = container().await;
    let cancel = CancellationToken::new();
    inside(&container, "true", folder.path()).await;

    let mut quiet = |_: &str| {};
    let run = container.run(
        "sleep 60",
        folder.path(),
        Duration::from_secs(120),
        &cancel,
        &mut quiet,
    );
    assert!(
        tokio::time::timeout(Duration::from_secs(3), run)
            .await
            .is_err()
    );
    container.remove_leftovers().await.unwrap();

    assert_eq!(left(&container), "");
}

#[tokio::test]
async fn without_a_runtime_nothing_runs() {
    let folder = worktree();
    let container = Container {
        runtime: "devflow-no-such-runtime".into(),
        image: "busybox".into(),
        task: "none".into(),
        network: false,
    };
    let cancel = CancellationToken::new();

    let refused = container
        .run(
            "echo x > ran",
            folder.path(),
            Duration::from_secs(30),
            &cancel,
            &mut |_| {},
        )
        .await;

    assert!(refused.is_err());
    assert!(!folder.path().join("ran").exists());
}
