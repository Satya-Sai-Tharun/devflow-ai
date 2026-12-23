//! Showing, applying and keeping what a task changed.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use common::{git, repo, write};
use devflow_engine::error::ErrorCode;
use devflow_engine::paths::DataDir;
use devflow_engine::repo::changes::{ChangeKind, apply, commit_all, file_diff, summary, tree_id};
use devflow_engine::repo::worktree::{Worktree, create, remove};
use devflow_engine::store::{ChangeStatus, NewTask, Store};
use sqlx::Connection;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};

const ID: &str = "0199aaaa-bbbb-7ccc-8ddd-eeee12345678";
const BINARY: &[u8] = &[0, 1, 2, 255, 0, 3];

fn output(folder: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(args)
        .output()
        .unwrap();
    String::from_utf8(out.stdout).unwrap()
}

/// What must not move: the commit, the branch and the index.
fn marks(project: &Path) -> (String, String, Vec<u8>) {
    (
        output(project, &["rev-parse", "HEAD"]),
        output(project, &["branch", "--show-current"]),
        fs::read(project.join(".git/index")).unwrap(),
    )
}

struct Fixture {
    project: tempfile::TempDir,
    tree: Worktree,
    _data: tempfile::TempDir,
}

async fn fixture(files: &[(&str, &str)]) -> Fixture {
    fixture_of(repo(files)).await
}

async fn fixture_of(project: tempfile::TempDir) -> Fixture {
    let data = tempfile::tempdir().unwrap();
    let dir = DataDir::at(data.path().join("data")).unwrap();
    let tree = create(project.path(), &dir, ID, "t", "HEAD", false)
        .await
        .unwrap();
    Fixture {
        project,
        tree,
        _data: data,
    }
}

impl Fixture {
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.project.path().join(name)).unwrap()
    }

    async fn apply(&self) -> Result<(), devflow_engine::error::Error> {
        apply(self.project.path(), &self.tree).await
    }
}

/// Add, change, delete, rename, a binary file and the executable bit.
async fn work(f: &Fixture) {
    let tree = &f.tree.path;
    write(tree, "new dir/ä new.txt", "new\n");
    write(tree, "change.txt", "after\n");
    fs::remove_file(tree.join("delete.txt")).unwrap();
    fs::rename(tree.join("old name.txt"), tree.join("new name.txt")).unwrap();
    fs::write(tree.join("blob.bin"), BINARY).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(tree.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    }
}

const FILES: &[(&str, &str)] = &[
    ("change.txt", "before\n"),
    ("delete.txt", "gone\n"),
    (
        "old name.txt",
        "a file that keeps its content\nover a move\n",
    ),
    ("run.sh", "echo\n"),
    ("other.txt", "other\n"),
];

