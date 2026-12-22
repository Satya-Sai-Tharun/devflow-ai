//! The path guard, the file tools and reading the model's arguments.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use devflow_engine::tools::files::{delete_file, edit_file, read_file, write_file};
use devflow_engine::tools::{ToolCall, ToolError, Workspace, parse, specs};
use serde_json::{Value, json};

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

fn text(folder: &Path, name: &str) -> String {
    fs::read_to_string(folder.join(name)).unwrap()
}

/// The guard is private; reading goes through it.
fn refused(ws: &mut Workspace, path: &str) -> bool {
    matches!(read_file(ws, path, None, None), Err(ToolError::Refused(_)))
}

#[test]
fn refused_paths() {
    let (_keep, mut ws) = workspace(&[]);
    let mut paths = vec![
        "/etc/passwd",
        "C:\\x",
        "C:x",
        "\\\\server\\x",
        "../x",
        "a/../../x",
        "",
        "a\0b",
        ".git/config",
        ".GIT/config",
        "a/.git/hooks/x",
        ".git",
        ".env",
        "sub/.env.local",
        ".ENV",
        "id_rsa",
        "id_ed25519.pub",
        "key.pem",
        "a.key",
        "a.p12",
        "a.PFX",
        ".npmrc",
        ".pypirc",
        ".netrc",
    ];
    if cfg!(windows) {
        paths.extend([
            "NUL",
            "con.txt",
            "a/COM1",
            "a.txt:stream",
            ".env.",
            ".git ",
            "git~1/config",
            "a./b",
        ]);
    }
    for path in paths {
        assert!(refused(&mut ws, path), "{path:?}");
        assert!(
            matches!(write_file(&mut ws, path, "x"), Err(ToolError::Refused(_))),
            "{path:?}"
        );
    }
}

#[test]
fn allowed_paths() {
    let (folder, mut ws) = workspace(&[]);
    for (given, at) in [
        ("src/a.rs", "src/a.rs"),
        ("./b", "b"),
        ("a/../c", "c"),
        (".env.example", ".env.example"),
        (".env.sample", ".env.sample"),
        (".env.template", ".env.template"),
        (".github/x.yml", ".github/x.yml"),
        ("ünï/ファイル.txt", "ünï/ファイル.txt"),
    ] {
        write_file(&mut ws, given, given).unwrap();
        assert_eq!(text(folder.path(), at), given);
    }
}

/// A link to a folder, or `false` where this system needs a permission for links.
fn link_dir(target: &Path, at: &Path) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, at).is_ok();
    #[cfg(windows)]
    return std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([at, target])
        .output()
        .unwrap()
        .status
        .success();
}

fn link_file(target: &Path, at: &Path) -> bool {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, at).is_ok();
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file(target, at).is_ok();
}

#[test]
fn a_symlink_out_of_the_tree_is_refused() {
    let (outside, _) = workspace(&[("secret.txt", "secret")]);
    let (folder, mut ws) = workspace(&[("real/a.txt", "inside"), (".env", "K=1"), (".git/c", "x")]);
    let at = |name: &str| folder.path().join(name);

    assert!(link_dir(outside.path(), &at("dir")));
    assert!(link_dir(&at("dir"), &at("chain")));
    assert!(link_dir(&at("real"), &at("inner")));
    assert!(link_dir(&at(".git"), &at("innocent")));
    for path in [
        "dir/secret.txt",
        "chain/secret.txt",
        "dir/new.txt",
        "chain/a/b.txt",
        "innocent/c",
    ] {
        assert!(refused(&mut ws, path), "{path}");
        assert!(write_file(&mut ws, path, "x").is_err(), "{path}");
        assert!(delete_file(&mut ws, path).is_err(), "{path}");
    }
    assert_eq!(text(outside.path(), "secret.txt"), "secret");
    assert!(!outside.path().join("new.txt").exists());
    assert!(read_file(&mut ws, "inner/a.txt", None, None).is_ok());

    if link_file(&outside.path().join("secret.txt"), &at("file")) {
        assert!(refused(&mut ws, "file"));
        link_file(&at(".env"), &at("notes"));
        assert!(refused(&mut ws, "notes"));
        link_file(&outside.path().join("gone"), &at("dangling"));
        assert!(write_file(&mut ws, "dangling", "x").is_err());
        assert!(!outside.path().join("gone").exists());
    } else {
        eprintln!("skipped: links to files need a permission here");
    }
}

#[test]
fn edit_needs_exactly_one_match() {
    let (folder, mut ws) = workspace(&[("a", "x x\n")]);
    read_file(&mut ws, "a", None, None).unwrap();
    for (old, count) in [("y", "0"), ("x", "2")] {
        let error = edit_file(&mut ws, "a", old, "z").unwrap_err();
        assert!(
            matches!(&error, ToolError::Failed(m) if m.contains(count)),
            "{error:?}"
        );
    }
    assert!(matches!(
        edit_file(&mut ws, "a", "", "z"),
        Err(ToolError::Invalid(_))
    ));
    assert_eq!(text(folder.path(), "a"), "x x\n");

    edit_file(&mut ws, "a", "x x", "z").unwrap();
    // What the agent wrote itself counts as read.
    edit_file(&mut ws, "./a", "z", "w").unwrap();
    assert_eq!(text(folder.path(), "a"), "w\n");
}

