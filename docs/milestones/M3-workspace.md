# M3. Workspace and tools

**Goal:** the engine can make a separate copy of a repository, change and search files in it, run commands with limits, and bring the result back. No model yet: the tests call the tools.

**Read:** [`AGENT_RUNTIME.md`](../AGENT_RUNTIME.md#3-tools) section 3, [`SECURITY.md`](../SECURITY.md), [`SPEC.md`](../../SPEC.md#4-changes) section 4.

**Mistakes to expect:** file names with spaces, quotes, line breaks and non-Latin letters; Windows line endings; a repository inside another; a command that leaves a child behind; a folder on another disk; paths over 260 characters on Windows.

A helper in `engine/tests/common/mod.rs` makes a temporary repository with given files. Every test uses it.

## 3.1 Git, and looking at a folder

**Files:** create `engine/src/repo/mod.rs`, `engine/src/repo/git.rs`, `engine/src/repo/inspect.rs`, `engine/tests/common/mod.rs`, `engine/tests/inspect.rs`.

**Interface**

```rust
pub(crate) struct Git { /* folder, empty hooks folder */ }
impl Git { pub async fn run(&self, args: &[&OsStr]) -> Result<Vec<u8>, GitError>; }  // GitError: exit code, stderr
pub async fn git_version() -> Option<String>;
pub struct FolderInfo { pub root: PathBuf, pub name: String, pub branch: Option<String>, pub head: String,
                        pub dirty_files: u32, pub submodules: bool, pub setup: Option<String>, pub checks: Vec<Check> }
pub async fn inspect(path: &Path) -> Result<FolderInfo, Error>;
```

**Tests first**
- [x] `a_subfolder_finds_the_top_folder`; `a_plain_folder_is_not_a_repository`; `a_repository_without_commits_is_reported`; `a_detached_head_has_no_branch`.
- [x] `git_missing_is_its_own_error`: with an empty `PATH`.
- [x] `hooks_and_external_programs_do_not_run`: a repository with a `post-checkout` hook, `core.fsmonitor` and `diff.external` that each write a marker file; no marker appears (S13).
- [x] `git_variables_of_the_caller_are_ignored`: `GIT_DIR` and `GIT_INDEX_FILE` pointing elsewhere change nothing.
- [x] `suggestions_come_from_the_files`, one case for each row below, and one with two of them.

| File | Setup | Checks |
|---|---|---|
| `package-lock.json`, `pnpm-lock.yaml` or `yarn.lock` | `npm ci`, `pnpm install --frozen-lockfile`, `yarn install --immutable` | the scripts `lint`, `typecheck` and `test` that exist, but not npm's placeholder test |
| `Cargo.toml` | none | `cargo test` |
| `uv.lock` | `uv sync --locked` | `uv run pytest` if `pytest` is mentioned in `pyproject.toml` |
| `go.mod` | none | `go vet ./...`, `go test ./...` |

**Build**
- [x] Always pass `-c core.hooksPath=<empty folder>`, `-c core.fsmonitor=false`, `-c core.quotePath=false`, `-c core.longpaths=true` and `-c commit.gpgSign=false`; `--no-ext-diff --no-textconv` for diffs; `-z` where names are printed. Set `GIT_TERMINAL_PROMPT=0` and `LC_ALL=C`. Limit 2 minutes.
- [x] Suggestions only read files. They never run anything.

A folder with files of two kinds gets the setup commands of both, joined with `&&`, and the checks of both. A suggested check has the command as its name and a limit of 600 s.

A `filter.*` program named in the repository's own configuration is replaced by the user's setting of the same name, or turned off; the standard `git lfs` commands stay. `status` and `diff` do not look inside submodules (`--ignore-submodules=dirty`), where other filters would apply. Turning a filter off needs Git 2.31 or newer; older Git refuses such a repository. Config hooks of the repository are disabled the same way, and a setting that is not UTF-8 refuses the repository. Nothing is fetched (`GIT_NO_LAZY_FETCH`, `GIT_ALLOW_PROTOCOL=none`), and a folder that `core.worktree` places elsewhere is refused. So is one whose Git data is outside it and does not point back (linked worktrees and submodules do; `git init --separate-git-dir` does not).

Links inside `.git` (`objects`, `refs`) can still reach another repository. `status` lets Git LFS write copies into its store, which a repository can place elsewhere with `lfs.storage`.

**Check:** `cargo test -p devflow-engine --test inspect`.

## 3.2 Worktrees

**Files:** create `engine/src/repo/worktree.rs`, `engine/tests/worktree.rs`.

**Interface**

```rust
pub struct Worktree { pub path: PathBuf, pub branch: String, pub base_commit: String }
pub async fn create(project: &Path, dir: &DataDir, task_id: &str, title: &str, base: &str) -> Result<Worktree, Error>;
pub async fn remove(project: &Path, tree: &Worktree, keep_branch: bool) -> Result<(), Error>;
pub async fn sweep(dir: &DataDir, known: &HashSet<PathBuf>) -> Result<u32, Error>;
```

**Tests first**
- [x] `creating_leaves_the_users_folder_unchanged`: compare every file, the index, the branch and `git status`, with dirty and untracked files present.
- [x] `untracked_files_are_not_copied`: a `.env` in the project is absent.
- [x] `the_branch_name_is_safe`: titles in Japanese, with `../`, `~^:`, a trailing `.lock`, and only symbols. `git check-ref-format` accepts every result.
- [x] `a_taken_branch_name_gets_a_number`.
- [x] `create_after_a_crash_starts_clean`: a half-made folder of the same task is replaced.
- [x] `remove_works_when_the_folder_is_already_gone`; `remove_can_keep_the_branch`.
- [x] `sweep_only_deletes_unknown_folders_in_worktrees`: it follows no symlink.

**Check:** the tests; then measure `create` on a repository of about 10,000 files and record it in [`PERFORMANCE.md`](../PERFORMANCE.md).

The branch uses the last 8 characters of the task id. Git LFS content that is not on this computer stays a pointer file: nothing is downloaded.

## 3.3 Path guard and file tools

**Files:** create `engine/src/tools/mod.rs`, `engine/src/tools/path.rs`, `engine/src/tools/files.rs`, `engine/tests/files.rs`.

**Interface**

```rust
pub struct Workspace { pub root: PathBuf, pub seen: HashMap<String, [u8; 32]> }  // SHA-256 of files the agent read
pub(crate) fn guard(root: &Path, given: &str) -> Result<PathBuf, ToolError>;
pub struct ToolOutput { pub text: String, pub is_error: bool, pub exit_code: Option<i32> }
pub enum ToolError { Refused(String), Invalid(String), Failed(String) }                 // all are shown to the model
pub fn specs() -> Vec<ToolSpec>;
pub enum ToolCall { ListFiles{..}, ReadFile{..}, Search{..}, EditFile{..}, WriteFile{..}, DeleteFile{..},
                    RunCommand{..}, UpdatePlan{..}, Finish{..} }
pub fn parse(name: &str, input: &serde_json::Value) -> Result<ToolCall, ToolError>;
```

**Tests first,** for `guard`
- [x] `refused_paths`: a table with `/etc/passwd`, `C:\x`, `C:x`, `\\server\x`, `../x`, `a/../../x`, an empty path, NUL, `.git/config`, `.GIT/config`, `a/.git/hooks/x`, `.env`, `sub/.env.local`, `id_rsa`, `key.pem`; on Windows also `NUL`, `con.txt`, `a.txt:stream`, `.env.` and `.git `.
- [x] `allowed_paths`: `src/a.rs`, `./a`, `a/../b`, `.env.example`, `.github/x.yml`, `ünï/ファイル.txt`.
- [x] `a_symlink_out_of_the_tree_is_refused`: for a file, a folder, a chain, and a new file below a linked folder. A link that stays inside works.

**Tests first,** for the tools
- [x] `edit_needs_exactly_one_match`: 0 and 2 matches change nothing and state the count.
- [x] `edit_needs_a_read_first`; `edit_after_an_outside_change_is_refused`.
- [x] `line_endings_and_bom_are_kept`: the model sends `\n` for a file with `\r\n`.
- [x] `read_numbers_lines_and_says_what_is_left`; `binary_and_large_files_are_refused`.
- [x] `a_failed_write_keeps_the_old_file`.
- [x] `unknown_tools_and_arguments_are_invalid`: a missing, an extra and a wrongly typed argument, for every tool.

**Build**
- [x] Write to a temporary file beside the target and rename it. Keep the permission bits.
- [x] Tool descriptions are part of the product: say what the tool is for, its limits, and when to use another.

A path may have 4096 bytes and 64 names. A file counts as read once some of it was shown, so `write_file` can replace a file of which only a part was read. **Unresolved:** whether overwriting should need every line to have been shown.

**Check:** the tests on three systems. Review with [`THREAT_MODEL.md`](../THREAT_MODEL.md) T3 and T4 open.

## 3.4 Listing and searching

**Files:** create `engine/src/tools/search.rs`, `engine/tests/search.rs`.

**Interface:** `pub fn list_files(ws: &Workspace, path: &str, glob: Option<&str>) -> Result<ToolOutput, ToolError>;` and `search(ws, pattern, glob)`.

**Tests first**
- [x] `ignored_files_are_left_out`, including `.git` and nested `.gitignore` files; `secret_files_are_left_out`.
- [x] `results_are_sorted_and_use_forward_slashes`.
- [x] `results_are_limited_and_say_so`: 1,000 files, 200 matches, 300 characters of a line.
- [x] `a_bad_pattern_is_invalid_with_the_reason`.
- [x] `a_costly_pattern_ends_in_time`: `(a+)+$` on a long line.
- [x] `links_are_not_followed`.

**Build**
- [x] Crates `ignore` and `regex`. No external program.

**Check:** the tests; search in this repository takes under 1 s.

A glob without a slash matches the file name. Files over 1 MiB and files that are not text are not searched. A call gives up after 20 s or 100,000 files and says so.

## 3.5 Running commands

**Files:** create `engine/src/tools/command.rs`, `engine/tests/command.rs`, and a small test program `engine/tests/bin/child.rs`.

**Interface**

```rust
pub struct CommandResult { pub exit_code: Option<i32>, pub output: String, pub duration_ms: i64, pub end: End }
pub enum End { Exited, TimedOut, Cancelled }
pub async fn run(command: &str, folder: &Path, limit: Duration, cancel: &CancellationToken,
                 on_output: &mut (dyn FnMut(&str) + Send)) -> Result<CommandResult, Error>;
pub fn shorten(output: &str, max_chars: usize) -> String;
```

**Tests first**
- [x] `exit_code_and_joined_output_are_returned`.
- [x] `timeout_ends_the_whole_tree`, and `cancel_ends_the_whole_tree`: the test program starts a child that ignores termination and writes a heartbeat file. The file stops growing within 2 s.
- [x] `a_child_left_in_the_background_does_not_hang_the_run`.
- [x] `stdin_is_closed`: a program that reads input ends.
- [x] `keys_are_not_in_the_environment`: `DEVFLOW_X`, `OPENAI_API_KEY`, `MY_TOKEN` and `app_secret` are absent; `PATH` and `HOME` are present.
- [x] `endless_output_is_limited`: memory stays bounded and the command is not blocked.
- [x] `output_that_is_not_utf8_is_shown`, with a character split between two reads.
- [x] `shorten_keeps_both_ends`: 30,000 characters, states how many were cut, never cuts inside a character.

**Build**
- [x] A process group on Unix and a job object on Windows; the crate `process-wrap` offers both. Ask to end, wait 1 s, then kill.
- [x] Remove terminal colour codes from stored output.

**Check:** the tests on three systems, 20 times in a row without a failure.

Windows has no polite way to ask a job to end, so it is ended at once. A command ends everything it started when it ends, also what it left in the background. Of long output the first and last 100,000 bytes are kept. A command of several lines is refused on Windows.

**Known limits:** on Unix a process that starts its own session (`setsid`) outlives the command, so S10 is not fully met there. On Windows, non-English text printed by `cmd` itself (`echo`, `dir`) can come out garbled; programs that write their own output are not affected. `cargo test -p devflow-engine --test command`, run 20 times in a row on Windows on 2026-12-22, had no failure.

## 3.6 Diff, apply, keep, discard

**Files:** create `engine/src/repo/changes.rs`, `engine/src/store/changes.rs`, `engine/tests/changes.rs`.

**Interface**

```rust
pub struct FileChange { pub path: String, pub old_path: Option<String>, pub kind: ChangeKind,
                        pub insertions: u32, pub deletions: u32, pub binary: bool, pub is_test: bool }
pub enum ChangeKind { Added, Modified, Deleted, Renamed }
pub async fn commit_all(tree: &Worktree, message: &str) -> Result<Option<String>, Error>;   // None: nothing changed
pub async fn tree_id(tree: &Worktree) -> Result<String, Error>;                             // content, for checks
pub async fn summary(tree: &Worktree) -> Result<Vec<FileChange>, Error>;
pub async fn file_diff(tree: &Worktree, path: &str) -> Result<FileDiff, Error>;
pub async fn apply(project: &Path, tree: &Worktree) -> Result<(), Error>;
impl Store { pub async fn put_change_set(..); pub async fn change_set(..); pub async fn decide_change_set(..); }
```

**Tests first**
- [x] `apply_writes_uncommitted_edits`: add, change, delete, rename, a binary file and the executable bit. `HEAD`, the branch and the index are as before.
- [x] `apply_works_when_the_project_moved_on`, with a new commit in other files.
- [x] `apply_refuses_dirty_files_and_names_them`: `apply_dirty`. Dirty files that the change does not touch are no obstacle and stay as they are.
- [x] `apply_refuses_what_does_not_fit`: `apply_conflict`; an untracked file in the way counts too.
- [x] `a_failure_in_the_middle_restores_everything`: make the last file unwritable, then compare all files.
- [x] `apply_with_windows_line_endings`: `core.autocrlf` true and false.
- [x] `the_diff_includes_uncommitted_work_in_the_worktree`, so that it can be shown while a task runs, and leaves the worktree's index alone.
- [x] `a_change_set_is_decided_once`: the second decision is `conflict`.

**Build**
- [x] `git diff --binary <base>` into `git apply --check`, then copies of the touched files, then `git apply`. Restore the copies on any error. `commit_all` uses the identity in `AGENT_RUNTIME.md` section 7.
- [x] `is_test`: a path with a part named `test`, `tests`, `__tests__` or `spec`, or a file name containing `.test.`, `.spec.`, `_test.` or `test_`; also CI and test configuration files.

**Check:** the tests on three systems.

Apply refuses a change that holds another repository. `tree_id` reads every file again. The diff of one file is cut at 1 MiB. Apply refuses a change when a folder on the way to a touched file is a link or a file, or when a name is not UTF-8, and it finishes once started, also when the caller stops waiting. One apply at a time writes into a folder; another one gets `conflict`. The lock is the file `devflow-apply.lock` in the Git folder. When a failed apply cannot restore a file, the message names the folder that keeps the copies.

Known limits:
- On Windows and macOS Apply refuses a whole change that renames a file or folder only by its case. The summary shows a file as renamed and a folder's files as added.
- A repository that the task created inside its copy and did not commit makes `summary` and `apply` fail.
- A file the user saves while Apply is failing may be overwritten by the restore.
- Closing the program in the middle of an apply can leave it half done.

## Finished when

- [x] A test creates a worktree, edits a file, runs a command, shows the diff, applies it and removes the worktree.
- [ ] 3.3, 3.5 and 3.6 were reviewed by a second person or session.
