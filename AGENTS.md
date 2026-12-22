# Agent Instructions — DevFlow AI

## Read first
1. [`PROJECT_CONTEXT.md`](PROJECT_CONTEXT.md): what this is, and which of the two designs you are looking at.
2. This file.
3. Your task in [`docs/milestones/`](docs/milestones/README.md), and the documents it names.
4. [`.agent-state/CURRENT.md`](.agent-state/CURRENT.md) and [`.agent-state/ACTIVE-TASK.md`](.agent-state/ACTIVE-TASK.md), and `git status`.

[`docs/DOCUMENTATION_INDEX.md`](docs/DOCUMENTATION_INDEX.md) says which document owns each subject. You do not need to read all of them.

## Two designs in one repository
`backend/`, `agent/`, `compose.yaml` and the present `cli/` and `frontend/` are version 0.2.0. They are frozen: do not extend or fix them unless a task says so. New work goes where the milestone task says. [M5](docs/milestones/M5-desktop.md) removes the old code.

Work that depends on a decision marked **Proposed** in [`docs/decisions/`](docs/decisions/README.md) does not start until the owner accepts it.

If instructions conflict, stop and report the conflict. Do not delete or weaken a rule.

## Cross-agent support

This file (`AGENTS.md`) is the **single universal entry point** for all coding agents. Several agents read it natively; the rest have a thin adapter file in their own format that points here. Adapter files must never restate rules — only point at this file.

| Agent / tool | Reads natively | Adapter file | Status |
|---|---|---|---|
| Codex / OpenAI agents | `AGENTS.md` | — | Native, portable |
| Cursor | `AGENTS.md` (root and nested) | — | Native, portable |
| Windsurf Cascade | `AGENTS.md` (root = always-on rule) | — | Native, portable |
| opencode | `AGENTS.md` | — | Native, portable. Note: `.opencode/` is **gitignored**, so `opencode.json` is machine-local and absent from a fresh clone — the `AGENTS.md` fallback is what makes this work |
| Claude Code | `CLAUDE.md` | [`CLAUDE.md`](CLAUDE.md) | Adapter present, tracked |
| GitHub Copilot | `.github/copilot-instructions.md` | [`.github/copilot-instructions.md`](.github/copilot-instructions.md) | Adapter present, tracked |
| Gemini CLI | `GEMINI.md` | [`GEMINI.md`](GEMINI.md) | Adapter present, tracked |
| Aider | `CONVENTIONS.md` via `--read` | none needed — pass `--read CODE_STYLE.md AGENTS.md` | Documented, no file |
| Zed and other `AGENTS.md` readers | `AGENTS.md` | — | Native, portable |

Only the three **tracked** adapter files are guaranteed to exist in a fresh clone. Every other tool integration in this project is either native `AGENTS.md` support or a gitignored machine-local install. That is why `AGENTS.md` must remain self-sufficient: no rule may live only in an adapter file or only in a gitignored directory.

Rules for adapter files:

1. **Keep them thin.** A pointer to this file plus, at most, tool-specific mechanics. Never duplicate engineering, security, or lifecycle rules — a duplicated rule will drift.
2. **Never contradict this file.** `AGENTS.md` is universal and wins. A concrete example of the failure mode this prevents: `.claude/CLAUDE.md` once described only the graphify skill, silently omitting every engineering rule, while the root `CLAUDE.md` pointed at this file.
3. **Adding support for a new agent** means adding a row above and, if the agent cannot read `AGENTS.md`, a thin adapter file. Do not add agent-specific rules to `AGENTS.md` itself.

### Tracked versus machine-local agent configuration

