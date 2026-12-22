# M1. Engine foundation

**Goal:** a Rust library that stores projects, providers and tasks correctly, applies the lifecycle rules, and keeps keys in the keychain. No model and no Git yet.

**Read:** [`DATABASE.md`](../DATABASE.md), [`SPEC.md`](../../SPEC.md#2-task-lifecycle), [`CODE_STYLE.md`](../../CODE_STYLE.md).

**Mistakes to expect:** two processes on one file; a folder reached by two different paths; a clock that goes backwards; a disk that is full during a write; a keychain that is locked or absent.

## 1.1 Workspace, errors and lifecycle

**Files:** create `Cargo.toml`, `engine/Cargo.toml`, `engine/src/lib.rs`, `engine/src/error.rs`, `engine/src/task.rs`; change `.github/workflows/ci.yml`, `.gitignore`.

**Interface**

```rust
pub enum State { Queued, Running, NeedsApproval, Blocked, Completed, Failed, Cancelled }
pub enum TerminalReason { CompletedVerified, CompletedPartial, VerificationFailed, ApprovalRejected,
                          ApprovalExpired, RetriesExhausted, InternalError, CancelledByRequest }
pub enum BlockReason { ProviderAuth, ProviderCredit, ProviderUnavailable, BudgetReached,
                       Interrupted, SetupFailed, WorkspaceMissing }
pub enum Outcome { None, Ended(TerminalReason), Blocked(BlockReason) }
pub fn check_transition(from: State, to: State, outcome: Outcome) -> Result<(), IllegalTransition>;

pub enum ErrorCode { /* one for each code in docs/API_CONTRACTS.md */ }
pub struct Error { pub code: ErrorCode, pub message: String, pub detail: Option<String> }
```

Each enum has `as_str` and `parse`, using the database's words.

**Tests first**
- [x] `every_pair_of_states_matches_the_specification`: a table of all 49 pairs; exactly the 15 pairs in the specification are allowed.
- [x] `final_states_have_no_way_out`.
- [x] `a_reason_must_fit_its_state`: for example `Completed` with `VerificationFailed`, `Blocked` with `None` and `Running` with any outcome are refused.
- [x] `approval_reasons_only_come_from_needs_approval`.
- [x] `words_round_trip`: `parse(as_str(x)) == x` for all values.

**Build**
- [x] The workspace has member `engine` and excludes `backend`, `cli` and `frontend/src-tauri`; those join later. Without the exclusion Cargo refuses to build them.
- [x] Package `devflow-engine`, library `devflow_engine`, edition 2024, version 0.3.0 from the workspace. License `Apache-2.0`.
- [x] Start from `backend/src/task.rs`. Do not copy `BudgetExhausted` and `PolicyDenied`; the new design has no use for them.
- [x] CI job `engine` runs format, clippy and tests on the three systems.

**Check:** `cargo test -p devflow-engine`, and `cargo test --locked` still works inside `backend/`.

## 1.2 Open the database

**Files:** create `engine/src/store/mod.rs`, `engine/src/paths.rs`, `engine/tests/store.rs`, `engine/build.rs`; change `engine/src/lib.rs`, `engine/src/error.rs`, `engine/Cargo.toml`, `.github/workflows/ci.yml`.

**Interface**

```rust
pub struct DataDir(PathBuf);            // DEVFLOW_DATA_DIR, or the folder in docs/DATABASE.md
impl DataDir { pub fn resolve() -> Result<Self, Error>; pub fn at(path: PathBuf) -> Result<Self, Error>;
               pub fn database(&self) -> PathBuf; pub fn worktrees(&self) -> PathBuf;
               pub fn logs(&self) -> PathBuf; pub fn backups(&self) -> PathBuf; }
#[derive(Clone)] pub struct Store { /* SQLx pool */ }
impl Store { pub async fn open(dir: &DataDir) -> Result<Store, Error>;
             pub async fn close(&self); }
pub fn now_ms() -> i64;
pub fn new_id() -> String;              // UUIDv7
```

**Tests first**
- [x] `opening_creates_the_schema`: 13 tables besides SQLx's own.
- [x] `each_connection_enforces_foreign_keys`: hold 4 connections at once and check the pragma on each.
- [x] `a_newer_database_is_refused_and_unchanged`: code `database_newer`; the file's bytes are the same.
- [x] `a_pending_migration_makes_a_backup_first`, and only the newest 3 are kept.
- [x] `a_damaged_file_gives_an_error_and_is_kept`.
- [x] `two_stores_can_write_to_one_file`: 2 stores, 200 inserts each, nothing lost.
- [x] The constraint cases: a wrong state word, `passed` with exit code 1, a reopened task, a changed event, a second open approval and an approval decided twice are each refused.

**Build**
- [x] SQLx with `sqlite`, `runtime-tokio`, `migrate` and `macros`. Pool of 4. Pragmas on every connection.
- [x] Back up with `VACUUM INTO`, which is correct in WAL mode where copying the file is not.
- [x] Folders are created with mode 0700 on Unix.

**Check:** `cargo test -p devflow-engine`. The two tests that need the pool are in `store/mod.rs`, so that the pool stays private.

## 1.3 Tasks and events

**Files:** create `engine/src/store/tasks.rs`, `engine/src/store/events.rs`, `engine/tests/tasks.rs`.

**Interface**

```rust
pub struct NewTask { pub project_id: String, pub parent_id: Option<String>, pub prompt: String,
                     pub provider_id: String, pub model: String,
                     pub token_limit: i64, pub cost_limit_microusd: Option<i64> }
pub enum Actor { User, Agent, System }
pub struct Event { pub seq: i64, pub at: i64, pub kind: EventKind, pub actor: Actor }
pub enum EventKind { /* the stored kinds in docs/API_CONTRACTS.md, with their data */ }
impl Store {
    pub async fn create_task(&self, new: NewTask) -> Result<Task, Error>;
    pub async fn task(&self, id: &str) -> Result<Task, Error>;
    pub async fn tasks(&self, project: Option<&str>, before: Option<&str>, limit: u32) -> Result<Vec<Task>, Error>;
    pub async fn events_after(&self, task: &str, seq: i64) -> Result<Vec<Event>, Error>;
}
// Inside the crate. The only code that writes tasks.state.
async fn transition(tx: &mut SqliteConnection, task: &str, holder: Holder<'_>, to: State,
                    outcome: Outcome, actor: Actor) -> Result<Task, Error>;
enum Holder<'a> { Runner(&'a str), Nobody }
async fn append(tx: &mut SqliteConnection, task: &str, actor: Actor, kind: EventKind) -> Result<i64, Error>;
```

**Tests first**
- [x] `creating_a_task_stores_it_queued_with_event_1`.
- [x] `the_title_is_the_first_line_of_the_prompt`: the first line that is not blank, trimmed, at most 80 characters, cut between characters; checked with an emoji at the cut.
- [x] `prompt_length_is_checked`: 0 and 20,001 characters are refused with `invalid_input`, 20,000 is accepted.
- [x] `an_illegal_transition_writes_nothing`: neither row nor event.
- [x] `another_runner_cannot_write`: `Holder::Runner("b")` on a task held by `a` gives `conflict` and changes nothing.
- [x] `events_are_numbered_without_gaps`: 2 stores append 100 each to one task; the numbers are 1 to 201.
- [x] `leaving_running_lets_go_of_the_claim`.
- [x] `paging_skips_and_repeats_nothing`: tasks created in the same millisecond, pages of 2.

**Build**
- [x] Transactions begin with `BEGIN IMMEDIATE`. Use `max(now, last)` for times, so that they never go backwards.

**Check:** `cargo test -p devflow-engine`. The tests that need `transition` or `append` are in `store/tasks.rs` and `store/events.rs`, so that both stay inside the crate. `rg "SET state" engine/src` finds one place.

## 1.4 Providers, projects and settings

**Files:** create `engine/src/store/providers.rs`, `engine/src/store/projects.rs`, `engine/src/store/settings.rs`, `engine/tests/config.rs`; change `engine/src/store/mod.rs`, `engine/Cargo.toml`.

**Interface:** structs `Provider`, `Project` (with `checks: Vec<Check>`), `CommandRule`, `Settings`, with the fields of their tables, and on `Store`: `save_provider`, `providers`, `provider`, `delete_provider`, `save_project`, `projects`, `project`, `delete_project`, `add_rule`, `rules`, `delete_rule`, `settings`, `save_settings`.

```rust
pub struct Settings { pub token_limit: i64, pub cost_limit_microusd: Option<i64>, pub max_running: u32,
                      pub theme: Theme, pub check_for_updates: bool, pub command_notice_seen: bool }
pub fn check_base_url(url: &str) -> Result<Url, Error>;
```

**Tests first**
- [x] `settings_have_the_specified_defaults`: 2,000,000 tokens, US$2.00, 2 running, updates off.
- [x] `http_is_only_allowed_for_this_computer`: `http://localhost`, `http://127.0.0.1` and `http://[::1]` pass; `http://example.com`, `http://127.0.0.1.example.com`, `http://localhost@example.com` and `file:///x` are refused, and so is any URL with a user name.
- [x] `one_folder_is_one_project`: adding it again through `.`, a symlink and, on Windows, other letter case returns the existing project.
- [x] `saving_a_project_replaces_its_checks_in_order`.
- [x] `a_provider_in_use_can_be_deleted`: projects and tasks keep their rows without it.
- [x] `an_unknown_setting_is_ignored_and_kept`.

**Behaviour**
- `save_provider` and `save_project` add when `id` is empty and replace otherwise. The store sets `created_at`, and a new project's `last_opened_at`.
- Adding a folder that is already a project returns that project unchanged. Moving another project onto it is a `conflict`.
- `check_base_url` accepts `https`, and `http` to `localhost` or a loopback address, and refuses a user name, password, query string or fragment. A saved address is stored in its parsed form.
- `add_rule` of a command that is already saved returns the saved rule.

**Check:** `cargo test -p devflow-engine --test config`.

## 1.5 Keys and logs

**Files:** create `engine/src/secrets.rs`, `engine/src/logging.rs`, `engine/tests/secrets.rs`.

**Interface**

```rust
pub struct ApiKey(String);              // Debug prints [key]; no Display, no Serialize; new(&str), expose() -> &str
pub trait KeyStore: Send + Sync {
    fn get(&self, provider_id: &str, address: &Url) -> Result<Option<ApiKey>, Error>;
    fn set(&self, provider_id: &str, address: &Url, key: &ApiKey) -> Result<(), Error>;
    fn delete(&self, provider_id: &str) -> Result<(), Error>;
}
pub struct Keychain;                    // crate `keyring`, service "DevFlow"
pub struct OneKey(ApiKey);              // DEVFLOW_API_KEY: read-only, this process only; new(ApiKey)
pub fn init_logging(dir: &DataDir) -> Result<LogGuard, Error>;
// On `Store`, changed from 1.4 so that no caller can forget the key:
//   save_provider(provider, keys: Arc<dyn KeyStore>), delete_provider(id, keys: Arc<dyn KeyStore>)
```

**Tests first**
- [x] `a_key_never_prints`: `{:?}` of a key, and of a struct that holds one, lacks the marker text.
- [x] `a_key_is_trimmed_and_checked`: surrounding spaces and line ends are removed; empty, over 1,000 characters, or a control character inside is refused.
- [x] `changing_the_address_removes_the_key`: `save_provider` with another scheme, host or port deletes the stored key (S8). Another path keeps it.
- [x] `deleting_a_provider_deletes_its_key`.
- [x] `a_missing_keychain_is_a_clear_error`: code `keychain_unavailable`, and nothing is written elsewhere.
- [x] `the_real_keychain_round_trips`: ignored by default, runs in CI on Windows and macOS.

**Build**
- [x] Two real implementations justify the trait. The tests add one in memory.
- [x] Logs are files in `logs/`, one a day, the newest 7 kept, level `info`. Log codes and IDs only (ADR 0022).

**Behaviour**
- A key is stored with the address (scheme, host, port) it was saved for, and `get` returns it for that address only, so a `set` that finishes late cannot move a key (S8). A key stored without an address is asked for again.
- The key is removed before the row changes, so a failure never leaves it with a new address.
- Turning `needs_key` off removes the key too. A provider with it off can be changed and deleted where there is no keychain.
- A save gives `conflict`, and keeps the key, when the new name is taken. It also gives `conflict` when the address or `needs_key` changed while it was saving.
- Keychain calls run with `spawn_blocking` and are given up on after 60 seconds. Later tasks that call `get` or `set` must do the same.
- On Windows a key is kept on this computer only, not in the roaming profile.
- `OneKey` refuses `set` and `delete` with `keychain_unavailable`.
- Only records from targets that start with `devflow` are logged; libraries are left out.

**Check:** `cargo test -p devflow-engine --test secrets -- --include-ignored` on your own computer. The logging test is in `logging.rs`.

## Finished when

- [ ] CI is green on three systems.
- [x] A second person or session reviewed 1.5.
- [ ] `DATABASE.md` matches the code.
