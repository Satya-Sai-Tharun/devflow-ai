//! A task's own copy of the repository.

mod common;

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{git, repo, write};
use devflow_engine::paths::DataDir;
use devflow_engine::repo::worktree::{Worktree, create, remove, sweep};

const ID: &str = "0199aaaa-bbbb-7ccc-8ddd-eeee12345678";

fn data() -> (tempfile::TempDir, DataDir) {
    let folder = tempfile::tempdir().unwrap();
    let dir = DataDir::at(folder.path().join("data")).unwrap();
    (folder, dir)
}

fn output(folder: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(args)
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}

/// Every file of the folder, without what Git keeps for itself besides the index.
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(root).unwrap().to_path_buf();
            if name.starts_with(".git")
                && !["index", "HEAD", "config"]
                    .iter()
                    .any(|f| name.ends_with(f))
                && !path.is_dir()
            {
                continue;
            }
            if path.is_dir() {
                if name != Path::new(".git/worktrees") && name != Path::new(".git/logs") {
                    folders.push(path);
                }
            } else {
                found.insert(name, fs::read(&path).unwrap());
            }
        }
    }
    found
}

async fn make(project: &Path, dir: &DataDir, title: &str) -> Worktree {
    create(project, dir, ID, title, "HEAD", false)
        .await
        .unwrap()
}

#[tokio::test]
async fn creating_leaves_the_users_folder_unchanged() {
    let project = repo(&[("a.txt", "one"), ("sub dir/b.txt", "two")]);
    write(project.path(), "a.txt", "changed");
    write(project.path(), "staged.txt", "staged");
    git(project.path(), &["add", "staged.txt"]);
    write(project.path(), "untracked.txt", "new");
    let before = files(project.path());
    let status = output(project.path(), &["status", "--porcelain"]);
    let (_keep, dir) = data();

    let tree = make(project.path(), &dir, "Add a thing").await;

    assert_eq!(files(project.path()), before);
    assert_eq!(output(project.path(), &["status", "--porcelain"]), status);
    assert_eq!(
        output(project.path(), &["branch", "--show-current"]),
        "main\n"
    );
    assert_eq!(tree.path, dir.worktrees().join(ID));
    assert_eq!(tree.branch, "devflow/12345678-add-a-thing");
    assert_eq!(
        tree.base_commit,
        output(project.path(), &["rev-parse", "HEAD"]).trim()
    );
    assert_eq!(
        fs::read_to_string(tree.path.join("a.txt"))
            .unwrap()
            .trim_end(),
        "one"
    );
}

#[tokio::test]
async fn untracked_files_are_not_copied() {
    let project = repo(&[("a.txt", "one")]);
    write(project.path(), ".env", "SECRET=1");
    let (_keep, dir) = data();
    let tree = make(project.path(), &dir, "t").await;
    assert!(!tree.path.join(".env").exists());
}

#[tokio::test]
async fn the_branch_name_is_safe() {
    let long = "長".repeat(200);
    let titles = [
        "日本語のタイトル",
        "../../etc",
        "a~^:?*[\\b",
        "name.lock",
        "!!! ???",
        "",
        "@{-1}",
        "--option",
        &long,
    ];
    let project = repo(&[]);
    let (_keep, dir) = data();
    for title in titles {
        let tree = make(project.path(), &dir, title).await;
        git(
            project.path(),
            &["check-ref-format", "--branch", &tree.branch],
        );
        assert!(tree.branch.starts_with("devflow/12345678-"), "{title}");
        assert!(tree.branch.chars().count() <= 60, "{title}");
        remove(project.path(), &tree, false).await.unwrap();
    }
}

#[tokio::test]
async fn a_taken_branch_name_gets_a_number() {
    let project = repo(&[]);
    git(project.path(), &["branch", "devflow/12345678-t"]);
    let (_keep, dir) = data();
    assert_eq!(
        make(project.path(), &dir, "t").await.branch,
        "devflow/12345678-t-2"
    );
}

#[tokio::test]
async fn create_after_a_crash_starts_clean() {
    let project = repo(&[("a.txt", "one")]);
    let (_keep, dir) = data();
    // Half made and not known to Git.
    write(&dir.worktrees().join(ID), "rest.txt", "rest");
    let first = make(project.path(), &dir, "t").await;
    assert!(!first.path.join("rest.txt").exists());

    // Made, and then the process died before the task was saved.
    write(&first.path, "rest.txt", "rest");
    let second = make(project.path(), &dir, "t").await;

    assert_eq!(second.branch, first.branch);
    assert!(!second.path.join("rest.txt").exists());
    assert!(second.path.join("a.txt").exists());
}

