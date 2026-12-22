//! What a task changed in its copy, and bringing it to the user's folder. Only
//! `apply` writes there, and it commits nothing (docs/SECURITY.md, S1).

use std::collections::{BTreeSet, HashMap};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::git::Git;
use super::worktree::Worktree;
use crate::error::{Error, ErrorCode};

/// The most of one file's diff that is returned.
const MOST_DIFF: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    /// Where a renamed file was.
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    pub insertions: u32,
    pub deletions: u32,
    pub binary: bool,
    /// A test, or what decides how tests run: worth a look when checks pass.
    pub is_test: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct FileDiff {
    pub path: String,
    /// A unified diff of this file.
    pub text: String,
    pub truncated: bool,
}

/// Commits what is not ignored, as DevFlow. `None` when there was nothing new.
pub async fn commit_all(tree: &Worktree, message: &str) -> Result<Option<String>, Error> {
    let git = Git::new(&tree.path)?;
    add_all(&git, &tree.path).await?;
    match git.text(&["diff", "--cached", "--quiet"]).await {
        Ok(_) => return Ok(None),
        Err(e) if e.code == Some(1) => {}
        Err(e) => return Err(e.into()),
    }
    git.text(&["commit", "-q", "--no-verify", "-m", message])
        .await?;
    Ok(Some(line(git.text(&["rev-parse", "HEAD"]).await?)))
}

/// The commit the copy is on.
pub async fn head(tree: &Worktree) -> Result<String, Error> {
    let git = Git::new(&tree.path)?;
    Ok(line(git.text(&["rev-parse", "HEAD"]).await?))
}

/// The id of everything in the copy that is not ignored, committed or not. The
/// same content has the same id.
pub async fn tree_id(tree: &Worktree) -> Result<String, Error> {
    let mut git = Git::new(&tree.path)?;
    git.use_own_index();
    // Every file is read again: the dates in a copied index could hide a change.
    git.text(&["read-tree", "HEAD"]).await?;
    add_all(&git, &tree.path).await?;
    Ok(line(git.text(&["write-tree"]).await?))
}

async fn add_all(git: &Git, root: &Path) -> Result<(), Error> {
    // Windows and macOS would otherwise not see a name that changed only its case.
    git.text(&["-c", "core.ignorecase=false", "add", "-A"])
        .await?;
    // There the old name still opens the file, so Git keeps it beside the new one.
    let listed = git.text(&["ls-files", "-z"]).await?;
    let mut by_case: HashMap<String, Vec<String>> = HashMap::new();
    for name in fields(&listed) {
        by_case.entry(name.to_lowercase()).or_default().push(name);
    }
    let gone: Vec<String> = by_case
        .into_values()
        .filter(|names| names.len() > 1)
        .flatten()
        .filter(|name| !spelled_so(root, name))
        .collect();
    if !gone.is_empty() {
        let mut args = vec!["update-index", "--force-remove", "--"];
        args.extend(gone.iter().map(String::as_str));
        git.text(&args).await?;
    }
    Ok(())
}

/// Whether the folder has `name` written with these capitals.
fn spelled_so(root: &Path, name: &str) -> bool {
    let mut folder = root.to_owned();
    name.split('/').all(|part| {
        let found = fs::read_dir(&folder)
            .is_ok_and(|mut entries| entries.any(|e| e.is_ok_and(|e| e.file_name() == part)));
        folder.push(part);
        found
    })
}

pub async fn summary(tree: &Worktree) -> Result<Vec<FileChange>, Error> {
    let now = tree_id(tree).await?;
    changes(&Git::new(&tree.path)?, &tree.base_commit, &now).await
}

pub async fn file_diff(tree: &Worktree, path: &str) -> Result<FileDiff, Error> {
    let now = tree_id(tree).await?;
    let git = Git::new(&tree.path)?;
    // Only a changed file, so that no pattern and no other path gets through.
    let change = changes(&git, &tree.base_commit, &now)
        .await?
        .into_iter()
        .find(|c| c.path == path)
        .ok_or_else(|| error(ErrorCode::NotFound, "That file was not changed.".into()))?;
    let names: Vec<String> = [change.old_path, Some(change.path)]
        .into_iter()
        .flatten()
        .map(|name| format!(":(literal){name}"))
        .collect();
    let mut args = vec!["diff-tree", "-r", "-p", "-M", "--no-color"];
    args.extend(["--src-prefix=a/", "--dst-prefix=b/"]);
    args.extend([tree.base_commit.as_str(), &now, "--"]);
    args.extend(names.iter().map(String::as_str));
    // Into a file, and only the start of it read: a diff can be of any size.
    let file = to_file(&git, "diff", &args).await?;
    let mut read = Vec::new();
    fs::File::open(file)
        .and_then(|f| f.take(MOST_DIFF as u64 + 1).read_to_end(&mut read))
        .map_err(|_| Error::internal("The diff could not be read."))?;
    let mut text = String::from_utf8_lossy(&read).into_owned();
    let truncated = text.len() > MOST_DIFF;
    if truncated {
        text.truncate(text.floor_char_boundary(MOST_DIFF));
    }
    Ok(FileDiff {
        path: path.into(),
        text,
        truncated,
    })
}

