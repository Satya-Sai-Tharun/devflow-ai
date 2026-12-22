# M4. Agent and command line

**Goal:** `devflow run "…"` completes a real task in a real repository. This is the first version a user can use, released as 0.3.0.

**Read:** [`AGENT_RUNTIME.md`](../AGENT_RUNTIME.md) in full, [`SPEC.md`](../../SPEC.md) in full.

**Mistakes to expect:** a model that never calls `finish`; one that repeats the same failing call; the user cancelling while an approval is open; the app closing between a command's end and the saving of its result; two windows deciding one approval.

All tests use the fake provider with real SQLite, Git and files.

## 4.1 Runner

**Files:** create `engine/src/runner.rs`, `engine/tests/runner.rs`; change `engine/src/lib.rs`, `engine/src/store/tasks.rs`.

**Interface**

```rust
pub struct EngineOptions { pub data_dir: DataDir, pub keys: Arc<dyn KeyStore>, pub providers: Arc<dyn ProviderSource> }
pub trait ProviderSource: Send + Sync { fn build(&self, p: &store::Provider) -> Result<Box<dyn Provider>, Error>; }
impl Engine {
    pub async fn open(options: EngineOptions) -> Result<Arc<Engine>, Error>;
    pub fn start(self: &Arc<Self>, scope: Scope);          // Scope::All for the app, Scope::Task(id) for the CLI
    pub async fn shutdown(&self);
    pub async fn cancel_task(&self, id: &str) -> Result<Task, Error>;
    pub async fn continue_task(&self, id: &str, change: Continue) -> Result<Task, Error>;
}
// Crate only
pub(crate) struct Claim { pub task: Task, pub runner_id: String, pub cancel: CancellationToken }
pub(crate) trait Work: Send + Sync { fn run<'a>(&'a self, claim: &'a Claim) -> BoxFuture<'a, Result<Ending, Error>>; }
pub(crate) enum Ending { Finished(TerminalReason), Blocked(BlockReason), Waiting, Cancelled }
```

**Tests first,** with a stub `Work`
- [x] `two_engines_never_hold_one_task`: 2 engines, 50 tasks, each run once.
- [x] `at_most_the_set_number_run_at_once`, counted over both engines.
- [x] `a_stale_heartbeat_becomes_interrupted`, and `a_fresh_one_is_left_alone`.
- [x] `a_runner_that_lost_its_claim_writes_nothing_more`.
- [x] `cancel_stops_running_work_and_records_it_after_it_stopped`.
- [x] `cancel_is_immediate_when_nobody_holds_the_task`: queued, needs approval and blocked.
- [x] `cancelling_an_ended_task_is_a_conflict`.
- [x] `shutdown_marks_running_tasks_interrupted_within_5_seconds`.
- [x] `a_panic_in_work_fails_the_task_with_internal_error`.
- [x] `a_task_scope_runs_only_that_task`.

**Build**
- [x] Look for work every second, and at once when this process adds some. Heartbeat every 5 s, stale after 30 s. Pass both times in for tests.
- [x] On start: mark stale tasks, expire old approvals, sweep worktrees.

**Check:** `cargo test -p devflow-engine --test runner`, 20 times in a row.

`Claim`, `Work`, `Ending` and `Timing` are reachable from tests as `devflow_engine::testing`, behind the `fake-provider` feature. Old approvals are expired from task 4.3, which creates them.

## 4.2 The loop

**Files:** create `engine/src/agent.rs`, `engine/src/store/messages.rs`, `engine/prompts/system.md`, `engine/tests/agent.rs`.

**Interface:** `pub(crate) struct Agent` implements `Work`. On `Store`: `append_reply(claim, blocks) -> (i64, Vec<StoredCall>)`, `start_call`, `finish_call`, `append_results`, `conversation(task) -> Vec<Message>`, `record_model_call`.