#[tokio::test]
async fn apply_writes_uncommitted_edits() {
    let f = fixture(FILES).await;
    work(&f).await;
    let before = marks(f.project.path());

    f.apply().await.unwrap();

    assert_eq!(f.read("new dir/ä new.txt").trim_end(), "new");
    assert_eq!(f.read("change.txt").trim_end(), "after");
    assert!(!f.project.path().join("delete.txt").exists());
    assert!(!f.project.path().join("old name.txt").exists());
    assert!(f.read("new name.txt").starts_with("a file"));
    assert_eq!(fs::read(f.project.path().join("blob.bin")).unwrap(), BINARY);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(f.project.path().join("run.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o111, 0o111);
    }
    assert_eq!(marks(f.project.path()), before);
}

#[tokio::test]
async fn apply_works_after_commit_all_and_when_the_project_moved_on() {
    let f = fixture(FILES).await;
    work(&f).await;
    assert!(commit_all(&f.tree, "Do it").await.unwrap().is_some());
    assert_eq!(commit_all(&f.tree, "Again").await.unwrap(), None);
    assert_eq!(
        output(&f.tree.path, &["log", "-1", "--format=%an <%ae> %cn %s"]).trim(),
        "DevFlow <devflow@localhost> DevFlow Do it"
    );
    write(f.project.path(), "other.txt", "moved on\n");
    git(f.project.path(), &["commit", "-q", "-am", "elsewhere"]);
    let before = marks(f.project.path());

    f.apply().await.unwrap();

    assert_eq!(f.read("change.txt").trim_end(), "after");
    assert_eq!(f.read("other.txt").trim_end(), "moved on");
    assert_eq!(marks(f.project.path()), before);
}

#[tokio::test]
async fn apply_refuses_dirty_files_and_names_them() {
    let f = fixture(FILES).await;
    work(&f).await;
    write(f.project.path(), "change.txt", "mine\n");
    write(f.project.path(), "other.txt", "also mine\n");

    let error = f.apply().await.unwrap_err();

    assert_eq!(error.code, ErrorCode::ApplyDirty);
    assert!(error.message.contains("change.txt"), "{}", error.message);
    assert!(!error.message.contains("other.txt"), "{}", error.message);
    assert_eq!(f.read("change.txt"), "mine\n");
    assert_eq!(f.read("delete.txt").trim_end(), "gone");
    assert!(!f.project.path().join("new name.txt").exists());

    // A dirty file the change does not touch is no obstacle.
    git(f.project.path(), &["checkout", "-q", "change.txt"]);
    f.apply().await.unwrap();
    assert_eq!(f.read("other.txt"), "also mine\n");
    assert_eq!(f.read("change.txt").trim_end(), "after");
}

#[tokio::test]
async fn apply_refuses_what_does_not_fit() {
    let f = fixture(FILES).await;
    work(&f).await;
    write(f.project.path(), "new name.txt", "in the way\n");
    let error = f.apply().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::ApplyConflict);
    assert!(error.message.contains("new name.txt"), "{}", error.message);
    fs::remove_file(f.project.path().join("new name.txt")).unwrap();

    write(f.project.path(), "change.txt", "somebody else\n");
    git(f.project.path(), &["commit", "-q", "-am", "same file"]);
    let error = f.apply().await.unwrap_err();
    assert_eq!(error.code, ErrorCode::ApplyConflict);
    assert_eq!(f.read("change.txt"), "somebody else\n");
    assert_eq!(f.read("delete.txt").trim_end(), "gone");
    assert!(!f.project.path().join("new name.txt").exists());
}

#[tokio::test]
async fn a_failure_in_the_middle_restores_everything() {
    let f = fixture(&[("a.txt", "a\n"), ("z/last.txt", "z\n")]).await;
    write(&f.tree.path, "a.txt", "changed\n");
    write(&f.tree.path, "added.txt", "added\n");
    write(&f.tree.path, "z/last.txt", "changed\n");
    let (a, last) = (f.read("a.txt"), f.read("z/last.txt"));

    // Make the last file impossible to replace.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let folder = f.project.path().join("z");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    }
    #[cfg(windows)]
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(f.project.path().join("z/last.txt"))
            .unwrap()
    };

    let result = f.apply().await;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let folder = f.project.path().join("z");
        fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(windows)]
    drop(held);
    assert!(result.is_err());
    assert_eq!(f.read("a.txt"), a);
    assert_eq!(f.read("z/last.txt"), last);
    assert!(!f.project.path().join("added.txt").exists());
}

#[tokio::test]
async fn apply_with_windows_line_endings() {
    for autocrlf in ["true", "false"] {
        let project = repo(&[("a.txt", "one\ntwo\nthree\n")]);
        git(project.path(), &["config", "core.autocrlf", autocrlf]);
        fs::remove_file(project.path().join("a.txt")).unwrap();
        git(project.path(), &["checkout", "-q", "a.txt"]);
        let f = fixture_of(project).await;
        let content = fs::read_to_string(f.tree.path.join("a.txt")).unwrap();
        write(&f.tree.path, "a.txt", &content.replace("two", "2"));

        f.apply().await.unwrap();

        let ending = if autocrlf == "true" { "\r\n" } else { "\n" };
        assert_eq!(
            f.read("a.txt"),
            ["one", "2", "three", ""].join(ending),
            "{autocrlf}"
        );
    }
}

