# Next session: real models, tool sandbox, native apps

Start Claude Code in the repository root and say: `Read NEXT_SESSION_PROMPT.md and do what it says.`

This file is a work order, not a source of truth. `AGENTS.md`, the documents it lists and the
ADRs win over anything written here. Delete this file once the work is done.

## Owner decisions (edit before running)

The defaults are the previous session's recommendations. None is approved until the owner keeps or
changes it here. **Ask me to confirm this table before you write code, then record each confirmed
answer in the ADR it belongs to.**

| # | Question | Default | ADR |
|---|---|---|---|
| 1 | Model providers | Local only, through Ollama. Hosted providers stay disabled | 0005 |
| 2 | Hosted spend limit | None needed while hosted is disabled | 0005 |
| 3 | Local model | One that fits 8 GB of GPU memory; measure before choosing | 0005 |
| 4 | Sandbox | One container per task: read-only base, one workspace mount, non-root, no host socket, all capabilities dropped | 0009 |
| 5 | Sandbox network | None. The model runs outside the sandbox | 0009 |
| 6 | What needs human approval | Every file write and every command; reads inside the workspace do not | 0009 |
| 7 | Untrusted third-party code | Out of scope | 0009 |
| 8 | Sandbox ceilings | 60 s per tool call, 512 MB memory, 64 processes, 64 KiB of captured output | 0009 |
| 9 | Native sign-in | The ADR 0012 proposal: bearer tokens in the OS keychain, issued by a sign-in that ends in a short-lived one-time code | 0012 |
| 10 | Native platforms | Windows first. macOS, Android and iOS only after it works | 0012 |

## Where things stand (2026-12-19)

- `dev` holds the Rust API, Python LangGraph worker, Rust CLI and Next.js web app. `main` is behind.
- The only model is `MockModel` in `agent/devflow_agent/graph.py`. No tool exists and nothing runs
  agent commands.
- No Tauri shell and no native sign-in.
- The previous machine had an NVIDIA RTX 5050 Laptop GPU (8 GB), 15 GB of RAM, Windows 11, Rust
  1.100.1 and Node 24. Ollama and the Tauri CLI were not installed. Check this machine again.

## The work, in this order

Each part is its own design, plan and set of feature branches. Finish and merge one into `dev`
before starting the next. Brainstorm the design with me first; for security-relevant choices,
do not pick a default silently.

### 1. Real models (ADR 0005, Milestone 5)

- Add one Ollama adapter behind the existing `Model` protocol. The mock stays the default, and the
  whole test suite must keep running with no network access.
- Treat model output as untrusted data. It never grants a permission or skips an approval.
- Enforce per-call output caps, per-task token and step caps, a deadline, bounded retries and a
  limit on concurrent model calls. Record provider, model, tokens, duration and outcome per attempt.
- Do not log prompts or replies, and do not store them beyond what ADR 0006 allows.
- Ask before installing Ollama or downloading a model, and say how large the download is.
- Done when a task runs end to end on the local model, and a model that is missing, slow or returns
  nonsense ends the task in an honest failed state.

### 2. Tool sandbox (ADR 0009, Milestone 7)

- Tool gateway first: explicit registry, deny by default, schema-checked arguments, size and time
  limits, an audit row per call. Then the container that runs side effects.
- Start with the smallest tool set: read a file, write a file, run one allowlisted command.
- The worker must not get the host Docker socket without an explicit decision from me, since that
  is root on the host. Propose how sandboxes are started before building it.
- Write tests that try to break out: path traversal, symlinks, network access, resource limits,
  and a prompt-injected file that asks for more permission. Run a security review before merging.
- Done when every item under "Verification" in ADR 0009 has a test that passes.

### 3. Desktop app (ADR 0012, Milestone 4)

- Tauri 2 shell in `frontend/src-tauri/` around the existing static export. Keep the web build
  working.
- Design native sign-in before the shell calls the API: requests go from the Rust side, tokens go in
  the OS keychain, nothing secret in web storage. The API keeps refusing cross-origin changes.
- Signing, store releases and auto-update are not part of this work.
- Done when sign-in, task list, new task, live task and approval work on Windows.

## Rules for this work

- Read `AGENTS.md` and `.agent-state/CURRENT.md` first. Check `git status` and `git log`.
- Feature branches from `dev`, test first, merge into `dev` locally when green. Delete the merged
  branch. Keep `feature/frontend`.
- Do not push, merge into `main`, publish or deploy unless I ask.
- Never delete or reset the Docker volume `devflow-ai_devflow-postgres`; it holds real data. Use
  throwaway containers for tests and remove only the ones you started.
- Never print passwords or tokens.

## Checks before each merge

- `backend/`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test -- --include-ignored`. `DATABASE_URL` points at a throwaway server's `postgres`
  database; `DEVFLOW_DATABASE_URL` at an empty database whose name ends in `_test`.
- `cli/`: the same three.
- `agent/`: `uv run ruff format --check`, `uv run ruff check`, `uv run pyright`, `uv run pytest`,
  with `DEVFLOW_DATABASE_URL` at a throwaway database that already has `backend/migrations`
  applied. On an empty database one checkpoint test fails.
- `frontend/`: `npm ci`, `npm run lint`, `npm test`, `npm run build`, `npm run typecheck`,
  `npm run e2e -- --trace off` with `DEVFLOW_E2E_DATABASE_URL` at another throwaway database.
- After documentation changes: `powershell -File tools/validate-docs.ps1`.
- After an API change: regenerate `docs/openapi.json` (`DEVFLOW_WRITE_OPENAPI=1 cargo test --test
  openapi`), then `npm run types`.