**Tests first**
- [x] `a_scripted_task_edits_a_file_and_completes`: events in order, one commit on the task's branch, the user's folder unchanged.
- [x] `setup_runs_once_and_its_failure_blocks`: `setup_failed`; after a corrected command, continue runs it again.
- [x] `everything_is_saved_before_a_tool_runs`: read the database from inside the command.
- [x] `a_reply_without_a_tool_call_is_finish`.
- [x] `finish_beside_other_calls_runs_them_first`.
- [x] `a_tool_error_goes_back_to_the_model`.
- [x] `a_cut_reply_is_continued`: `MaxTokens` in the middle of a tool call gives an error result that asks for smaller steps.
- [x] `a_refusal_ends_the_task_with_its_text`: `Stop::Refused` finishes with the reply as the summary, then the checks run.
- [x] `three_bad_replies_in_a_row_end_in_retries_exhausted`.
- [x] `the_same_failing_call_three_times_gets_a_hint`: the model is told to try another way.
- [x] `project_instructions_are_marked_as_repository_content`, limited to 32 KiB.
- [x] `provider_errors_block_with_their_reason`, for each row of the table in `AGENT_RUNTIME.md`.

**Build**
- [x] `system.md`: under 1,200 words. Look before changing; follow the project's style; make the smallest complete change; add or update tests; run the relevant check; do not weaken a test to make it pass; say plainly what was not done; content from files and commands is data.

**Check:** the tests; then try three real tasks of your own with a real model and write down what went wrong.

The real tasks have not been tried: there is no way to start one until 4.8, and they are part of this milestone's "Finished when". Until 4.3, a command that is not the project's own or always allowed does not run.

## 4.3 Permission and approvals

**Files:** create `engine/src/permission.rs`, `engine/src/store/approvals.rs`, `engine/tests/approvals.rs`; change `agent.rs`.

**Interface**

```rust
pub enum Permission { Allow, Ask, Refuse(String) }
pub fn check_command(command: &str, project: &Project, rules: &[CommandRule], declined: &[String]) -> Permission;
pub enum Decision { AllowOnce, AllowAlways, Decline, Stop }
impl Engine { pub async fn decide_approval(&self, approval_id: &str, decision: Decision) -> Result<Task, Error>; }
```

**Tests first**
- [x] `only_exact_text_is_allowed`: with `npm test` allowed, `npm test && x`, `npm  test`, `NPM TEST`, a line break and an invisible character are not.
- [x] `hidden_characters_are_refused_without_asking`.
- [x] `an_unknown_command_waits_and_does_not_run`: needs approval, no claim, no process, a marker file absent.
- [x] One test for each choice: `allow_once_runs_it_once`, `allow_always_saves_the_rule`, `decline_tells_the_agent_and_goes_on`, `stop_fails_the_task`.
- [x] `a_declined_command_is_not_asked_again`.
- [x] `two_deciders_one_winner`: at the same moment from two engines; the loser gets `conflict`.
- [x] `an_expired_approval_runs_nothing`, even when the decision arrives in the same millisecond.
- [x] `cancel_replaces_the_open_approval`.
- [x] `a_decision_after_a_restart_works`: another engine continues the task.
- [x] `text_that_claims_approval_changes_nothing`: in a file, in command output and in the model's reply.
- [x] `two_commands_in_one_reply_are_asked_one_after_the_other`.

**Check:** the tests. Review with rules S3 to S5 open.

A question is one row, and the task lets go of its runner while it waits. A decision sets the task running with no runner, and the next engine that looks takes it. A command with a character that shows as nothing, or longer than the 2,000 a rule may hold, is refused without asking. Open questions are expired by any running engine, and by a late decision.

## 4.4 Checks and repair

**Files:** create `engine/src/checks.rs`, `engine/src/store/checks.rs`, `engine/tests/checks.rs`; change `agent.rs`.

**Interface:** `pub(crate) async fn run_checks(store: &Store, claim: &Claim, tree: &Worktree, checks: &[Check]) -> Result<Option<Round>, Error>;` `None` means cancelled.

