//! The user's repository: how Git is run, what a folder holds, and a task's copy.

pub mod changes;
mod git;
mod inspect;
pub mod worktree;

pub use git::git_version;
pub use inspect::{FolderInfo, inspect};
