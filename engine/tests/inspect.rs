//! Looking at a folder.

mod common;

use std::process::Command;

use common::{git, repo, write};
use devflow_engine::error::ErrorCode;
use devflow_engine::repo::{git_version, inspect};

/// Runs one test of this binary again with other environment variables, because
/// changing them in this process would change them for every test.
fn rerun(test: &str, vars: &[(&str, &std::ffi::OsStr)]) {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test])
        .env("DEVFLOW_TEST_CHILD", "1")
        .envs(vars.iter().copied())
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && out.contains("1 passed"), "{out}");
}

fn is_child() -> bool {
    std::env::var_os("DEVFLOW_TEST_CHILD").is_some()
}

#[tokio::test]
async fn a_subfolder_finds_the_top_folder() {
    let folder = repo(&[("sub dir/ü.txt", "one")]);
    write(folder.path(), "sub dir/ü.txt", "two");
    write(folder.path(), "new file.txt", "new");

    let info = inspect(&folder.path().join("sub dir")).await.unwrap();

    let top = folder.path().canonicalize().unwrap();
    assert_eq!(info.root.canonicalize().unwrap(), top);
    assert_eq!(info.name, top.file_name().unwrap().to_str().unwrap());
    assert_eq!(info.branch.as_deref(), Some("main"));
    assert_eq!(info.head.len(), 40);
    assert_eq!(info.dirty_files, 2);
    assert!(!info.submodules);
    assert!(git_version().await.unwrap().starts_with(char::is_numeric));
}

#[tokio::test]
async fn a_renamed_file_counts_once() {
    let folder = repo(&[("a.txt", "the same content\n"), (".gitmodules", "")]);
    git(folder.path(), &["mv", "a.txt", "b.txt"]);

    let info = inspect(folder.path()).await.unwrap();

    assert_eq!(info.dirty_files, 1);
    assert!(info.submodules);
}

#[tokio::test]
async fn a_plain_folder_is_not_a_repository() {
    let folder = tempfile::tempdir().unwrap();
    let error = inspect(folder.path()).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotARepository);
    let error = inspect(&folder.path().join("missing")).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_repository_without_commits_is_reported() {
    let folder = tempfile::tempdir().unwrap();
    git(folder.path(), &["init", "-q"]);
    let error = inspect(folder.path()).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::NoCommits);
}

#[tokio::test]
async fn a_detached_head_has_no_branch() {
    let folder = repo(&[]);
    git(folder.path(), &["checkout", "-q", "--detach"]);
    assert_eq!(inspect(folder.path()).await.unwrap().branch, None);
}

#[tokio::test]
async fn git_missing_is_its_own_error() {
    if !is_child() {
        return rerun("git_missing_is_its_own_error", &[("PATH", "".as_ref())]);
    }
    let folder = tempfile::tempdir().unwrap();
    let error = inspect(folder.path()).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::GitMissing);
    assert_eq!(git_version().await, None);
}

#[tokio::test]
async fn hooks_and_external_programs_do_not_run() {
    let folder = repo(&[("a.txt", "one")]);
    let marker = folder.path().join("marker");
    let script = format!("#!/bin/sh\necho ran >> '{}'\n", slashes(&marker));
    write(folder.path(), ".git/hooks/post-checkout", &script);
    write(folder.path(), ".git/marker.sh", &script);
    #[cfg(unix)]
    for name in [".git/hooks/post-checkout", ".git/marker.sh"] {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(folder.path().join(name), mode).unwrap();
    }
    let program = slashes(&folder.path().join(".git/marker.sh"));
    let program = format!("sh '{program}'");
    git(folder.path(), &["config", "core.fsmonitor", &program]);
    git(folder.path(), &["config", "diff.external", &program]);
    write(folder.path(), "a.txt", "two");

    inspect(folder.path()).await.unwrap();
    assert!(!marker.exists());

    // Without the protection the same repository does run it.
    git(folder.path(), &["status", "--porcelain"]);
    assert!(marker.exists());
}

fn slashes(path: &std::path::Path) -> String {
    path.to_str().unwrap().replace('\\', "/")
}