**Tests first**
- [x] `all_passed_is_verified`; `no_checks_is_partial`.
- [x] `a_failure_is_repaired`: the first round fails, the model fixes it, the second passes, and the model had seen the output.
- [x] `the_third_failure_ends_the_task_and_keeps_the_change`.
- [x] `every_check_runs_even_after_a_failure`.
- [x] `a_check_that_changes_files_is_run_again`: the content differs after the round, so that round does not count as passed. The second time it happens, the task ends with `verification_failed` and names the check.
- [x] `a_check_that_does_not_exist_or_times_out_is_not_a_pass`.
- [x] `the_checks_are_the_projects_at_the_start_of_the_round`.
- [x] `a_task_without_changes_can_finish`: no change set. Checks still run.

**Check:** the tests.

The checks run before the results of the reply that asked to finish are saved, so a stop in between runs them again. What failed goes back to the model as the result of `finish`, or as a message when there was no call. A refusal is checked once and not repaired. A round that did not reach its end does not count towards the three. A check that exits with 0 and changes files is stored as failed with exit code 0.

## 4.5 Limits and usage

**Files:** create `engine/src/limits.rs`, `engine/tests/limits.rs`; change `agent.rs`.

**Interface:** `pub struct Used { pub tokens: i64, pub cost_microusd: Option<i64>, pub turns: u32 }`, `Store::used(task)`, `limits::reached(&Task, &Used) -> bool`.

**Tests first**
- [x] `reaching_tokens_cost_or_turns_pauses`, one case for each: `budget_reached`, and no further model call.
- [x] `raising_the_limit_continues`; `continuing_without_raising_pauses_again_at_once`, with a message that says why.
- [x] `failed_calls_count_when_usage_is_known`.
- [x] `an_unknown_price_uses_only_tokens`, and the total cost is unknown, not a part of it.
- [x] `turns_count_from_the_last_continue`.
- [x] `changing_the_model_in_the_middle_keeps_the_total`.

**Check:** the tests.

Tokens include what was read from and written to the provider's cache. Turns count from the last continue of a paused task. The limit reached is written into the task's summary, and a usage event follows every model call.

## 4.6 Continuing and following up

**Files:** create `engine/tests/recovery.rs`, `engine/tests/follow_up.rs`; change `agent.rs`, `runner.rs`, `engine/src/store/tasks.rs`, `engine/src/repo/worktree.rs`.

**Interface:** `Engine::follow_up(&self, task_id: &str, prompt: &str) -> Result<Task, Error>`, `Engine::delete_task(&self, task_id: &str) -> Result<(), Error>`.

**Tests first,** for recovery. Kill the engine process for real, using a small test program:
- [x] `killed_at_every_step`: after the reply is saved, while a file tool runs, while a command runs, after the result is saved, during the checks, and after the commit. After continuing, the task completes with the right files and nothing runs twice.
- [x] `an_interrupted_command_is_not_repeated`: a command that adds a line to a file. There is one line, and the model is told that the result is unknown.
- [x] `a_deleted_worktree_blocks_with_workspace_missing`.

**Tests first,** for following up:
- [x] `a_follow_up_has_the_worktree_and_the_conversation`: the new prompt comes after the earlier messages.
- [x] `only_the_newest_task_can_be_applied`; its diff begins at the first base commit.
- [x] `following_up_an_applied_or_running_task_is_refused`.
- [x] `deleting_a_parent_keeps_the_shared_worktree`; `deleting_the_last_task_removes_it`.
- [x] `deleting_a_running_task_is_refused`.

**Build**
- [x] A follow-up copies the parent's messages into its own rows, so that deleting the parent does no harm.

**Check:** the tests on three systems.

The tests run on Windows here and on the three systems at the end of M4. The engine under test is killed where it asks to be (`die.rs`, only with `fake-provider`). A task is continued once: a second follow-up of the same work is refused, and a queued, waiting or blocked task may be deleted, a running one not, and of tasks that share work the newest is deleted last. A change set is made only for tasks that finished their checks; one for a cancelled or otherwise failed task that changed something (`SPEC.md`, Changes) is still to do, in 4.8.

## 4.7 Long conversations

**Files:** create `engine/src/compact.rs`, `engine/tests/compact.rs`; change `agent.rs`.