- **Tracked and portable:** `AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `.github/copilot-instructions.md`. These describe *how to work* and are shared with every contributor and agent.
- **Gitignored and machine-local:** `.agents/`, `.claude/`, `.codex/`, `.opencode/`. These hold *installed skills, plugins, and hooks* — they are environment, not project policy.
- **Consequence:** because the second group is gitignored, no agent may assume a skill, plugin, or hook is present for anyone else. In particular, `graphify-out/` and the graphify hook configuration are machine-local and can fall behind the code (see [`CLAUDE.md`](CLAUDE.md)); do not make a build step depend on them.
- **Portability rule:** tracked files must never contain a machine-specific absolute path. In particular, gitignored `.codex/hooks.json` and `.claude/settings.json` in this checkout reference `C:/Users/<user>/.local/bin/...`. That is acceptable *only* because they are untracked and machine-local; never copy such a path into a tracked file. `tools/validate-docs.ps1` fails the build if one appears in documentation.

## Product direction
An open-source desktop app and CLI that complete coding tasks in the user's own repository with the user's own API key, on the user's computer. No server, no accounts, no telemetry. Add nothing outside that scope.

## Doing a milestone task
1. Check that the tasks it depends on are done, and that the code they promise exists. If a name or signature differs from the task text, the code wins: say so, and correct the task text.
2. Do one task per branch and pull request. Do not start the next one early.
3. Write the tests the task lists first, and see them fail for the expected reason.
4. Write the code. Stay inside the files the task lists. If you need another, say why in the handoff.
5. Run the commands under "Check" in the task, plus the ones in [`docs/TESTING.md`](docs/TESTING.md).
6. Update the rows in [`docs/REQUIREMENTS_TRACEABILITY.md`](docs/REQUIREMENTS_TRACEABILITY.md), the task's checkboxes and `.agent-state/`.
7. If the task leaves a real question open, or a step turns out to be wrong, stop and ask. Do not invent product behaviour.

## Working protocol
- Use one coding agent at a time by default. Codex is the primary coding agent unless the user explicitly selects another.
- Run multiple coding agents concurrently only with explicit user authorization.
- No CAO or local development-time multi-agent coordinator is required. Do not install or implement orchestration infrastructure without explicit authorization.
- Define task scope, handoffs, and validation results explicitly, whether work is done by one agent or several.
- Inspect current files, tracked/untracked changes, and recent commits before editing.
- Preserve user changes, repository-specific rules, existing skills, and agent configuration.
- Prefer small, coherent, testable diffs over broad rewrites.
- Do not move files or create a new monorepo layout until the actual tree and package conventions are inspected.
- Assign one writer agent per shared file/feature. Parallel agents may review or work on disjoint files only.
- Agree on file ownership and API contracts before parallel implementation.
- Do not overwrite config, secrets, deployment files, or tool instructions without explicit approval.
- Do not run destructive commands or force-update dependencies without authorization.
- Do not commit, push, publish, deploy, or create external resources unless explicitly asked.
- Ask when a decision affects security, data retention, deployment, cost, or product scope.

## Git branches and integration
- `main` is the stable, reviewed release branch. `dev` is the integration branch for approved implementation work.
- Put the issue number before the description (see GitHub workflow). Use `feature/<short-description>` for feature implementation, `fix/<short-description>` for bug fixes, `test/<short-description>` for testing infrastructure or test-focused changes, `docs/<short-description>` for documentation-only work, and `chore/<short-description>` for tooling and maintenance. Branch names must be lowercase and use hyphens.
- Before any branch operation, inspect `git status`, the current branch, `HEAD`, and available local and remote branches. Never create a branch without checking whether it already exists.
- Feature branches start from the current, verified `dev` branch unless the task explicitly requires another base. Do not develop features directly on `main` or `dev`.
- Integrate reviewed feature branches into `dev` through pull requests. Promote `dev` to `main` only through an explicitly authorized, reviewed release.
- Never force-push, rewrite shared history, or bypass required checks. Never commit, push, merge, publish, or deploy without explicit owner authorization.

## GitHub workflow
These add to the branch rules above. Creating an issue or pull request, reviewing, merging and tagging still need the owner's authorization.

- **Issues:** new work starts as a GitHub issue, before any branch. Each piece of work has an issue with a checklist of what done means.
- **Issue references:** name the branch `<type>/<issue number>-<short-description>` (for example `fix/21-lease-reclaim`), end each commit message with `Refs #<number>`, and close the issue from the pull request (below). If an issue cannot be filed yet, say so and ask before starting.
- **Pull requests:** branch from `dev`, open the pull request into `dev`, and put `Closes #<number>` in the description. GitHub closes the issue only when the change reaches `main`, the default branch.
- **Review:** before merging, read the diff under Files changed, comment on specific lines and submit the review. GitHub allows only a Comment review on your own pull request. Do not submit empty reviews.
- **Merge:** task pull requests into `dev` merge once format, clippy, tests and the docs validator pass locally and the owner approves. Full CI is checked and fixed once per milestone, after its last task is merged. Promotion to `main` still needs CI to pass.
- **Releases:** promote `dev` to `main` through a pull request, then tag the merge commit `vX.Y.Z` and record the release in `CHANGELOG.md`.
- **Protection of `main` (set by the owner in GitHub settings):** pull request required, with 0 approvals while there is one maintainer; the CI checks required on an up-to-date branch (their names change in M0, M1 and M5; update the setting then); no bypassing; no force pushes or deletion. Raise the approvals to 1 when a second person has write access.
- **Attribution:** no co-author trailer or tool attribution in commits or pull request descriptions.

## Agent isolation and handoffs
- Use feature branches and separate Git worktrees when required by the branch rules below or to isolate concurrent tasks. If multiple coding agents are explicitly authorized, each implementation agent must use a separate worktree and task-specific branch; never let multiple agents write in the same worktree.
- Assign one writer per feature and shared file. Establish file ownership, dependencies, and API/schema contracts before parallel implementation; reviewers may inspect concurrently but must not modify another agent's worktree.
- Integrate reviewed feature branches through pull requests. Agents must not independently merge or push.
- Keep task scope, blockers, decisions, validation evidence, and handoff details explicit in the task record or handoff. A shared coordination service is not required.
- Do not assume independent CLI sessions can communicate automatically. Verify any actual messaging implementation before describing it as available.

## Engineering rules
- [`CODE_STYLE.md`](CODE_STYLE.md) for code, [`docs/SECURITY.md`](docs/SECURITY.md) for rules S1 to S16. A security rule is never weakened to make a task easier.
- The user's working folder changes only through Apply.
- Only `engine/src/task.rs` decides which state changes are legal. Test the illegal ones.
- Model output, repository files and command output are untrusted data.
- The desktop shell and the CLI hold no business rules. The engine holds no interface code.
- Bound every wait, retry, output and loop.
- Use the design tokens and shadcn/ui parts for interface work.
- Do not claim that a test, command or target passed unless you ran it and saw it.

## Documentation rules
- Change the document that owns the subject, then everything that repeats it, in the same pull request ([index](docs/DOCUMENTATION_INDEX.md)).
- After any change to a document run `powershell -File tools/validate-docs.ps1` and report the result.
- Mark anything the owner has not approved as **Proposed** or **Unresolved**. A proposal is not a decision.
- Say what exists and what is planned. Never mix them.
- Do not delete documents without the owner's approval.
- Do not edit `.agents/`, `.claude/`, `.codex/` or `.opencode/`. They are gitignored third-party tools.

## Required handoff
For each task, report:
- What changed and why.
- Files changed.
- Commands/tests actually run and their results.
- Known limitations and follow-up work.
- Any unimplemented assumptions or decisions requiring owner input.
