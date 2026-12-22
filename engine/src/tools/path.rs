//! The one place that turns a path of the model into a path of this computer
//! (docs/AGENT_RUNTIME.md, "Path guard"; docs/SECURITY.md, S2).

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use super::ToolError;

/// Where `given` leads, with every link followed. It may not exist yet.
#[allow(dead_code)] // list_files and search use it (M3 3.4).
pub(crate) fn guard(root: &Path, given: &str) -> Result<PathBuf, ToolError> {
    Ok(resolve(root, given)?.real)
}

pub(crate) struct Resolved {
    /// The real top folder.
    pub root: PathBuf,
    /// The path as it was named, which for a link is the link itself.
    pub named: PathBuf,
    /// Where it leads.
    pub real: PathBuf,
}

pub(crate) fn resolve(root: &Path, given: &str) -> Result<Resolved, ToolError> {
    let parts = parts(given)?;
    check(&parts)?;
    let root = root
        .canonicalize()
        .map_err(|_| ToolError::Failed("The project folder is gone.".into()))?;
    let named = parts
        .iter()
        .fold(root.clone(), |path, part| path.join(part));

    let mut real = root.clone();
    let mut exists = true;
    for part in &parts {
        real.push(part);
        if !exists {
            continue;
        }
        match fs::symlink_metadata(&real) {
            // Also gives the true spelling of a short or differently cased name.
            Ok(_) => {
                real = real
                    .canonicalize()
                    .map_err(|_| refused("It goes through a link that leads nowhere."))?;
                if !real.starts_with(&root) {
                    return Err(refused("It leads out of the project."));
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => exists = false,
            Err(_) => return Err(ToolError::Failed("The path cannot be read.".into())),
        }
    }
    // A link or a short name can lead to what the name did not show.
    let inside = real
        .strip_prefix(&root)
        .map_err(|_| refused("It leads out of the project."))?;
    let real_parts: Vec<String> = inside
        .components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    check(&real_parts)?;
    Ok(Resolved { root, named, real })
}

fn refused(why: &str) -> ToolError {
    ToolError::Refused(why.into())
}

/// The names in `given`, with `.` and `..` worked out.
fn parts(given: &str) -> Result<Vec<String>, ToolError> {
    let drive = given.as_bytes().get(1) == Some(&b':') && given.as_bytes()[0].is_ascii_alphabetic();
    if given.is_empty() || given.contains('\0') {
        return Err(refused("The path is empty or holds a NUL."));
    }
    // Building a very long path takes minutes, and a deep one makes many folders.
    if given.len() > 4096 || given.split(['/', '\\']).count() > 64 {
        return Err(refused("The path is too long."));
    }
    if given.starts_with(['/', '\\']) || drive {
        return Err(refused("Only paths relative to the project are allowed."));
    }
    let separator = |c| c == '/' || cfg!(windows) && c == '\\';
    let mut parts = Vec::new();
    for part in given.split(separator) {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(refused("It leads out of the project."));
                }
            }
            part => parts.push(part.to_owned()),
        }
    }
    Ok(parts)
}

fn check(parts: &[String]) -> Result<(), ToolError> {
    for part in parts {
        let name = part.to_lowercase();
        if cfg!(windows) && windows_would_read_it_otherwise(&name) {
            return Err(refused(
                "Windows would not keep this name as it is written.",
            ));
        }
        if name == ".git" {
            return Err(refused("The .git folder is Git's own."));
        }
        if is_secret(&name) {
            return Err(refused("It is likely to hold a secret."));
        }
    }
    Ok(())
}

pub(crate) fn is_secret(name: &str) -> bool {
    let name = name.to_lowercase();
    let example = [".env.example", ".env.sample", ".env.template"].contains(&name.as_str());
    name == ".env"
        || name.starts_with(".env.") && !example
        || [".pem", ".key", ".p12", ".pfx"]
            .iter()
            .any(|end| name.ends_with(end))
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || [".npmrc", ".pypirc", ".netrc"].contains(&name.as_str())
}

/// Device names, streams, names Windows would shorten, and the short name of `.git`.
fn windows_would_read_it_otherwise(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let port = ["com", "lpt"].iter().any(|p| {
        stem.strip_prefix(p)
            .is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_numeric()))
    });
    port || ["con", "prn", "aux", "nul", "conin$", "conout$"].contains(&stem)
        || name.contains(':')
        || name.ends_with(['.', ' '])
        || name.starts_with("git~")
}