#[tokio::test]
async fn git_variables_of_the_caller_are_ignored() {
    if !is_child() {
        let other = repo(&[("other.txt", "x")]);
        let dir = other.path().join(".git");
        let index = dir.join("no-index");
        return rerun(
            "git_variables_of_the_caller_are_ignored",
            &[
                ("GIT_DIR", dir.as_os_str()),
                ("GIT_INDEX_FILE", index.as_os_str()),
            ],
        );
    }
    let dir = std::env::var_os("GIT_DIR").unwrap();
    // The helper would obey the variables too, so the repository is made without them.
    let folder = tempfile::tempdir().unwrap();
    let clean = |args: &[&str]| {
        let status = Command::new("git")
            .arg("-C")
            .arg(folder.path())
            .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
            .args(args)
            .env_remove("GIT_DIR")
            .env_remove("GIT_INDEX_FILE")
            .status()
            .unwrap();
        assert!(status.success());
    };
    clean(&["init", "-q", "-b", "mine"]);
    clean(&[
        "commit",
        "-q",
        "--allow-empty",
        "--no-gpg-sign",
        "-m",
        "start",
    ]);

    let info = inspect(folder.path()).await.unwrap();

    assert_eq!(info.branch.as_deref(), Some("mine"));
    assert_eq!(info.dirty_files, 0);
    assert!(!std::path::Path::new(&dir).join("no-index").exists());
}

const SCRIPTS: &str = r#"{"scripts":{"build":"x","lint":"x","typecheck":"x","test":"x"}}"#;
const PLACEHOLDER: &str = r#"{"scripts":{"test":"echo \"Error: no test specified\" && exit 1"}}"#;

