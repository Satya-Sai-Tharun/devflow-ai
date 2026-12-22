//! Listing and searching the task's copy.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Instant;

use devflow_engine::tools::search::{list_files, search};
use devflow_engine::tools::{ToolError, Workspace};

fn workspace(files: &[(&str, &str)]) -> (tempfile::TempDir, Workspace) {
    let folder = tempfile::tempdir().unwrap();
    for (name, content) in files {
        let path = folder.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let ws = Workspace {
        root: folder.path().to_path_buf(),
        seen: HashMap::new(),
    };
    (folder, ws)
}

fn listed(ws: &Workspace, path: &str, glob: Option<&str>) -> Vec<String> {
    let out = list_files(ws, path, glob).unwrap().text;
    out.lines().map(str::to_owned).collect()
}

#[test]
fn ignored_files_are_left_out() {
    let (_keep, ws) = workspace(&[
        (".gitignore", "target/\n*.log\n"),
        ("target/a", "hit"),
        ("x.log", "hit"),
        ("sub/.gitignore", "own\n"),
        ("sub/own", "hit"),
        ("sub/kept", "hit"),
        (".git/config", "hit"),
        (".github/ci.yml", "hit"),
    ]);
    let all = [".github/ci.yml", ".gitignore", "sub/.gitignore", "sub/kept"];
    assert_eq!(listed(&ws, ".", None), all);
    // The rules of the folders above apply below them.
    assert_eq!(listed(&ws, "sub", None), ["sub/.gitignore", "sub/kept"]);
    assert_eq!(listed(&ws, "target", None), ["No files."]);
    let found = search(&ws, "hit", None).unwrap().text;
    assert_eq!(found, ".github/ci.yml:1: hit\nsub/kept:1: hit\n");
}

#[test]
fn secret_files_are_left_out() {
    let (_keep, ws) = workspace(&[
        (".env", "hit"),
        ("a/.env.local", "hit"),
        ("key.pem", "hit"),
        ("id_rsa", "hit"),
        (".npmrc", "hit"),
        (".env.example", "hit"),
    ]);
    assert_eq!(listed(&ws, ".", None), [".env.example"]);
    assert_eq!(
        search(&ws, "hit", None).unwrap().text,
        ".env.example:1: hit\n"
    );
    assert!(matches!(
        list_files(&ws, "..", None),
        Err(ToolError::Refused(_))
    ));
}

#[test]
fn results_are_sorted_and_use_forward_slashes() {
    let (_keep, ws) = workspace(&[
        ("b", "x"),
        ("a/z.rs", "x"),
        ("a.txt", "x"),
        ("a/b/c.rs", "x"),
    ]);
    assert_eq!(listed(&ws, ".", None), ["a.txt", "a/b/c.rs", "a/z.rs", "b"]);
    assert_eq!(listed(&ws, "./a", None), ["a/b/c.rs", "a/z.rs"]);
    assert_eq!(listed(&ws, ".", Some("**/*.rs")), ["a/b/c.rs", "a/z.rs"]);
    // Without a slash a pattern is about the name, wherever the file is.
    assert_eq!(listed(&ws, ".", Some("*.rs")), ["a/b/c.rs", "a/z.rs"]);
    assert_eq!(listed(&ws, ".", Some("a/*.rs")), ["a/z.rs"]);
    let found = search(&ws, "x", Some("*.txt")).unwrap().text;
    assert_eq!(found, "a.txt:1: x\n");
}

#[test]
fn results_are_limited_and_say_so() {
    let names: Vec<String> = (0..1001).map(|n| format!("f{n:04}")).collect();
    let many: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "")).collect();
    let (_keep, ws) = workspace(&many);
    let files = listed(&ws, ".", None);
    assert_eq!(files.len(), 1001);
    assert_eq!(files[999], "f0999");
    assert!(files[1000].contains("1 more"), "{}", files[1000]);

    let lines = "hit\n".repeat(201);
    let long = format!("start{}", "é".repeat(400));
    let (_keep, ws) = workspace(&[("a", &lines), ("b", &long)]);
    let found = search(&ws, "hit", None).unwrap().text;
    assert_eq!(found.lines().count(), 201);
    assert!(
        found.ends_with("[Stopped at 200 matches. Narrow the search.]\n"),
        "{found}"
    );
    let line = search(&ws, "start", None).unwrap().text;
    assert_eq!(
        line.trim_end().chars().count(),
        "b:1: ".len() + 300 + "…".chars().count()
    );
}

#[test]
fn a_bad_pattern_is_invalid_with_the_reason() {
    let (_keep, ws) = workspace(&[]);
    let error = search(&ws, "(", None).unwrap_err();
    assert!(
        matches!(&error, ToolError::Invalid(m) if m.contains("unclosed")),
        "{error:?}"
    );
    assert!(matches!(
        search(&ws, "a", Some("[")),
        Err(ToolError::Invalid(_))
    ));
    assert!(matches!(
        list_files(&ws, ".", Some("[")),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn a_costly_pattern_ends_in_time() {
    let line = format!("{}!", "a".repeat(1_000_000));
    let (_keep, ws) = workspace(&[("a", &line)]);
    let start = Instant::now();
    assert_eq!(search(&ws, "(a+)+$", None).unwrap().text, "No matches.");
    assert!(start.elapsed().as_secs() < 20);
}

#[test]
fn links_are_not_followed() {
    let (outside, _) = workspace(&[("secret.txt", "hit")]);
    let (folder, ws) = workspace(&[("real/a", "hit")]);
    link_dir(outside.path(), &folder.path().join("out"));
    link_dir(&folder.path().join("real"), &folder.path().join("in"));
    assert_eq!(listed(&ws, ".", None), ["real/a"]);
    assert_eq!(search(&ws, "hit", None).unwrap().text, "real/a:1: hit\n");
}

fn link_dir(target: &Path, at: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, at).unwrap();
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([at, target])
            .output()
            .unwrap()
            .status
            .success()
    );
}

/// `cargo test -p devflow-engine --release --test search -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn search_in_this_repository() {
    let ws = Workspace {
        root: Path::new(env!("CARGO_MANIFEST_DIR")).join(".."),
        seen: HashMap::new(),
    };
    for _ in 0..5 {
        let start = Instant::now();
        let found = search(&ws, "no line holds thi[s]", None).unwrap();
        println!("{} ms, {}", start.elapsed().as_millis(), found.text);
    }
}
