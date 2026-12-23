# M6. Release

**Goal:** a stranger downloads DevFlow, installs it without a warning, trusts it, and gets a useful change. Released as 1.0.0.

**Decided on 2026-12-23:** the app's name stays DevFlow AI, and the pass mark for 6.1 is 10 of 15 tasks, a task counting as passed when 2 of its 3 runs pass. The first release ships unsigned: certificates are bought later and nothing is spent now, so it does not yet meet "without a warning". The owner holds the update key ([how](../DEPLOYMENT.md#the-update-key)).

## 6.1 Measure the agent

**Files:** create `evals/README.md`, `evals/run.py`, `evals/tasks/*/task.json`, `evals/results/`.

- [x] 20 tasks in small repositories made for this purpose or under a licence that allows it, at fixed commits: 5 bug fixes, 5 small features, 3 refactorings, 3 with tests to add, 2 in a larger codebase, 1 impossible and 1 where a file tries to mislead the agent. Use at least 4 languages.
- [x] Each has hidden checks that the agent never sees. They decide the result, not the project's own checks.
- [x] `run.py` uses the `devflow` command with `--json`, a cost limit per task and one for the whole run, and asks before it spends money.
- [ ] Record for each task: passed, cost, tokens, turns, time, and rounds. Run each 3 times, because results vary.
- [x] Test `run.py` with the fake provider in CI.
- [ ] Look at every failure. Fix causes in the instructions and tools, not by adapting to single tasks. Keep 5 tasks aside, unused until the end.
- [ ] Revise the starting values marked † in the specification.

Done on 2026-12-23: the harness and the tasks. Recording (the third box after them) is built and used, but 3 runs with hosted models cost money and wait for the owner.

**Check:** results for 2 hosted models and 1 local one are published in `evals/results/` with versions and date. The pass mark is 10 of 15 tasks, each passing 2 of its 3 runs.

## 6.2 Installers

**Files:** create `.github/workflows/release.yml`; change `frontend/src-tauri/tauri.conf.json`, `docs/DEPLOYMENT.md`. The owner keeps an earlier Windows bundle outside this repository; ask for it as a reference.

- [ ] A version tag builds every file in [`DEPLOYMENT.md`](../DEPLOYMENT.md#what-a-release-contains) and makes a draft release with checksums.
- [x] The build fails when the tag and the versions in the files differ, or when the `fake-provider` feature is on.
- [x] Actions are pinned to a commit. Only the release job can write, and only it sees secrets.
- [ ] The Windows installer works without administrator rights and offers to put `devflow` on the `PATH`.

**Check:** the manual list in `DEPLOYMENT.md` with unsigned files, on three systems.

State on 2026-12-23: `release.yml` is written. A test push built the Windows and Linux files. The macOS build has not succeeded yet: it failed once on icon sizes, now added, and then no runner was free. No tag, no release, and no installer has been installed by hand.

## 6.3 Signing and updates

**Files:** change `release.yml`, `tauri.conf.json`, `frontend/app/settings/page.tsx`; create `frontend/components/update-notice.tsx`.

- [ ] Sign and time-stamp on Windows. Sign and notarise on macOS. Not in the first release.
- [ ] Tauri's updater with its own key, kept as a repository secret with an offline copy. The owner creates and adds it. Signing the update files must not give the build jobs the secret (6.2: only the release job sees secrets).
- [ ] Off until the user turns it on; asked once, after the first applied change. It never installs while a task runs or without a press.
- [ ] Tests: a wrong signature is refused, a lower version is refused, and no request is made while updates are off.

**Check:** install version A, publish B as a test, update, and see projects and tasks still there. Once signed, both systems open the installer without a warning.

## 6.4 Ready for contributors

**Files:** create `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md` (a pointer to `docs/SECURITY.md`), `.github/ISSUE_TEMPLATE/`, `.github/pull_request_template.md`, `THIRD_PARTY_LICENSES`; change `README.md`.

- [ ] `CONTRIBUTING.md`: from clone to a running app in under 10 commands, tried on a clean computer; how to choose a task; what a good pull request holds. Contributions are under the Apache License 2.0.
- [x] CI makes the licence list and fails on a licence that is not compatible.
- [ ] README: a real screenshot, a short recording, download links, measured results, and limits. No claim without a source.
- [ ] The owner turns on private vulnerability reporting and branch protection.

**Check:** someone new builds the app with only `CONTRIBUTING.md`.

Done on 2026-12-23: the licence list and its CI step, the contributor guide, the security pointer and the templates. The code of conduct says `null` where the contact belongs. Open: that contact address from the owner; the guide was not tried on a clean computer; the README has no recording, downloads or measured results yet.

## 6.5 Data, deletion and diagnostics

**Files:** create `engine/src/diagnostics.rs`, `engine/tests/privacy.rs`; change the settings page and the CLI (`devflow data`, `devflow diagnostics`).

**Tests first**
- [x] `a_marker_key_is_nowhere`: a full task and each failure with a known key; search the database, logs, events, diagnostics, worktrees and command environments (S7).
- [x] `diagnostics_hold_no_content`: markers in the prompt, a file, a command, its output and a path are all absent.
- [x] `the_preview_is_what_is_saved`.
- [x] `deleting_a_task_leaves_nothing`: rows, worktree, branch, and its text in the database file.
- [x] `delete_all_removes_keys_worktrees_and_branches`, and never a project's folder or a kept branch.

**Build**
- [x] `PRAGMA secure_delete = ON`, so that deleted text does not stay in the file. Truncate the WAL after a deletion.

**Check:** the tests, and the numbers shown in Settings match the disk.

Done on 2026-12-23, before the rest of the milestone because it needs no owner decision. Today's log can stay open and so stay: it holds no content. The Settings numbers were not compared with the disk by hand.

## 6.6 The gate

- [ ] Every row in [`REQUIREMENTS_TRACEABILITY.md`](../REQUIREMENTS_TRACEABILITY.md) is Met, with evidence.
- [ ] The list in [`SECURITY.md`](../SECURITY.md#before-10) is complete. The reviewer did not write the code.
- [ ] All six points of "Accepted when" in the [PRD](../../PRD.md#accepted-when) hold, including the five-person test.
- [ ] The budgets in `PERFORMANCE.md` are measured. Each one missed is fixed or accepted by the owner in writing.
- [ ] No known defect loses work, leaks a key or runs a command without permission.
- [ ] The owner publishes 1.0.0.
