# M5. Desktop app

**Goal:** everything from M4 in a window that a new user understands without help. The old code goes. Released as 0.4.0.

**Read:** [`API_CONTRACTS.md`](../API_CONTRACTS.md), [`Design-system.md`](../../Design-system.md) sections 2, 3, 8, 9, 10 and 12.

**Mistakes to expect:** a window reloaded during a task; thousands of activity lines; a diff with a line of a million characters; a decision made in the terminal while the window shows the question; a user with no keychain, no Git or no network.

Tell the owner at the start of this milestone that signing certificates for M6 take time to arrange.

## 5.1 Commands, events and types

**Files:** create `engine/src/wire.rs`, `frontend/src-tauri/src/commands.rs`, `frontend/src-tauri/src/follow.rs`, `frontend/lib/engine.ts`, `frontend/lib/engine-types.ts` (generated), `frontend/lib/fake-shell.ts`; rewrite `frontend/src-tauri/src/main.rs`; change `frontend/src-tauri/Cargo.toml`, `tauri.conf.json`, the root `Cargo.toml`, `ci.yml`.

**Interface:** every command in `API_CONTRACTS.md`, and in TypeScript:

```ts
export async function call<K extends keyof Commands>(name: K, input: Commands[K]["input"]): Promise<Commands[K]["output"]>;
export class EngineError extends Error { code: ErrorCode; detail: string | null }
export function follow(taskId: string, afterSeq: number, on: (event: FollowEvent) => void): () => void;
```

**Tests first**
- [x] Rust `each_command_reaches_the_engine`, with the fake provider; `an_error_keeps_its_code`; `no_command_returns_a_key`.
- [x] `an_empty_model_list_is_not_connected`: `models()` gives an empty list for a 404, so `test_provider` must not report success from it, and some servers list models without checking the key.
- [x] Rust `following_replays_then_continues_without_gaps`: events are added while the replay runs. `a_closed_window_ends_the_follow`.
- [x] Rust `types_are_up_to_date`: the generated file equals the one in Git.
- [x] TypeScript `a_missing_number_reloads_the_task`; `text_pieces_are_joined_per_frame`.

**Build**
- [x] `ts-rs` for types. Remove `openapi-typescript`.
- [x] One running program per user: a second start brings the window to the front (`tauri-plugin-single-instance`).
- [x] Capabilities: only these commands, the folder and save dialogs, and notifications. No shell, file system or HTTP plugin. `withGlobalTauri` is off. Keep the strict content policy and allow no remote address.
- [x] `open_key_page` opens only an address in the presets.

Done on 2026-12-22 except the check below: the pages that would show `app_status` are written in 5.2 and 5.3. The rules the window shares with the command line are in `engine/src/app.rs`. `src-tauri/src/client.rs` is no longer compiled and is deleted with 5.7.

**Check:** `npx tauri dev` opens, and `app_status` is shown.

## 5.2 First start

**Files:** create `frontend/app/welcome/page.tsx` and its parts; `frontend/components/provider-form.tsx`, `frontend/components/commands-form.tsx`.

**Tests first**
- [x] `the_steps_lead_to_a_project`: provider, test, model, folder, commands, tasks.
- [x] `a_refused_key_says_so_and_keeps_the_form`, with the key field empty.
- [x] `ollama_without_a_model_explains_what_to_do`; `ollama_not_running_explains_what_to_do`.
- [x] One for each folder problem: not a repository, no commits, Git missing.
- [x] `the_last_step_names_where_code_is_sent`: the provider's name, or "Nothing leaves this computer" for a local one.
- [x] `closing_halfway_comes_back_to_the_same_step`.

Built on 2026-12-22 at `/welcome`; the tests are in `app/welcome/welcome.test.tsx`, and the steps were clicked through in a browser with a fake shell. The redirect to it from the first page comes with 5.4. The check below needs a person and is open.

**Check:** a person who does not know the project does it while you watch and stay silent. Write down where they stopped.

## 5.3 Sidebar and settings

**Files:** create `frontend/components/sidebar.tsx`, `frontend/app/project/page.tsx`; rewrite `frontend/app/settings/page.tsx`, `frontend/app/layout.tsx`.

**Tests first**
- [x] `projects_show_how_many_tasks_wait`.
- [x] `commands_can_be_added_moved_and_removed`; `an_always_allowed_command_can_be_removed`.
- [x] `replacing_a_key_never_shows_the_old_one`; `changing_the_address_asks_for_the_key`.
- [x] `removing_a_project_says_what_is_kept`: "Your folder is not changed."
- [x] `a_moved_folder_is_reported_and_can_be_chosen_again`.

**Check:** the tests, and both themes by eye.

Done on 2026-12-22; both themes were looked at in a browser with a fake shell. "Open project" is the welcome page's last two steps. "Delete all DevFlow data" waits for 6.5. The web job in CI no longer runs the 0.2.0 browser tests, whose pages are being replaced; 5.8 writes new ones.

## 5.4 New task and task list

**Files:** rewrite `frontend/app/page.tsx`; create `frontend/components/new-task.tsx`, `frontend/components/task-row.tsx`; rewrite `frontend/components/status-badge.tsx`, `frontend/lib/tasks.ts`.

**Tests first**
- [x] `every_state_and_reason_has_its_label`: the tables in the design system, row by row.
- [x] `green_only_for_passed_checks`.
- [x] `uncommitted_changes_are_mentioned_before_start`.
- [x] `a_double_press_starts_one_task`; `a_failed_start_keeps_the_text`.
- [x] `tasks_that_need_the_user_come_first`; `a_finished_change_says_not_applied`.
- [x] `the_list_updates_when_the_terminal_changes_a_task`, within 2 s.