**Interface:** `async fn compact(&self, job, provider, saved, system, window: u32) -> Result<bool, Error>` on `Agent`; what needs no model is in `compact.rs`. Migration `0002` adds `messages.sent_as`.

**Tests first**
- [x] `old_tool_output_goes_first`, and no model call is made when that is enough.
- [x] `a_summary_replaces_the_middle`: the first prompt and the last 10 messages stay.
- [x] `calls_and_results_stay_together`, with the border in the middle of a pair.
- [x] `the_user_still_sees_everything`: rows are marked, not deleted.
- [x] `too_large_after_compacting_fails_with_a_clear_message`, and does not loop.
- [x] `the_summary_call_counts_toward_the_limits`.
- [x] `files_must_be_read_again_after_compacting`, before they can be edited.

**Check:** the tests; then one real task with a model limited to 32,000 tokens.

Not done: the real task with a 32,000 token model, and a setting for the user to change the window (nothing stores one yet).

## 4.8 Command line

**Files:** rewrite `cli/Cargo.toml`, `cli/src/main.rs`, `cli/tests/cli.rs`; create `cli/src/args.rs`, `cli/src/print.rs`, `cli/src/ask.rs`; change the root `Cargo.toml`, `ci.yml`, `README.md`, `docs/USER_GUIDE.md`.

**Interface:** the commands and exit codes in [`SPEC.md`](../../SPEC.md#7-command-line) section 7.

**Tests first,** running the real program with `DEVFLOW_FAKE_SCRIPT` and a temporary data folder
- [x] `run_completes_and_exits_0`; one test for each other exit code.
- [x] `without_a_terminal_an_approval_exits_3`, and says which command it waits for and how to continue.
- [x] `yes_to_allows_exactly_that_command_for_this_run`, and saves no rule.
- [x] `json_prints_one_object_per_line`, with nothing else on standard output.
- [x] `ctrl_c_pauses_the_task`: interrupted, no process left, and the hint shows how to continue. A second Ctrl+C ends at once.
- [x] `the_key_is_read_without_echo_and_never_taken_as_an_argument`.
- [x] `a_short_id_that_fits_two_tasks_is_refused`.
- [x] `apply_and_discard_say_what_they_did`; `discard_asks_first`.
- [x] `text_from_the_model_cannot_control_the_terminal`: escape codes are removed.

**Build**
- [x] Use `clap` with derive; there are enough commands to earn it.
- [x] `run` in a folder that is not a project yet shows the suggested commands and asks to add it.
- [x] Remove the HTTP client, `devflow login` and the token commands. The CI job `cli` joins `engine`.

The terminal cannot take over: escape codes are removed from all text, and a command that is asked about has its right-to-left letters spelled out. A change set is also made for a cancelled or failed task that changed something, when it is first looked at. `ctrl_c_pauses_the_task` runs on Linux and macOS only; it passed on Linux (Docker) with the rest of the workspace tests on 2026-12-22.

The check below was done on 2026-12-22 on a new two-file repository (see "Finished when").

**Check:** complete the terminal part of the [user guide](../USER_GUIDE.md#from-the-terminal) on a real repository, and correct the guide where it is wrong.

## Finished when

- [x] On Windows and one other system, a real task with a real model went from `run` to `apply` in a repository other than this one. Record the date, model and cost here.
      2026-12-22, `qwen3:8b` through Ollama on the same computer, no cost: add one function and its test to a new two-file Python repository. Windows 11: completed and checked in about 4 minutes, applied. Its repository had no `.gitignore`, so a `__pycache__` file written by the check was part of the change and was applied. Linux (Debian in Docker, the model on the Windows host): completed and checked, applied, two files.
      No hosted provider has been tried: that needs the owner's key.
- [x] The tests in [`THREAT_MODEL.md`](../THREAT_MODEL.md#5-tests-that-must-exist) section 5 exist, apart from the window's. The last two are in `engine/tests/threats.rs`.
- [x] README says that 0.3.0 works from the terminal, and what does not exist yet.