#[test]
fn edit_needs_a_read_first() {
    let (folder, mut ws) = workspace(&[("a", "x")]);
    assert!(edit_file(&mut ws, "a", "x", "y").is_err());
    assert!(write_file(&mut ws, "a", "y").is_err());
    assert_eq!(text(folder.path(), "a"), "x");
}

#[test]
fn edit_after_an_outside_change_is_refused() {
    let (folder, mut ws) = workspace(&[("a", "x")]);
    read_file(&mut ws, "a", None, None).unwrap();
    fs::write(folder.path().join("a"), "x!").unwrap();
    assert!(edit_file(&mut ws, "a", "x", "y").is_err());
    assert!(write_file(&mut ws, "a", "y").is_err());
    assert_eq!(text(folder.path(), "a"), "x!");
}

#[test]
fn line_endings_and_bom_are_kept() {
    let (folder, mut ws) = workspace(&[("a", "\u{feff}one\r\ntwo\r\n")]);
    let read = read_file(&mut ws, "a", None, None).unwrap();
    assert_eq!(read.text, "1\tone\n2\ttwo\n");

    edit_file(&mut ws, "a", "one\ntwo", "1\n2\n3").unwrap();
    assert_eq!(text(folder.path(), "a"), "\u{feff}1\r\n2\r\n3\r\n");
    edit_file(&mut ws, "a", "2", "b\nc").unwrap();
    assert_eq!(text(folder.path(), "a"), "\u{feff}1\r\nb\r\nc\r\n3\r\n");
    write_file(&mut ws, "a", "new\nfile\n").unwrap();
    assert_eq!(text(folder.path(), "a"), "\u{feff}new\r\nfile\r\n");
}

#[test]
fn read_numbers_lines_and_says_what_is_left() {
    let lines: String = (1..=2500).map(|n| format!("l{n}\n")).collect();
    let (_keep, mut ws) = workspace(&[("a", &lines)]);
    let all = read_file(&mut ws, "a", None, None).unwrap().text;
    assert!(all.starts_with("1\tl1\n"));
    assert!(all.contains("2000\tl2000\n") && !all.contains("\tl2001"));
    assert!(
        all.contains("500 more lines") && all.contains("start_line=2001"),
        "{all}"
    );
    let part = read_file(&mut ws, "a", Some(2400), Some(2)).unwrap().text;
    assert!(part.starts_with("2400\tl2400\n2401\tl2401\n"), "{part}");
    assert!(part.contains("99 more lines"), "{part}");
}

#[test]
fn binary_and_large_files_are_refused() {
    let large = "a".repeat((1 << 20) + 1);
    let (folder, mut ws) = workspace(&[("large", &large), ("zero", "a\0b"), ("dir/x", "")]);
    fs::write(folder.path().join("latin"), [0xff, 0xfe, 0x41]).unwrap();
    for path in ["large", "zero", "latin", "dir", "missing"] {
        assert!(
            matches!(
                read_file(&mut ws, path, None, None),
                Err(ToolError::Failed(_))
            ),
            "{path}"
        );
    }
    assert!(write_file(&mut ws, "new", &large).is_err());
    assert!(!folder.path().join("new").exists());
}

#[test]
fn a_file_is_deleted() {
    let (folder, mut ws) = workspace(&[("a", "x"), ("dir/b", "x")]);
    delete_file(&mut ws, "a").unwrap();
    assert!(!folder.path().join("a").exists());
    assert!(delete_file(&mut ws, "a").is_err());
    assert!(delete_file(&mut ws, "dir").is_err());
    assert!(folder.path().join("dir/b").exists());
}

#[test]
fn a_failed_write_keeps_the_old_file() {
    let (folder, mut ws) = workspace(&[("dir/a", "old")]);
    read_file(&mut ws, "dir/a", None, None).unwrap();
    // What stops a replacement differs: the folder on Unix, the file on Windows.
    let locked = folder
        .path()
        .join(if cfg!(windows) { "dir/a" } else { "dir" });
    let before = fs::metadata(&locked).unwrap().permissions();
    let mut readonly = before.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&locked, readonly).unwrap();

    let result = write_file(&mut ws, "dir/a", "new");

    fs::set_permissions(&locked, before).unwrap();
    assert!(matches!(result, Err(ToolError::Failed(_))), "{result:?}");
    assert_eq!(text(folder.path(), "dir/a"), "old");
    assert_eq!(fs::read_dir(folder.path().join("dir")).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn the_permission_bits_are_kept() {
    use std::os::unix::fs::PermissionsExt;
    let (folder, mut ws) = workspace(&[("run.sh", "a")]);
    let path = folder.path().join("run.sh");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
    read_file(&mut ws, "run.sh", None, None).unwrap();
    write_file(&mut ws, "run.sh", "b").unwrap();
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o750
    );
}