#[tokio::test]
async fn remove_works_when_the_folder_is_already_gone() {
    let project = repo(&[]);
    let (_keep, dir) = data();
    let tree = make(project.path(), &dir, "t").await;
    fs::remove_dir_all(&tree.path).unwrap();

    remove(project.path(), &tree, false).await.unwrap();

    assert_eq!(
        output(project.path(), &["branch", "--list", "devflow/*"]),
        ""
    );
    assert!(!output(project.path(), &["worktree", "list"]).contains("devflow"));
    remove(project.path(), &tree, false).await.unwrap();
}

#[tokio::test]
async fn remove_can_keep_the_branch() {
    let project = repo(&[]);
    let (_keep, dir) = data();
    let tree = make(project.path(), &dir, "t").await;
    write(&tree.path, "not committed.txt", "x");

    remove(project.path(), &tree, true).await.unwrap();

    assert!(!tree.path.exists());
    assert!(output(project.path(), &["branch", "--list", &tree.branch]).contains("devflow"));
}

#[tokio::test]
async fn sweep_only_deletes_unknown_folders_in_worktrees() {
    let (keep, dir) = data();
    let outside = keep.path().join("outside");
    write(&outside, "precious.txt", "x");
    for name in ["known", "unknown"] {
        write(&dir.worktrees().join(name), "f", "x");
    }
    write(&dir.worktrees(), "a file", "x");
    link(&outside, &dir.worktrees().join("link"));
    link(&outside, &dir.worktrees().join("unknown").join("inner"));
    let known = HashSet::from([dir.worktrees().join("known")]);

    assert_eq!(sweep(&dir, &known).await.unwrap(), 1);

    assert!(dir.worktrees().join("known").exists());
    assert!(!dir.worktrees().join("unknown").exists());
    assert!(dir.worktrees().join("a file").exists());
    assert!(outside.join("precious.txt").exists());
}

fn link(target: &Path, at: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, at).unwrap();
    // A junction needs no permission, a symbolic link does.
    #[cfg(windows)]
    assert!(
        Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([at, target])
            .output()
            .unwrap()
            .status
            .success()
    );
}

fn has_lfs() -> bool {
    let found = Command::new("git").args(["lfs", "version"]).output();
    found.is_ok_and(|output| output.status.success())
}

#[tokio::test]
async fn git_lfs_content_is_checked_out_and_nothing_is_downloaded() {
    if !has_lfs() {
        eprintln!("skipped: git-lfs is not installed");
        return;
    }
    let project = repo(&[]);
    git(project.path(), &["lfs", "install", "--local"]);
    write(project.path(), ".gitattributes", "*.bin filter=lfs -text\n");
    write(project.path(), "here.bin", "stored on this computer");
    write(project.path(), "away.bin", "only on the server");
    git(project.path(), &["add", "-A"]);
    git(project.path(), &["commit", "-q", "-m", "lfs"]);
    let pointer = output(project.path(), &["cat-file", "blob", "HEAD:away.bin"]);
    let oid = pointer
        .split("sha256:")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    let object = project
        .path()
        .join(".git/lfs/objects")
        .join(&oid[..2])
        .join(&oid[2..4]);
    fs::remove_file(object.join(oid)).unwrap();
    // A download over SSH would run the program that the repository names.
    let marker = project.path().join("marker");
    let program = format!(
        "echo ran >> '{}'; false",
        marker.to_str().unwrap().replace('\\', "/")
    );
    git(project.path(), &["config", "core.sshCommand", &program]);
    git(
        project.path(),
        &["config", "lfs.url", "ssh://git@localhost/x"],
    );
    let (_keep, dir) = data();

    let tree = make(project.path(), &dir, "t").await;

    let read = |name: &str| fs::read_to_string(tree.path.join(name)).unwrap();
    assert_eq!(read("here.bin"), "stored on this computer");
    assert!(read("away.bin").starts_with("version https://git-lfs"));
    assert!(!marker.exists());
}

/// `cargo test -p devflow-engine --release --test worktree -- --ignored --nocapture`
#[tokio::test]
#[ignore = "a measurement, not a check"]
async fn measure_create_on_10_000_files() {
    let names: Vec<String> = (0..10_000)
        .map(|n| format!("d{}/f{n}.txt", n / 100))
        .collect();
    let content: Vec<(&str, &str)> = names
        .iter()
        .map(|n| (n.as_str(), "a line of text\n"))
        .collect();
    let project = repo(&content);
    let (_keep, dir) = data();
    for _ in 0..10 {
        let start = std::time::Instant::now();
        let tree = make(project.path(), &dir, "t").await;
        println!("{} ms", start.elapsed().as_millis());
        remove(project.path(), &tree, false).await.unwrap();
    }
}
