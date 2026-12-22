# Requirements and evidence

One row for each [requirement](../PRD.md#requirements) and [security rule](SECURITY.md#rules): which task builds it, and what proves it.

**Every row is "Not started" except R4, S6 to S8 and S16.** Version 0.2.0 met different requirements; its table is in tag `v0.2.0`.

Statuses: Not started, Partial, Met. **Met** needs a named test that runs in CI, or a dated record of a manual check. Whoever finishes a task updates its rows in the same pull request.

## Product

| ID | Requirement | Tasks | Evidence | Status |
|---|---|---|---|---|
| R1 | One-file install | 6.2, 6.3 | | Not started |
| R2 | Guided first start | 5.2 | `the_steps_lead_to_a_project`, `closing_halfway_comes_back_to_the_same_step` | Partial: not watched with a new user |
| R3 | Providers | 2.2, 2.3, 2.4 | `the_request_matches_the_documented_format`, `each_status_maps_to_its_error`, `each_preset_is_what_it_says`, `waits_follow_the_specified_series` | Partial: both protocols; only a local Ollama tried by hand |
| R4 | Keys in the keychain only | 1.5 | `a_key_never_prints`, `a_missing_keychain_is_a_clear_error`, `a_key_is_only_given_for_the_address_it_was_saved_for`, `the_real_keychain_round_trips` | Partial: nothing asks for or uses a key yet; the keychain test is not run on Linux |
| R5 | Open a repository, suggested commands | 3.1, 5.3 | `suggestions_come_from_the_files`, `a_subfolder_finds_the_top_folder` | Partial: engine only; no interface yet |
| R6 | Worktree per task | 3.2 | `creating_leaves_the_users_folder_unchanged`, `untracked_files_are_not_copied` | Partial: engine only; no task uses it yet |
| R7 | File tools and commands | 3.3, 3.4, 3.5 | `edit_needs_exactly_one_match`, `line_endings_and_bom_are_kept`, `ignored_files_are_left_out`, `secret_files_are_left_out`, `timeout_ends_the_whole_tree`, `keys_are_not_in_the_environment` | Partial: engine only; no permission yet |
| R8 | Command approval | 4.3, 5.5 | `an_unknown_command_waits_and_does_not_run`, `only_exact_text_is_allowed`, `an_expired_approval_runs_nothing`, `two_deciders_one_winner`, `each_choice_sends_its_decision_once`, `the_whole_command_is_visible` | Partial: asked in the window and the command line; not tried by hand in the window |
| R9 | Checks and repair | 4.4 | `a_failure_is_repaired`, `the_third_failure_ends_the_task_and_keeps_the_change`, `a_check_that_changes_files_is_run_again` | Partial: the engine runs them; nothing shows the results yet |
| R10 | Live activity | 4.2, 5.5 | `a_scripted_task_edits_a_file_and_completes`, `a_task_replays_the_same_after_reload` | Partial: the window shows them; not tried by hand |
| R11 | Diff review | 5.6 | `added_removed_renamed_and_binary_files_are_clear`, `large_files_and_long_lines_do_not_freeze_the_window`, `changed_tests_are_marked` | Partial: unified view only; not tried by hand |
| R12 | Apply, keep, discard | 3.6, 5.6 | `apply_writes_uncommitted_edits`, `keeping_leaves_the_branch_with_the_work`, `a_change_set_is_decided_once`, `a_refused_apply_names_the_files_and_offers_the_branch`, `discard_asks_and_names_what_is_lost` | Partial: in the window and the command line; not tried by hand in the window |
| R13 | Follow-up tasks | 4.6, 5.6 | `a_follow_up_has_the_worktree_and_the_conversation`, `only_the_newest_task_can_be_applied` | Partial: in the engine only |
| R14 | Limits | 2.5, 4.5 | `cost_counts_each_kind_of_token`, `reaching_the_token_limit_pauses`, `an_unknown_price_uses_only_tokens` | Partial: the engine pauses at a limit; nothing shows the usage yet |
| R15 | Cancel | 3.5, 4.1 | `timeout_ends_the_whole_tree`, `cancel_stops_running_work_and_records_it_after_it_stopped`, `cancel_is_immediate_when_nobody_holds_the_task` | Partial: engine only; no command of a task is cancelled yet |
| R16 | Continue after a crash | 4.1, 4.6 | `a_stale_heartbeat_becomes_interrupted`, `shutdown_marks_running_tasks_interrupted_within_5_seconds`, `killed_at_every_step`, `an_interrupted_command_is_not_repeated` | Verified by tests on Windows, Linux and macOS (M4 CI run) |
| R17 | Command line | 4.8 | `cli/tests/cli.rs`: exit codes, `without_a_terminal_an_approval_exits_3_and_says_how_to_continue`, `json_prints_one_object_per_line`, `text_from_the_model_cannot_control_the_terminal`, `ctrl_c_pauses_the_task` | Partial: tests on three systems; small real tasks with a local model on Windows and Linux |
| R18 | Deleting data | 3.2, 6.5 | | Not started |
| R19 | Accessibility, themes | 5.8 | `frontend/e2e/a11y.spec.ts`, `the_same_with_the_keyboard_only`, `status_changes_are_announced_once` | Partial: automatic checks only; no screen reader yet |
| R20 | Signed updates | 6.3 | | Not started |

## Security

| ID | Tasks | Evidence | Status |
|---|---|---|---|
| S1 | 3.2, 3.6 | `creating_leaves_the_users_folder_unchanged`, `apply_writes_uncommitted_edits`, `a_failure_in_the_middle_restores_everything` | Done in the engine |
| S2 | 3.3 | `refused_paths`, `a_symlink_out_of_the_tree_is_refused` | Done for the file tools |
| S3, S4, S5 | 4.3 | | Not started |
| S6, S7, S8 | 1.4, 1.5, 2.4, 6.5 | `http_is_only_allowed_for_this_computer`, `changing_the_address_removes_the_key`, `deleting_a_provider_deletes_its_key`, `turning_the_key_off_removes_it`, `a_provider_changed_meanwhile_is_a_conflict`, `a_key_never_prints`, `a_missing_key_is_provider_auth`, `a_local_server_is_asked_directly`, `a_redirect_is_not_followed`, `an_echoed_key_is_not_repeated` | Partial: keys are sent only by the provider code; no task uses it yet |
| S9 | 3.3, 3.5, 4.5 | `endless_output_is_limited` | Partial: commands |
| S10 | 3.5 | `timeout_ends_the_whole_tree`, `cancel_ends_the_whole_tree` | Partial: commands |
| S11, S12 | 5.1, 5.5 | `frontend/src-tauri/capabilities/default.json`, `tauri.conf.json` | Partial: the shell may only use DevFlow's commands, the dialogs and notifications; the window shows model, file and command text as text only (`text_cannot_become_markup_or_a_link`) |
| S13 | 3.1 | `hooks_and_external_programs_do_not_run`, `a_diff_runs_no_external_program`, `filters_of_the_repository_do_not_run`, `filters_of_a_submodule_do_not_run`, `git_lfs_keeps_working`, `a_partial_clone_fetches_nothing`, `a_filter_name_that_is_not_utf8_is_refused`, `hooks_named_in_the_repository_do_not_run`, `a_repository_cannot_point_at_another_folder`, `a_repository_cannot_borrow_another_history` | Done for the Git commands of 3.1 |
| S14 | 6.3 | | Not started |
| S15 | 4.4 | | Not started |
| S16 | 0.3 | CI job `security`: `cargo audit` and `npm audit`. The Python lockfile is not audited | Partial: of the new code only the engine's `Cargo.lock` exists. The failure rule is in [`TESTING.md`](TESTING.md#security-scans) |