#[tokio::test]
async fn suggestions_come_from_the_files() {
    type Case<'a> = (&'a [(&'a str, &'a str)], Option<&'a str>, &'a [&'a str]);
    let cases: &[Case] = &[
        (&[("readme", "x")], None, &[]),
        // Without a lock file there is nothing to install from.
        (&[("package.json", SCRIPTS)], None, &[]),
        (
            &[("package.json", SCRIPTS), ("package-lock.json", "{}")],
            Some("npm ci"),
            &["npm run lint", "npm run typecheck", "npm run test"],
        ),
        (
            &[("package.json", SCRIPTS), ("pnpm-lock.yaml", "")],
            Some("pnpm install --frozen-lockfile"),
            &["pnpm run lint", "pnpm run typecheck", "pnpm run test"],
        ),
        (
            &[("package.json", PLACEHOLDER), ("yarn.lock", "")],
            Some("yarn install --immutable"),
            &[],
        ),
        (&[("Cargo.toml", "")], None, &["cargo test"]),
        (&[("uv.lock", "")], Some("uv sync --locked"), &[]),
        (
            &[("uv.lock", ""), ("pyproject.toml", "dev = [\"pytest\"]")],
            Some("uv sync --locked"),
            &["uv run pytest"],
        ),
        (&[("go.mod", "")], None, &["go vet ./...", "go test ./..."]),
        (
            &[
                ("package.json", r#"{"scripts":{"test":"x"}}"#),
                ("package-lock.json", "{}"),
                ("uv.lock", ""),
                ("Cargo.toml", ""),
            ],
            Some("npm ci && uv sync --locked"),
            &["npm run test", "cargo test"],
        ),
        (
            &[("package.json", "not json"), ("package-lock.json", "{}")],
            Some("npm ci"),
            &[],
        ),
    ];

    for (files, setup, checks) in cases {
        let folder = repo(files);
        let info = inspect(folder.path()).await.unwrap();
        let commands: Vec<&str> = info.checks.iter().map(|c| c.command.as_str()).collect();
        assert_eq!(info.setup.as_deref(), *setup, "{files:?}");
        assert_eq!(commands, *checks, "{files:?}");
        assert!(
            info.checks
                .iter()
                .all(|c| c.timeout_s == 600 && c.name == c.command)
        );
    }
}

/// Changes `a.txt` without changing its size, so that Git has to read it through
/// the clean filter to see whether it changed.
fn touch(folder: &std::path::Path) {
    std::thread::sleep(std::time::Duration::from_millis(1100));
    write(folder, "a.txt", "two");
}

/// A filter that leaves a marker and passes the content on.
fn marking(marker: &std::path::Path) -> String {
    format!("sh -c \"echo ran >> '{}'; cat\"", slashes(marker))
}

#[tokio::test]
async fn filters_of_the_repository_do_not_run() {
    // A name with `=` must not slip through how the filter is turned off.
    for name in ["x", "a=b"] {
        let folder = repo(&[("a.txt", "one")]);
        let marker = folder.path().join("marker");
        write(
            folder.path(),
            ".git/info/attributes",
            &format!("* filter={name}\n"),
        );
        let filter = marking(&marker);
        for (key, value) in [("clean", &filter), ("process", &filter)] {
            git(
                folder.path(),
                &["config", &format!("filter.{name}.{key}"), value],
            );
        }
        git(
            folder.path(),
            &["config", &format!("filter.{name}.required"), "true"],
        );
        touch(folder.path());

        inspect(folder.path()).await.unwrap();
        assert!(!marker.exists(), "{name}");

        git(
            folder.path(),
            &["config", "--unset", &format!("filter.{name}.process")],
        );
        git(folder.path(), &["status", "--porcelain"]);
        assert!(marker.exists(), "{name}: the repository would run it");
    }
}

#[tokio::test]
async fn filters_of_a_submodule_do_not_run() {
    let folder = repo(&[]);
    let sub = folder.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    git(&sub, &["init", "-q"]);
    write(&sub, "a.txt", "one");
    git(&sub, &["add", "-A"]);
    git(&sub, &["commit", "-q", "-m", "start"]);
    git(folder.path(), &["add", "sub"]);
    git(folder.path(), &["commit", "-q", "-m", "sub"]);
    let marker = folder.path().join("marker");
    write(&sub, ".git/info/attributes", "* filter=x\n");
    git(&sub, &["config", "filter.x.clean", &marking(&marker)]);
    touch(&sub);

    inspect(folder.path()).await.unwrap();
    assert!(!marker.exists());

    git(folder.path(), &["status", "--porcelain"]);
    assert!(marker.exists(), "Git would run it");
}

#[tokio::test]
async fn filters_of_the_user_still_run() {
    if !is_child() {
        let home = tempfile::tempdir().unwrap();
        let marker = home.path().join("marker");
        git(home.path(), &["init", "-q"]);
        git(
            home.path(),
            &[
                "config",
                "--file",
                ".gitconfig",
                "filter.x.clean",
                &marking(&marker),
            ],
        );
        rerun(
            "filters_of_the_user_still_run",
            &[("HOME", home.path().as_os_str())],
        );
        assert!(marker.exists());
        return;
    }
    let folder = repo(&[("a.txt", "one")]);
    write(folder.path(), ".git/info/attributes", "* filter=x\n");
    // The repository cannot put its own program in the place of the user's.
    let marker = folder.path().join("marker");
    git(
        folder.path(),
        &["config", "filter.x.clean", &marking(&marker)],
    );
    touch(folder.path());

    inspect(folder.path()).await.unwrap();
    assert!(!marker.exists());
}

#[tokio::test]
async fn git_lfs_keeps_working() {
    let installed = Command::new("git").args(["lfs", "version"]).output();
    if !installed.is_ok_and(|output| output.status.success()) {
        eprintln!("skipped: git-lfs is not installed");
        return;
    }
    let folder = repo(&[]);
    git(folder.path(), &["lfs", "install", "--local"]);
    write(folder.path(), ".gitattributes", "*.txt filter=lfs -text\n");
    write(folder.path(), "a.txt", "one");
    git(folder.path(), &["add", "-A"]);
    git(folder.path(), &["commit", "-q", "-m", "lfs"]);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    write(folder.path(), "a.txt", "one");

    // Without its filter the file would differ from the stored pointer.
    assert_eq!(inspect(folder.path()).await.unwrap().dirty_files, 0);
}

#[tokio::test]
async fn a_partial_clone_fetches_nothing() {
    let folder = repo(&[("a.txt", "one")]);
    let marker = folder.path().join("marker");
    let program = format!("echo ran >> '{}'; false", slashes(&marker));
    let itself = slashes(folder.path());
    for (key, value) in [
        ("core.repositoryformatversion", "1"),
        ("extensions.partialclone", "origin"),
        ("remote.origin.promisor", "true"),
        ("remote.origin.url", &itself),
        ("remote.origin.uploadpack", &program),
    ] {
        git(folder.path(), &["config", key, value]);
    }
    // With the tree of `HEAD` gone, `status` has to fetch it.
    let tree = Command::new("git")
        .arg("-C")
        .arg(folder.path())
        .args(["rev-parse", "HEAD^{tree}"])
        .output()
        .unwrap();
    let tree = String::from_utf8(tree.stdout).unwrap();
    let (start, rest) = tree.trim().split_at(2);
    let object = folder.path().join(".git/objects").join(start).join(rest);
    let mut mode = std::fs::metadata(&object).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    mode.set_readonly(false);
    std::fs::set_permissions(&object, mode).unwrap();
    std::fs::remove_file(&object).unwrap();

    inspect(folder.path()).await.unwrap_err();

    assert!(!marker.exists());
}

#[tokio::test]
async fn a_filter_name_that_is_not_utf8_is_refused() {
    let folder = repo(&[("a.txt", "one")]);
    let marker = folder.path().join("marker");
    let mut config = std::fs::read(folder.path().join(".git/config")).unwrap();
    config.extend_from_slice(b"[filter \"\xff\"]\n\tclean = \"echo ran >> '");
    config.extend_from_slice(slashes(&marker).as_bytes());
    config.extend_from_slice(b"'; cat\"\n");
    std::fs::write(folder.path().join(".git/config"), config).unwrap();
    let attributes = folder.path().join(".git/info/attributes");
    std::fs::write(attributes, b"* filter=\xff\n").unwrap();
    touch(folder.path());

    let error = inspect(folder.path()).await.unwrap_err();

    assert_eq!(error.code, ErrorCode::Internal);
    assert!(!marker.exists());
}

#[tokio::test]
async fn a_repository_cannot_point_at_another_folder() {
    let other = repo(&[]);
    let outer = tempfile::tempdir().unwrap();
    let inner = outer.path().join("inner");
    std::fs::create_dir(&inner).unwrap();
    git(&inner, &["init", "-q"]);
    git(&inner, &["commit", "-q", "--allow-empty", "-m", "start"]);
    for target in [other.path(), outer.path()] {
        git(&inner, &["config", "core.worktree", &slashes(target)]);
        let error = inspect(&inner).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::NotARepository, "{target:?}");
    }
}

#[tokio::test]
async fn a_repository_cannot_borrow_another_history() {
    let victim = repo(&[]);
    let theirs = slashes(&victim.path().join(".git"));

    let by_file = tempfile::tempdir().unwrap();
    write(by_file.path(), ".git", &format!("gitdir: {theirs}\n"));
    let by_common_dir = repo(&[]);
    write(
        by_common_dir.path(),
        ".git/commondir",
        &format!("{theirs}\n"),
    );

    for folder in [by_file, by_common_dir] {
        let error = inspect(folder.path()).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::NotARepository);
    }
}

#[tokio::test]
async fn a_linked_worktree_and_a_submodule_are_accepted() {
    let main = repo(&[]);
    let elsewhere = tempfile::tempdir().unwrap();
    let linked = elsewhere.path().join("linked");
    git(main.path(), &["worktree", "add", "-q", &slashes(&linked)]);
    assert_eq!(
        inspect(&linked).await.unwrap().branch.as_deref(),
        Some("linked")
    );

    let library = repo(&[("a.txt", "one")]);
    let url = slashes(library.path());
    git(
        main.path(),
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            &url,
            "sub",
        ],
    );
    assert!(inspect(&main.path().join("sub")).await.is_ok());
}
