//! Listing and searching. `.gitignore` applies, secret files are left out and no
//! link is followed.

use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use globset::{GlobBuilder, GlobMatcher};
use ignore::WalkBuilder;
use regex::Regex;

use super::path::{guard, is_secret};
use super::{ToolError, ToolOutput, Workspace};

const MOST_FILES: usize = 1000;
const MOST_MATCHES: usize = 200;
const MOST_CHARS: usize = 300;
/// Files looked at, and time taken, before a call gives up.
const MOST_WALKED: usize = 100_000;
const LIMIT: Duration = Duration::from_secs(20);

pub fn list_files(ws: &Workspace, path: &str, glob: Option<&str>) -> Result<ToolOutput, ToolError> {
    let (files, cut) = files(ws, path, glob)?;
    let mut out = String::new();
    for (name, _) in files.iter().take(MOST_FILES) {
        out.push_str(name);
        out.push('\n');
    }
    if files.len() > MOST_FILES {
        let more = files.len() - MOST_FILES;
        out.push_str(&format!(
            "[{more} more files. List a sub-folder or use a glob.]\n"
        ));
    }
    if cut {
        out.push_str("[The project is too large to look at all of it.]\n");
    }
    if out.is_empty() {
        out.push_str("No files.");
    }
    Ok(ToolOutput::ok(out))
}

pub fn search(ws: &Workspace, pattern: &str, glob: Option<&str>) -> Result<ToolOutput, ToolError> {
    // Takes time in proportion to the text, whatever the pattern is.
    let pattern = Regex::new(pattern).map_err(|e| ToolError::Invalid(e.to_string()))?;
    let started = Instant::now();
    let (files, cut) = files(ws, ".", glob)?;
    let mut out = String::new();
    let mut matches = 0;
    'files: for (name, path) in &files {
        if started.elapsed() > LIMIT {
            out.push_str("[Stopped after 20 seconds. Narrow the search.]\n");
            break;
        }
        let Some(text) = text(path) else { continue };
        for (n, line) in text.lines().enumerate() {
            if !pattern.is_match(line) {
                continue;
            }
            if matches == MOST_MATCHES {
                out.push_str("[Stopped at 200 matches. Narrow the search.]\n");
                break 'files;
            }
            matches += 1;
            let short: String = line.chars().take(MOST_CHARS).collect();
            let rest = if short.len() < line.len() { "…" } else { "" };
            out.push_str(&format!("{name}:{}: {short}{rest}\n", n + 1));
        }
    }
    if cut {
        out.push_str("[The project is too large to search all of it.]\n");
    }
    if out.is_empty() {
        out.push_str("No matches.");
    }
    Ok(ToolOutput::ok(out))
}

fn matcher(glob: &str) -> Result<GlobMatcher, ToolError> {
    let glob = GlobBuilder::new(glob)
        .literal_separator(true)
        .build()
        .map_err(|e| ToolError::Invalid(e.to_string()))?;
    Ok(glob.compile_matcher())
}

/// The files under `path`, sorted, as their name in the tree and their place on
/// disk. The flag says that the walk was cut off.
fn files(
    ws: &Workspace,
    path: &str,
    glob: Option<&str>,
) -> Result<(Vec<(String, PathBuf)>, bool), ToolError> {
    let by_name = glob.is_some_and(|g| !g.contains('/'));
    let glob = glob.map(matcher).transpose()?;
    let start = guard(&ws.root, path)?;
    if !start.exists() {
        return Err(ToolError::Failed("There is no such folder.".into()));
    }
    let root = guard(&ws.root, ".")?;

    // From the top, so that the `.gitignore` files above `start` apply.
    let walk = WalkBuilder::new(&root)
        .hidden(false)
        .follow_links(false)
        .parents(false)
        .ignore(false)
        .git_global(false)
        .git_exclude(false)
        .require_git(false)
        .filter_entry({
            let start = start.clone();
            move |entry| {
                let name = entry.file_name().to_string_lossy();
                let on_the_way =
                    entry.path().starts_with(&start) || start.starts_with(entry.path());
                entry.depth() == 0
                    || on_the_way && !name.eq_ignore_ascii_case(".git") && !is_secret(&name)
            }
        })
        .build();

    let mut found = Vec::new();
    let mut cut = false;
    let started = Instant::now();
    for (walked, entry) in walk.enumerate() {
        if walked == MOST_WALKED || started.elapsed() > LIMIT {
            cut = true;
            break;
        }
        // What cannot be read is not listed.
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(inside) = entry.path().strip_prefix(&root) else {
            continue;
        };
        let name = inside.to_string_lossy().replace('\\', "/");
        let wanted = glob.as_ref().is_none_or(|glob| {
            if by_name {
                glob.is_match(entry.file_name())
            } else {
                glob.is_match(&name)
            }
        });
        if wanted {
            found.push((name, entry.into_path()));
        }
    }
    found.sort();
    Ok((found, cut))
}

/// The content of a text file of at most 1 MiB.
fn text(path: &PathBuf) -> Option<String> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take((1 << 20) + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let fits = bytes.len() <= 1 << 20;
    String::from_utf8(bytes)
        .ok()
        .filter(|text| fits && !text.contains('\0'))
}