/// Runs a Git command that prints into a file, and names the file.
async fn to_file(git: &Git, name: &str, args: &[&str]) -> Result<PathBuf, Error> {
    let file = git.scratch(name);
    let mut output = OsString::from("--output=");
    output.push(&file);
    let mut args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    // Before the names, which `--` ends the options for.
    args.insert(1, &output);
    git.run(&args).await?;
    Ok(file)
}

/// Writes the change into the user's folder as uncommitted edits, all of it or
/// nothing. Once started it finishes, also when the caller stops waiting.
pub async fn apply(project: &Path, tree: &Worktree) -> Result<(), Error> {
    let (project, tree) = (project.to_owned(), tree.clone());
    tokio::spawn(async move { write_change(&project, &tree).await })
        .await
        .map_err(|_| Error::internal("Applying the change failed."))?
}

async fn write_change(project: &Path, tree: &Worktree) -> Result<(), Error> {
    let now = tree_id(tree).await?;
    let base = tree.base_commit.as_str();
    let inside = Git::new(&tree.path)?;
    let touched = touched(&inside, base, &now).await?;
    if touched.is_empty() {
        return Ok(());
    }
    let git = Git::new(project)?;
    // Held until this returns. Two applies at once would restore over each other.
    let _lock = lock(&git, project).await?;
    refuse_local_work(&git, &touched).await?;
    refuse_links(project, &touched)?;

    // `diff-tree`, not `diff`: settings such as `diff.context` do not reach it.
    let patch = [
        "diff-tree",
        "-r",
        "-p",
        "--binary",
        "--full-index",
        "--no-renames",
        "--no-color",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        base,
        &now,
    ];
    let file = to_file(&inside, "patch", &patch).await?;
    let patch_args = |check: bool| {
        let mut args = vec![OsStr::new("apply"), OsStr::new("--whitespace=nowarn")];
        args.extend(check.then_some(OsStr::new("--check")));
        args.push(file.as_os_str());
        args
    };
    if let Err(e) = git.run(&patch_args(true)).await {
        return Err(Error {
            detail: Some(e.stderr),
            ..error(
                ErrorCode::ApplyConflict,
                "The change does not fit the current code.".into(),
            )
        });
    }

    let backups = Backups::take(project, &touched)?;
    let applied = git.run(&patch_args(false)).await;
    if let Err(failure) = applied {
        let lost = backups.restore();
        let message = if lost.is_empty() {
            backups.delete();
            "The change could not be written. Nothing was changed.".into()
        } else {
            format!(
                "The change could not be written, and these files could not be restored: {}. Copies of the files are kept in {}.",
                lost.join(", "),
                backups.folder.display()
            )
        };
        return Err(Error {
            detail: Some(failure.stderr),
            ..error(ErrorCode::ApplyConflict, message)
        });
    }
    backups.delete();
    Ok(())
}

/// The one apply that may write into the folder, of this program or another.
async fn lock(git: &Git, project: &Path) -> Result<fs::File, Error> {
    let folder = line(git.text(&["rev-parse", "--absolute-git-dir"]).await?);
    let file = fs::File::create(project.join(folder).join("devflow-apply.lock"))
        .map_err(|_| Error::internal("The lock for applying could not be made."))?;
    // Fails at once, so nothing waits.
    file.try_lock().map_err(|_| {
        let message = "Another change is being applied to this folder.".into();
        error(ErrorCode::Conflict, message)
    })?;
    Ok(file)
}

fn error(code: ErrorCode, message: String) -> Error {
    Error {
        code,
        message,
        detail: None,
    }
}