#[tokio::test]
async fn the_diff_includes_uncommitted_work_in_the_worktree() {
    let f = fixture(FILES).await;
    work(&f).await;
    write(&f.tree.path, "tests/a.rs", "1\n2\n");
    let index = output(&f.tree.path, &["rev-parse", "--git-path", "index"]);
    let index = f.tree.path.join(index.trim());
    let before = fs::read(&index).unwrap();
    let start = tree_id(&f.tree).await.unwrap();

    let changes = summary(&f.tree).await.unwrap();

    assert_eq!(fs::read(&index).unwrap(), before);
    let by_name = |name: &str| changes.iter().find(|c| c.path == name).unwrap();
    assert_eq!(by_name("new dir/ä new.txt").kind, ChangeKind::Added);
    assert_eq!(by_name("delete.txt").kind, ChangeKind::Deleted);
    assert_eq!(by_name("new name.txt").kind, ChangeKind::Renamed);
    assert_eq!(
        by_name("new name.txt").old_path.as_deref(),
        Some("old name.txt")
    );
    let changed = by_name("change.txt");
    assert_eq!(
        (changed.kind, changed.insertions, changed.deletions),
        (ChangeKind::Modified, 1, 1)
    );
    assert!(by_name("blob.bin").binary);
    assert!(by_name("tests/a.rs").is_test && !changed.is_test);

    let diff = file_diff(&f.tree, "change.txt").await.unwrap();
    assert!(
        diff.text.contains("-before") && diff.text.contains("+after"),
        "{}",
        diff.text
    );
    assert!(!diff.text.contains("delete.txt") && !diff.truncated);
    let moved = file_diff(&f.tree, "new name.txt").await.unwrap();
    assert!(
        moved.text.contains("rename from old name.txt"),
        "{}",
        moved.text
    );
    for path in ["other.txt", "*", ":/", "../x"] {
        let error = file_diff(&f.tree, path).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::NotFound, "{path}");
    }

    // The same content gives the same id, and a change gives another.
    assert_eq!(tree_id(&f.tree).await.unwrap(), start);
    commit_all(&f.tree, "m").await.unwrap();
    assert_eq!(tree_id(&f.tree).await.unwrap(), start);
    write(&f.tree.path, "change.txt", "later\n");
    assert_ne!(tree_id(&f.tree).await.unwrap(), start);
}

#[tokio::test]
async fn keeping_leaves_the_branch_with_the_work() {
    let f = fixture(FILES).await;
    write(&f.tree.path, "change.txt", "after\n");
    commit_all(&f.tree, "m").await.unwrap();
    remove(f.project.path(), &f.tree, true).await.unwrap();
    let kept = format!("{}:change.txt", f.tree.branch);
    assert_eq!(
        output(f.project.path(), &["show", &kept]).trim_end(),
        "after"
    );
}

#[tokio::test]
async fn a_change_set_is_decided_once() {
    let data = tempfile::tempdir().unwrap();
    let dir = DataDir::at(data.path().to_owned()).unwrap();
    let store = Store::open(&dir).await.unwrap();
    let options = SqliteConnectOptions::new().filename(dir.database());
    let mut db = SqliteConnection::connect_with(&options).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO providers (id, kind, name, base_url, created_at)
             VALUES ('v', 'anthropic', 'v', 'https://example.com', 0);
         INSERT INTO projects (id, name, path, created_at, last_opened_at)
             VALUES ('p', 'p', '/p', 0, 0);",
    )
    .execute(&mut db)
    .await
    .unwrap();
    db.close().await.unwrap();
    let task = store
        .create_task(NewTask {
            project_id: "p".into(),
            parent_id: None,
            prompt: "x".into(),
            provider_id: "v".into(),
            model: "m".into(),
            token_limit: 1000,
            cost_limit_microusd: None,
        })
        .await
        .unwrap();

    let code = |e: devflow_engine::error::Error| e.code;
    assert_eq!(
        code(store.change_set(&task.id).await.unwrap_err()),
        ErrorCode::NotFound
    );
    store
        .put_change_set(&task.id, "abc", 1, 2, 3)
        .await
        .unwrap();
    // It can be measured again while it is open.
    let set = store
        .put_change_set(&task.id, "def", 4, 5, 6)
        .await
        .unwrap();
    assert_eq!(
        (
            set.head_commit.as_str(),
            set.files_changed,
            set.insertions,
            set.deletions
        ),
        ("def", 4, 5, 6)
    );
    assert_eq!((set.status, set.decided_at), (ChangeStatus::Open, None));

    let open = store.decide_change_set(&task.id, ChangeStatus::Open).await;
    assert_eq!(code(open.unwrap_err()), ErrorCode::InvalidInput);
    let set = store
        .decide_change_set(&task.id, ChangeStatus::Applied)
        .await
        .unwrap();
    assert_eq!(set.status, ChangeStatus::Applied);
    assert!(set.decided_at.is_some());
    let again = store
        .decide_change_set(&task.id, ChangeStatus::Discarded)
        .await;
    assert_eq!(code(again.unwrap_err()), ErrorCode::Conflict);
    let again = store.put_change_set(&task.id, "x", 0, 0, 0).await;
    assert_eq!(code(again.unwrap_err()), ErrorCode::Conflict);
    let missing = store.decide_change_set("none", ChangeStatus::Applied).await;
    assert_eq!(code(missing.unwrap_err()), ErrorCode::NotFound);
}

