//! Where DevFlow keeps its data (docs/DATABASE.md, "Where it is").

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Error, ErrorCode};

/// The data folder. It and its sub-folders exist once this value does.
#[derive(Debug, Clone)]
pub struct DataDir(PathBuf);

impl DataDir {
    /// `DEVFLOW_DATA_DIR`, or the folder of this system.
    pub fn resolve() -> Result<Self, Error> {
        let path = folder(|name| std::env::var_os(name)).ok_or_else(|| Error {
            code: ErrorCode::InvalidInput,
            message: "No data folder was found. Set DEVFLOW_DATA_DIR.".into(),
            detail: None,
        })?;
        Self::at(path)
    }

    pub fn at(path: PathBuf) -> Result<Self, Error> {
        let failed = |_| Error::internal("The data folder could not be created.");
        // A relative path would move with the current folder.
        let dir = Self(std::path::absolute(path).map_err(failed)?);
        for folder in [dir.0.clone(), dir.worktrees(), dir.logs(), dir.backups()] {
            create_private(&folder).map_err(failed)?;
        }
        Ok(dir)
    }

    pub fn path(&self) -> &std::path::Path {
        &self.0
    }

    pub fn database(&self) -> PathBuf {
        self.0.join("devflow.db")
    }

    pub fn worktrees(&self) -> PathBuf {
        self.0.join("worktrees")
    }

    pub fn logs(&self) -> PathBuf {
        self.0.join("logs")
    }

    pub fn backups(&self) -> PathBuf {
        self.0.join("backups")
    }

    /// Held while the database is opened and migrated, by one process at a time.
    pub(crate) fn lock_file(&self) -> PathBuf {
        self.0.join("devflow.lock")
    }
}

/// Creates the folder for its owner only. A folder that exists keeps its mode.
fn create_private(path: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

fn folder(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let var = |name| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(path) = var("DEVFLOW_DATA_DIR") {
        return Some(path);
    }
    if cfg!(windows) {
        Some(var("LOCALAPPDATA")?.join("DevFlow"))
    } else if cfg!(target_os = "macos") {
        Some(var("HOME")?.join("Library/Application Support/DevFlow"))
    } else {
        // The XDG specification says to ignore a relative value.
        match var("XDG_DATA_HOME").filter(|p| p.is_absolute()) {
            Some(data) => Some(data.join("devflow")),
            None => Some(var("HOME")?.join(".local/share/devflow")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve_with(vars: &[(&str, &str)]) -> Option<PathBuf> {
        folder(|name| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| v.into()))
    }

    #[test]
    fn the_variable_wins() {
        let vars = [
            ("DEVFLOW_DATA_DIR", "/elsewhere"),
            ("HOME", "/h"),
            ("LOCALAPPDATA", "/l"),
        ];
        assert_eq!(resolve_with(&vars), Some("/elsewhere".into()));
    }

    #[test]
    fn each_system_has_its_folder() {
        let vars = [
            ("DEVFLOW_DATA_DIR", ""),
            ("HOME", "/h"),
            ("LOCALAPPDATA", "/l"),
        ];
        let expected = if cfg!(windows) {
            PathBuf::from("/l").join("DevFlow")
        } else if cfg!(target_os = "macos") {
            PathBuf::from("/h/Library/Application Support/DevFlow")
        } else {
            PathBuf::from("/h/.local/share/devflow")
        };
        assert_eq!(resolve_with(&vars), Some(expected));
        assert_eq!(resolve_with(&[]), None);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn linux_follows_xdg_data_home_when_it_is_absolute() {
        let set = [("XDG_DATA_HOME", "/x"), ("HOME", "/h")];
        assert_eq!(resolve_with(&set), Some("/x/devflow".into()));
        let relative = [("XDG_DATA_HOME", "x"), ("HOME", "/h")];
        assert_eq!(
            resolve_with(&relative),
            Some("/h/.local/share/devflow".into())
        );
    }
}