fn line(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

/// The NUL-ended fields of `-z` output.
fn fields(bytes: &[u8]) -> impl Iterator<Item = String> {
    let mut bytes = bytes.split(|b| *b == 0).collect::<Vec<_>>();
    // What follows the last NUL.
    bytes.pop();
    bytes
        .into_iter()
        .map(|field| String::from_utf8_lossy(field).into_owned())
}

async fn changes(git: &Git, base: &str, now: &str) -> Result<Vec<FileChange>, Error> {
    let numbers = git
        .text(&["diff-tree", "-r", "-z", "-M", "--numstat", base, now])
        .await?;
    let mut numbers = fields(&numbers);
    // Per new path: the lines added and removed, `None` for a binary file.
    let mut counts = HashMap::new();
    while let Some(entry) = numbers.next() {
        let mut parts = entry.splitn(3, '\t');
        let added = parts.next().and_then(|n| n.parse::<u32>().ok());
        let removed = parts.next().and_then(|n| n.parse::<u32>().ok());
        let mut path = parts.next().unwrap_or_default().to_owned();
        // A rename has its two names in the next two fields.
        if path.is_empty() {
            numbers.next();
            path = numbers.next().unwrap_or_default();
        }
        counts.insert(path, added.zip(removed));
    }

    let names = git
        .text(&["diff-tree", "-r", "-z", "-M", "--name-status", base, now])
        .await?;
    let mut names = fields(&names);
    let mut changes = Vec::new();
    while let Some(status) = names.next() {
        let kind = match status.as_bytes().first() {
            Some(b'A') => ChangeKind::Added,
            Some(b'D') => ChangeKind::Deleted,
            Some(b'R') => ChangeKind::Renamed,
            _ => ChangeKind::Modified,
        };
        let old_path = (kind == ChangeKind::Renamed)
            .then(|| names.next())
            .flatten();
        let path = names.next().unwrap_or_default();
        let count = counts.get(&path).copied().flatten();
        changes.push(FileChange {
            is_test: is_test(&path) || old_path.as_deref().is_some_and(is_test),
            binary: count.is_none(),
            insertions: count.map_or(0, |c| c.0),
            deletions: count.map_or(0, |c| c.1),
            path,
            old_path,
            kind,
        });
    }
    Ok(changes)
}

fn is_test(path: &str) -> bool {
    let path = path.to_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    path.split('/')
        .any(|part| ["test", "tests", "__tests__", "spec"].contains(&part))
        || [".test.", ".spec.", "_test.", "test_"]
            .iter()
            .any(|mark| name.contains(mark))
        || path.starts_with(".github/workflows/")
        || [
            "jest.config.",
            "vitest.config.",
            "playwright.config.",
            "karma.conf.",
            ".mocharc",
        ]
        .iter()
        .any(|start| name.starts_with(start))
        || [
            ".gitlab-ci.yml",
            "azure-pipelines.yml",
            "conftest.py",
            "pytest.ini",
            "tox.ini",
        ]
        .contains(&name)
}

/// Every path the change writes or removes, and whether it removes it.
async fn touched(git: &Git, base: &str, now: &str) -> Result<HashMap<String, bool>, Error> {
    let raw = git
        .text(&["diff-tree", "-r", "-z", "--raw", "--no-renames", base, now])
        .await?;
    let mut raw = raw.split(|b| *b == 0);
    let mut paths = HashMap::new();
    while let (Some(about), Some(path)) = (raw.next(), raw.next()) {
        // A name read wrongly would be neither checked nor copied.
        let path = std::str::from_utf8(path).map_err(|_| {
            error(
                ErrorCode::ApplyConflict,
                "The change holds a file name that is not UTF-8, which cannot be applied.".into(),
            )
        })?;
        // `:<old mode> <new mode> … <status>`; 160000 is another repository.
        let about = String::from_utf8_lossy(about);
        if about
            .split(' ')
            .take(2)
            .any(|mode| mode.ends_with("160000"))
        {
            return Err(error(
                ErrorCode::ApplyConflict,
                format!("The change holds another repository, which cannot be applied: {path}"),
            ));
        }
        paths.insert(path.to_owned(), about.ends_with('D'));
    }
    Ok(paths)
}

/// Refuses when a folder on the way to a touched file is a link or a file, unless
/// the change removes it: the write could land outside the folder, or nowhere.
fn refuse_links(project: &Path, touched: &HashMap<String, bool>) -> Result<(), Error> {
    for name in touched.keys() {
        for (end, _) in name.match_indices('/') {
            let folder = &name[..end];
            if touched.get(folder) == Some(&true) {
                break;
            }
            // Not following the link, which a junction on Windows also is.
            let found = fs::symlink_metadata(project.join(folder));
            if found.is_ok_and(|found| !found.is_dir()) {
                let message = format!("A folder of the change is a link or a file here: {folder}");
                return Err(error(ErrorCode::ApplyConflict, message));
            }
        }
    }
    Ok(())
}

/// Refuses when a file the change touches has work that is not committed.
async fn refuse_local_work(git: &Git, touched: &HashMap<String, bool>) -> Result<(), Error> {
    let status = git
        .text(&[
            "status",
            "--porcelain",
            "-z",
            "--no-renames",
            "--untracked-files=all",
        ])
        .await?;
    let (mut dirty, mut untracked) = (Vec::new(), Vec::new());
    for entry in fields(&status) {
        let Some((state, path)) = entry.split_at_checked(3) else {
            continue;
        };
        if touched.contains_key(path) {
            let list = if state == "?? " {
                &mut untracked
            } else {
                &mut dirty
            };
            list.push(path.to_owned());
        }
    }
    if !dirty.is_empty() {
        let message = format!(
            "Commit or set aside your changes first: {}",
            dirty.join(", ")
        );
        return Err(error(ErrorCode::ApplyDirty, message));
    }
    if !untracked.is_empty() {
        let message = format!("Files of yours are in the way: {}", untracked.join(", "));
        return Err(error(ErrorCode::ApplyConflict, message));
    }
    Ok(())
}

/// What was at a path before the patch.
enum Was {
    /// Nothing, or a folder.
    NoFile,
    /// A file, and its copy.
    File(PathBuf),
    /// A link, and where it points.
    Link(PathBuf),
}

/// Copies of what a patch is about to touch.
struct Backups {
    project: PathBuf,
    /// Holds the copies. Stays when something could not be put back.
    folder: PathBuf,
    files: Vec<(PathBuf, Was)>,
    /// Folders that were not there, deepest last.
    new_folders: BTreeSet<PathBuf>,
}

impl Backups {
    fn take(project: &Path, touched: &HashMap<String, bool>) -> Result<Self, Error> {
        let failed = || Error::internal("A copy of your files could not be made.");
        let folder = std::env::temp_dir().join(format!("devflow-backup-{}", Uuid::now_v7()));
        // The copies are of the user's files: nobody else may look.
        #[allow(unused_mut)]
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&folder).map_err(|_| failed())?;
        let mut files = Vec::new();
        let mut new_folders = BTreeSet::new();
        for (n, name) in touched.keys().enumerate() {
            let path = project.join(name);
            let was = match fs::symlink_metadata(&path) {
                // Not a file of this folder. Putting the link back brings it.
                _ if behind_link(project, &path) => Was::NoFile,
                Ok(found) if found.is_symlink() => {
                    Was::Link(fs::read_link(&path).map_err(|_| failed())?)
                }
                Ok(found) if found.is_file() => {
                    let copy = folder.join(n.to_string());
                    fs::copy(&path, &copy).map_err(|_| failed())?;
                    Was::File(copy)
                }
                Ok(_) => Was::NoFile,
                Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                    Was::NoFile
                }
                Err(_) => return Err(failed()),
            };
            for (end, _) in name.match_indices('/') {
                let parent = project.join(&name[..end]);
                if !fs::symlink_metadata(&parent).is_ok_and(|found| found.is_dir()) {
                    new_folders.insert(parent);
                }
            }
            files.push((path, was));
        }
        Ok(Self {
            project: project.to_owned(),
            folder,
            files,
            new_folders,
        })
    }

    /// Puts everything back, and names what could not be.
    fn restore(&self) -> Vec<String> {
        let mut lost = Vec::new();
        // Added files and folders first: one could be in the way of what comes back.
        for (path, was) in &self.files {
            // What a link leads to is never removed.
            let added = !behind_link(&self.project, path)
                && fs::symlink_metadata(path).is_ok_and(|found| !found.is_dir());
            if matches!(was, Was::NoFile) && added && remove_entry(path).is_err() {
                lost.push(path.display().to_string());
            }
        }
        for folder in self.new_folders.iter().rev() {
            let real = !behind_link(&self.project, folder)
                && fs::symlink_metadata(folder).is_ok_and(|found| found.is_dir());
            // One that is not empty stays as it is.
            if real {
                let _ = fs::remove_dir(folder);
            }
        }
        for (path, was) in &self.files {
            let done = match was {
                Was::NoFile => Ok(()),
                Was::File(copy) => put_file(copy, path),
                Was::Link(target) => put_link(target, path),
            };
            if done.is_err() {
                lost.push(path.display().to_string());
            }
        }
        lost
    }

    fn delete(&self) {
        // Left to the system's cleaning of temporary files when it fails.
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// Whether a folder between `project` and `path` is a link, which a junction on
/// Windows also is.
fn behind_link(project: &Path, path: &Path) -> bool {
    path.ancestors()
        .skip(1)
        .take_while(|folder| *folder != project)
        .any(|folder| fs::symlink_metadata(folder).is_ok_and(|found| found.is_symlink()))
}

/// Removes a file or a link, never what a link points at.
fn remove_entry(path: &Path) -> std::io::Result<()> {
    // Windows removes a link to a folder as a folder.
    fs::remove_file(path).or_else(|_| fs::remove_dir(path))
}

fn put_file(copy: &Path, path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(found) if found.is_file() => {
            // What was not touched needs nothing, and may refuse to be written.
            let same = found.permissions() == fs::metadata(copy)?.permissions()
                && fs::read(path)? == fs::read(copy)?;
            if same {
                return Ok(());
            }
        }
        // Writing to a link would write where it points.
        Ok(found) if found.is_symlink() => remove_entry(path)?,
        _ => {}
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::copy(copy, path).map(drop)
}

fn put_link(target: &Path, path: &Path) -> std::io::Result<()> {
    if fs::read_link(path).is_ok_and(|now| now == target) {
        return Ok(());
    }
    if fs::symlink_metadata(path).is_ok() {
        remove_entry(path)?;
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, path);
    #[cfg(windows)]
    return if path.parent().is_some_and(|p| p.join(target).is_dir()) {
        std::os::windows::fs::symlink_dir(target, path)
    } else {
        std::os::windows::fs::symlink_file(target, path)
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(project: &Path, names: &[&str]) -> Backups {
        let touched = names.iter().map(|n| (n.to_string(), false)).collect();
        Backups::take(project, &touched).unwrap()
    }

    #[test]
    fn a_file_that_became_a_folder_comes_back() {
        let project = tempfile::tempdir().unwrap();
        let x = project.path().join("x");
        fs::write(&x, "mine").unwrap();
        let backups = take(project.path(), &["x", "x/a/y"]);
        fs::remove_file(&x).unwrap();
        fs::create_dir_all(x.join("a")).unwrap();
        fs::write(x.join("a/y"), "new").unwrap();

        assert_eq!(backups.restore(), Vec::<String>::new());

        assert_eq!(fs::read_to_string(&x).unwrap(), "mine");
        backups.delete();
        assert!(!backups.folder.exists());
    }

    #[test]
    fn restoring_removes_nothing_that_is_behind_a_link() {
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("f"), "outside").unwrap();
        let link = project.path().join("l");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        #[cfg(windows)]
        assert!(
            std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(outside.path())
                .output()
                .unwrap()
                .status
                .success()
        );
        // The change makes `l` a folder; the apply failed before doing so.
        let backups = take(project.path(), &["l", "l/f", "l/a/b"]);

        assert_eq!(backups.restore(), Vec::<String>::new());

        assert_eq!(
            fs::read_to_string(outside.path().join("f")).unwrap(),
            "outside"
        );
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        backups.delete();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_folder_that_became_a_folder_comes_back() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("f"), "outside").unwrap();
        let link = project.path().join("l");
        symlink(outside.path(), &link).unwrap();
        let backups = take(project.path(), &["l", "l/f"]);
        let mode = fs::metadata(&backups.folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "other users can read the copies");
        fs::remove_file(&link).unwrap();
        fs::create_dir(&link).unwrap();
        fs::write(link.join("f"), "new").unwrap();

        assert_eq!(backups.restore(), Vec::<String>::new());

        assert_eq!(fs::read_link(&link).unwrap(), outside.path());
        assert_eq!(
            fs::read_to_string(outside.path().join("f")).unwrap(),
            "outside"
        );
        backups.delete();
    }

    #[cfg(unix)]
    #[test]
    fn restoring_keeps_links_and_modes_and_writes_through_none() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("kept");
        fs::write(&target, "outside").unwrap();
        let [link, file, run] = ["link", "file", "run"].map(|n| project.path().join(n));
        symlink(&target, &link).unwrap();
        fs::write(&file, "mine").unwrap();
        fs::write(&run, "echo").unwrap();
        let backups = take(project.path(), &["link", "file", "run"]);
        fs::remove_file(&link).unwrap();
        fs::write(&link, "new").unwrap();
        fs::remove_file(&file).unwrap();
        symlink(&target, &file).unwrap();
        fs::set_permissions(&run, fs::Permissions::from_mode(0o755)).unwrap();

        assert_eq!(backups.restore(), Vec::<String>::new());

        assert_eq!(fs::read_link(&link).unwrap(), target);
        assert!(fs::symlink_metadata(&file).unwrap().is_file());
        assert_eq!(fs::read_to_string(&file).unwrap(), "mine");
        assert_eq!(fs::read_to_string(&target).unwrap(), "outside");
        assert_eq!(fs::metadata(&run).unwrap().permissions().mode() & 0o111, 0);
        backups.delete();
    }
}