#[tokio::test]
async fn a_worktree_runs_a_command_and_applies_what_it_did() {
    use devflow_engine::tools::Workspace;
    use devflow_engine::tools::command::run;
    use devflow_engine::tools::files::{edit_file, read_file};

    let f = fixture(&[("a.txt", "one\n")]).await;
    let mut ws = Workspace {
        root: f.tree.path.clone(),
        seen: Default::default(),
    };
    read_file(&mut ws, "a.txt", None, None).unwrap();
    edit_file(&mut ws, "a.txt", "one", "two").unwrap();
    let cancel = Default::default();
    let ran = run(
        "echo made> made.txt",
        &f.tree.path,
        std::time::Duration::from_secs(30),
        &cancel,
        &mut |_| {},
    )
    .await
    .unwrap();
    assert_eq!(ran.exit_code, Some(0));
    assert_eq!(summary(&f.tree).await.unwrap().len(), 2);

    f.apply().await.unwrap();
    remove(f.project.path(), &f.tree, false).await.unwrap();

    assert_eq!(f.read("a.txt").trim_end(), "two");
    assert_eq!(f.read("made.txt").trim_end(), "made");
    assert!(!f.tree.path.exists());
}

/// A link to a folder: a junction on Windows, which needs no privilege.
fn link_folder(link: &Path, target: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    assert!(
        Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[tokio::test]
async fn settings_of_the_user_do_not_change_what_is_applied() {
    let base = "a\nb\nc\nd\ne\nf\ng\nh\n";
    for (key, value) in [
        ("diff.context", "0"),
        ("color.ui", "always"),
        ("core.safecrlf", "true"),
    ] {
        let project = repo(&[("a.txt", base)]);
        git(project.path(), &["config", key, value]);
        if key == "core.safecrlf" {
            git(project.path(), &["config", "core.autocrlf", "true"]);
        }
        let f = fixture_of(project).await;
        // Line endings of one kind only, whatever the checkout wrote.
        write(&f.tree.path, "a.txt", &base.replace("e\n", "e\nnew\n"));

        f.apply().await.unwrap_or_else(|e| panic!("{key}: {e:?}"));

        assert_eq!(
            f.read("a.txt").replace("\r\n", "\n"),
            base.replace("e\n", "e\nnew\n"),
            "{key}"
        );
    }
}

#[tokio::test]
async fn apply_writes_nothing_through_a_link_to_a_folder() {
    let f = fixture(&[("sub/a.txt", "one\n")]).await;
    write(&f.tree.path, "sub/a.txt", "two\n");
    let outside = tempfile::tempdir().unwrap();
    let sub = f.project.path().join("sub");
    fs::rename(sub.join("a.txt"), outside.path().join("a.txt")).unwrap();
    fs::remove_dir(&sub).unwrap();
    link_folder(&sub, outside.path());

    let error = f.apply().await.unwrap_err();

    // Git on Windows sees through a junction. Elsewhere it reports the link as
    // the user's own change, which is refused first.
    let expected: &[ErrorCode] = if cfg!(windows) {
        &[ErrorCode::ApplyConflict]
    } else {
        &[ErrorCode::ApplyConflict, ErrorCode::ApplyDirty]
    };
    assert!(expected.contains(&error.code), "{}", error.message);
    assert_eq!(
        fs::read_to_string(outside.path().join("a.txt")).unwrap(),
        "one\n"
    );
}

#[tokio::test]
async fn apply_refuses_a_file_where_a_folder_is_needed() {
    let f = fixture(&[("a.txt", "one\n")]).await;
    write(&f.tree.path, "d/new.txt", "new\n");
    // Ignored in the project only, so `status` says nothing of it.
    write(f.project.path(), ".gitignore", "d\n.gitignore\n");
    write(f.project.path(), "d", "mine\n");

    let error = f.apply().await.unwrap_err();

    assert_eq!(error.code, ErrorCode::ApplyConflict, "{}", error.message);
    assert_eq!(f.read("d"), "mine\n");
}

#[tokio::test]
async fn an_apply_that_is_dropped_still_finishes() {
    let f = fixture(&[("a.txt", "before\n")]).await;
    write(&f.tree.path, "a.txt", "after\n");

    let dropped = tokio::time::timeout(Duration::ZERO, f.apply()).await;

    assert!(dropped.is_err());
    for _ in 0..300 {
        if f.read("a.txt").trim_end() == "after" {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the change did not arrive");
}

#[tokio::test]
async fn a_rename_that_only_changes_case_is_seen() {
    let f = fixture(&[("Name.txt", "one\n")]).await;
    fs::rename(f.tree.path.join("Name.txt"), f.tree.path.join("name.txt")).unwrap();

    let changes = summary(&f.tree).await.unwrap();

    assert!(changes.iter().any(|c| c.path == "name.txt"), "{changes:?}");
}

#[tokio::test]
async fn a_very_large_change_is_shown_cut_and_applied() {
    let f = fixture(&[("a.txt", "one\n")]).await;
    let big = "0123456789012345678901234567890\n".repeat(1_100_000);
    write(&f.tree.path, "big.txt", &big);

    let diff = file_diff(&f.tree, "big.txt").await.unwrap();
    f.apply().await.unwrap();

    assert!(diff.truncated && diff.text.len() <= 1 << 20);
    assert_eq!(f.read("big.txt").replace("\r\n", "\n").len(), big.len());
}

#[tokio::test]
async fn one_apply_at_a_time_writes_into_a_folder() {
    let f = fixture(&[("a.txt", "before\n")]).await;
    write(&f.tree.path, "a.txt", "after\n");
    // Another apply, also one of another program, holds this.
    let held = fs::File::create(f.project.path().join(".git/devflow-apply.lock")).unwrap();
    held.try_lock().unwrap();

    let error = f.apply().await.unwrap_err();

    assert_eq!(error.code, ErrorCode::Conflict, "{}", error.message);
    assert_eq!(f.read("a.txt").trim_end(), "before");
    drop(held);
    f.apply().await.unwrap();
    assert_eq!(f.read("a.txt").trim_end(), "after");
}

#[tokio::test]
async fn keeping_keeps_a_rename_that_only_changes_case() {
    let f = fixture(&[("Name.txt", "one\n")]).await;
    fs::rename(f.tree.path.join("Name.txt"), f.tree.path.join("name.txt")).unwrap();

    assert!(commit_all(&f.tree, "m").await.unwrap().is_some());

    let names = output(&f.tree.path, &["ls-tree", "--name-only", "HEAD"]);
    assert_eq!(names.trim(), "name.txt");
}

#[tokio::test]
async fn a_folder_renamed_only_by_case_has_one_name() {
    let f = fixture(&[("Dir/x.txt", "one\n")]).await;
    fs::rename(f.tree.path.join("Dir"), f.tree.path.join("dir")).unwrap();

    let changes = summary(&f.tree).await.unwrap();
    commit_all(&f.tree, "m").await.unwrap();

    let renamed: Vec<_> = changes.iter().map(|c| (c.kind, c.path.as_str())).collect();
    assert_eq!(renamed, [(ChangeKind::Renamed, "dir/x.txt")]);
    let names = output(&f.tree.path, &["ls-tree", "-r", "--name-only", "HEAD"]);
    assert_eq!(names.trim(), "dir/x.txt");
}

/// A write that fails part way, as with a full disk (THREAT_MODEL T13).
#[cfg(unix)]
#[tokio::test]
async fn apply_that_cannot_write_leaves_the_folder_as_before() {
    use std::os::unix::fs::PermissionsExt;

    let f = fixture(&[("a.txt", "before\n"), ("locked/b.txt", "before\n")]).await;
    write(&f.tree.path, "a.txt", "after\n");
    write(&f.tree.path, "locked/b.txt", "after\n");
    let locked = f.project.path().join("locked");
    let mode = |m| fs::set_permissions(&locked, fs::Permissions::from_mode(m)).unwrap();
    let before = marks(f.project.path());

    mode(0o555);
    let result = f.apply().await;
    mode(0o755);

    let error = result.unwrap_err();
    assert_eq!(error.code, ErrorCode::ApplyConflict);
    assert!(
        error.message.contains("Nothing was changed"),
        "{}",
        error.message
    );
    assert_eq!(f.read("a.txt"), "before\n");
    assert_eq!(f.read("locked/b.txt"), "before\n");
    assert_eq!(marks(f.project.path()), before);
}
