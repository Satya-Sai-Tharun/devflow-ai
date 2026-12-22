//! The user's repository: how Git is run, and what a folder holds.

mod git;
mod inspect;

pub use git::git_version;
pub use inspect::{FolderInfo, inspect};