#[test]
fn unknown_tools_and_arguments_are_invalid() {
    let good: [(&str, Value); 9] = [
        ("list_files", json!({"path": "."})),
        ("read_file", json!({"path": "a"})),
        ("search", json!({"pattern": "a"})),
        (
            "edit_file",
            json!({"path": "a", "old_text": "b", "new_text": "c"}),
        ),
        ("write_file", json!({"path": "a", "content": "b"})),
        ("delete_file", json!({"path": "a"})),
        ("run_command", json!({"command": "a"})),
        (
            "update_plan",
            json!({"steps": [{"text": "a", "status": "done"}]}),
        ),
        ("finish", json!({"summary": "a"})),
    ];
    let invalid =
        |name: &str, input: &Value| matches!(parse(name, input), Err(ToolError::Invalid(_)));
    let names: Vec<String> = specs().into_iter().map(|s| s.name).collect();
    assert_eq!(names, good.iter().map(|(n, _)| *n).collect::<Vec<_>>());

    assert!(invalid("rm", &json!({})));
    for ((name, input), spec) in good.iter().zip(specs()) {
        parse(name, input).unwrap();
        let fields = input.as_object().unwrap();
        for field in fields.keys() {
            let mut missing = fields.clone();
            missing.remove(field);
            assert!(
                invalid(name, &Value::Object(missing)),
                "{name} without {field}"
            );
            let mut wrong = fields.clone();
            wrong.insert(field.clone(), json!(true));
            assert!(
                invalid(name, &Value::Object(wrong)),
                "{name} with a wrong {field}"
            );
        }
        let mut extra = fields.clone();
        extra.insert("surprise".into(), json!(1));
        assert!(invalid(name, &Value::Object(extra)), "{name} with more");
        assert!(invalid(name, &json!(["a", "b", "c"])), "{name} with a list");

        assert!(!spec.description.is_empty());
        assert_eq!(
            spec.input_schema["additionalProperties"],
            json!(false),
            "{name}"
        );
        for field in fields.keys() {
            assert!(
                spec.input_schema["properties"][field].is_object(),
                "{name} {field}"
            );
        }
    }
    assert_eq!(
        parse(
            "read_file",
            &json!({"path": "a", "start_line": 2, "line_count": 3})
        )
        .unwrap(),
        ToolCall::ReadFile {
            path: "a".into(),
            start_line: Some(2),
            line_count: Some(3)
        }
    );
}

#[test]
fn a_very_long_path_is_refused_at_once() {
    let (folder, mut ws) = workspace(&[]);
    let started = std::time::Instant::now();
    for path in [
        "a/".repeat(100) + "f",
        "a/".repeat(100_000) + "f",
        "x".repeat(5000),
    ] {
        assert!(refused(&mut ws, &path));
        assert!(write_file(&mut ws, &path, "x").is_err());
    }
    assert!(started.elapsed().as_secs() < 5);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[test]
fn a_read_that_showed_nothing_does_not_count() {
    let (folder, mut ws) = workspace(&[("a", "one\ntwo\n"), ("empty", "")]);
    for (start, count) in [(None, Some(0)), (Some(u32::MAX), None)] {
        read_file(&mut ws, "a", start, count).unwrap();
        assert!(write_file(&mut ws, "a", "x").is_err());
    }
    assert_eq!(text(folder.path(), "a"), "one\ntwo\n");
    read_file(&mut ws, "empty", None, None).unwrap();
    write_file(&mut ws, "empty", "x").unwrap();
}

#[test]
fn overlapping_matches_are_more_than_one() {
    let (folder, mut ws) = workspace(&[("a", "a {\n}\n}\n}\n")]);
    read_file(&mut ws, "a", None, None).unwrap();
    assert!(edit_file(&mut ws, "a", "}\n}\n", "}\n// x\n}\n").is_err());
    assert_eq!(text(folder.path(), "a"), "a {\n}\n}\n}\n");
}

#[test]
fn mixed_line_endings_are_left_as_they_are() {
    let mixed = "a\nb\nc\r\nd\n";
    let (folder, mut ws) = workspace(&[("a", mixed), ("b", "x\ny\nq\r\nx\r\ny\r\n")]);
    read_file(&mut ws, "a", None, None).unwrap();
    write_file(&mut ws, "a", mixed).unwrap();
    assert_eq!(text(folder.path(), "a"), mixed);
    edit_file(&mut ws, "a", "c\nd", "C\nD").unwrap();
    assert_eq!(text(folder.path(), "a"), "a\nb\nC\r\nD\n");

    // The same text once with each ending is two matches.
    read_file(&mut ws, "b", None, None).unwrap();
    assert!(edit_file(&mut ws, "b", "x\ny", "z").is_err());
}

#[test]
fn errors_about_arguments_stay_short() {
    let long = "A".repeat(100_000);
    for (name, input) in [
        ("read_file", json!({"path": "a", "start_line": long})),
        (long.as_str(), json!({})),
    ] {
        let Err(ToolError::Invalid(message)) = parse(name, &input) else {
            panic!("accepted");
        };
        assert!(message.len() < 400, "{}", message.len());
    }
    let step = json!({"steps": [{"text": "a", "status": "b", "more": 1}]});
    assert!(parse("update_plan", &step).is_err());
}