Done on 2026-12-22. `list_tasks` now returns each task with its change set (`TaskRow`), so this also changed `engine/src/app.rs`, `wire.rs` and `commands.rs`. The old pages' types moved to `lib/old-tasks.ts`, deleted with 5.7.

**Check:** the tests.

## 5.5 Activity and approval

**Files:** rewrite `frontend/app/task/page.tsx`, `task-view.tsx`, `approval-panel.tsx`; create `activity.tsx`, `tool-line.tsx`, `frontend/components/command-text.tsx`; rewrite `frontend/components/agent-text.tsx`.

**Tests first**
- [x] `a_task_replays_the_same_after_reload`.
- [x] `text_cannot_become_markup_or_a_link`: tags, a `javascript:` link and an image in Markdown, in agent text, file names and output (S11).
- [x] `the_whole_command_is_visible`: long, several lines, with trailing spaces.
- [x] `each_choice_sends_its_decision_once`.
- [x] `a_decision_made_elsewhere_closes_the_panel`; `an_expired_one_cannot_be_pressed`.
- [x] `focus_goes_to_the_panel_heading_and_not_to_a_button`.
- [x] `the_first_allow_explains_the_risk`, once.
- [x] `reading_older_lines_is_not_interrupted` by new ones.
- [x] `ten_thousand_lines_stay_usable`.
- [x] `each_block_reason_offers_its_action`.

Done on 2026-12-22 except the real task below, which needs a person at the window. The output of a command is not stored, so it is shown while the task runs and is gone after a reload. The notification is sent by `components/sidebar.tsx`, which already watches which tasks wait.

**Check:** the tests; then a real task with an approval, minimised, until the notification appears.

## 5.6 Reviewing the change

**Files:** create `frontend/app/task/changes.tsx`, `checks.tsx`, `action-bar.tsx`, `frontend/components/diff-view.tsx`, `frontend/lib/diff.ts`.

**Tests first**
- [x] `added_removed_renamed_and_binary_files_are_clear`, without colour too.
- [x] `large_files_and_long_lines_do_not_freeze_the_window`.
- [x] `changed_tests_are_marked`.
- [x] `apply_after_failed_checks_warns`.
- [x] `a_refused_apply_names_the_files_and_offers_the_branch`.
- [x] `discard_asks_and_names_what_is_lost`.
- [x] `ask_for_more_opens_the_new_task`, and the old one points to it.
- [x] `the_diff_updates_while_the_agent_works`.

Done on 2026-12-22 except the check below, which needs a person at the window. The diff is unified only; a side-by-side view when wide is not built.

**Check:** review and apply a real change of 10 files.

## 5.7 Remove version 0.2.0

**Files:** delete `backend/`, `agent/`, `compose.yaml`, `.env.example`, `.dockerignore`, `start-dev.bat`, `docs/openapi.json`, `tools/backup.sh`, `tools/restore-drill.sh`, `tools/loadtest.js`, `tools/measure_*.py`; in `frontend/` the pages `connect`, `files`, `sign-in`, the token settings, `lib/api*.ts`, `lib/connect*.ts`, `src-tauri/src/client.rs`, and what only they use. Change `ci.yml`, `.gitignore`, `.githooks/`, `.github/`.

- [x] Ask the owner before deleting, and show the list. Tag `v0.2.0` keeps all of it.
- [x] Before `agent/tests/` goes, read each test name and note the new test that covers the same behaviour, or why it no longer applies. Put that table in the pull request.
- [x] Remove what describes two designs from `PROJECT_CONTEXT.md`, `AGENTS.md`, `CLAUDE.md`, `ARCHITECTURE.md` section 8, `CODE_STYLE.md`, `frontend/README.md` and the index.
- [ ] The owner removes `backend`, `cli`, `agent` and `web` from the required checks and adds the new ones.

Done on 2026-12-22; the test table is in the pull request. The required checks are the owner's.

**Check:** `rg -i "postgres|langgraph|compose|DEVFLOW_DATABASE_URL"` finds only history folders, decisions and the changelog. A fresh clone builds with only Rust, Node and Git installed.

## 5.8 Whole flows and accessibility

**Files:** rewrite `frontend/e2e/`; create `frontend/e2e/flow.spec.ts`, `a11y.spec.ts`, `keyboard.spec.ts`; change `docs/USER_GUIDE.md`, `Design-system.md`.

**Tests first**
- [x] `first_start_to_applied_change`, with the fake shell.
- [x] `the_same_with_the_keyboard_only`.
- [x] No automatic accessibility finding on any screen, in both themes, with reduced motion and at 200 % zoom.
- [x] `status_changes_are_announced_once`.
- [x] `closing_with_work_running_asks`.

Done on 2026-12-22, before 5.7, except the check below, which needs a person with a screen reader and the running window. `closing_with_work_running_asks` is a Rust test of the question; the dialog itself was not pressed by hand. `Design-system.md` section 14 stays for the owner.

**Check:** go through one task with Narrator or VoiceOver and note the problems. Measure the window budgets in [`PERFORMANCE.md`](../PERFORMANCE.md).

## Finished when

- [ ] The [user guide](../USER_GUIDE.md) was followed word by word on Windows and one other system, and corrected.
- [ ] The owner has decided the points in section 14 of the design system.
- [ ] One design is left in the repository.
