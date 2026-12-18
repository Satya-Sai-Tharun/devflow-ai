# Repository Review Follow-ups Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development. Do not commit or push: the owner has not authorized it (`AGENTS.md`). Review the working-tree diff instead of commit ranges.

**Goal:** Close what is still open from `docs/reviews/2026-12-18-repository-review.md`.

**Architecture:** The review predates the Rust port, so most findings are fixed or moot. What is left is one Compose change and stale statements in documents. Tasks run in series.

**Tech Stack:** Markdown, Docker Compose, PowerShell validator.

**Spec:** `docs/reviews/2026-12-18-repository-review.md`

## Global Constraints

- Change the authoritative document first (`docs/DOCUMENTATION_INDEX.md` § 2); summarize and link elsewhere.
- Mark a thing decided only when an Accepted ADR says so. Implemented but unapproved behaviour stays **Proposed**.
- Do not edit `.agents/`, `.claude/`, `.codex/`, `.opencode/` or `CLAUDE.md`.
- Do not delete or archive documents.
- Tracked files contain no machine-specific absolute path.

## Triage

| Review item | State on 2026-12-19 |
|---|---|
| 1.1, 1.2, 1.5, 1.8, §2 | Fixed |
| 1.3, 1.6, 1.7, `create_app`, package rename | Moot: the Python backend was replaced |
| 1.4 | Task 1 |
| 1.9 | Workflow exists; needs a push (owner) |
| §3, §4, §5, §6 leftovers | Task 2 |
| Archive old plans, ADRs 0005 and 0009, promote `main` | Owner decisions |

Execution: Task 1 is two lines and is done by the controller; Task 2 goes to one implementer subagent; one reviewer checks the whole diff.

## Review Focus

- A database password containing `#`, `/`, `@` or `%` must not break Compose startup.
- A local `.env` URL still needs a URL-safe or percent-encoded password; the comment must say so.
- A reader must not take a Proposed item as accepted after the edits.

### Task 1: Compose passes the database password outside the URL

**Files:** Modify `compose.yaml`, `.env.example`.

- [ ] Remove `:${POSTGRES_PASSWORD...}` from `DEVFLOW_DATABASE_URL` and add `PGPASSWORD: ${POSTGRES_PASSWORD:?Set POSTGRES_PASSWORD in .env}` to the backend service (SQLx reads `PGPASSWORD`).
- [ ] Reword the `.env.example` comment: the restriction applies to `DEVFLOW_DATABASE_URL` only.
- [ ] Run `docker compose --env-file .env.example config --quiet`; expect exit 0.

### Task 2: Correct stale statements

**Files:** Modify `docs/DATABASE.md`, `docs/AGENT_RUNTIME.md`, `docs/API_CONTRACTS.md`, `docs/THREAT_MODEL.md`, `ARCHITECTURE.md`, `PROJECT_CONTEXT.md`, `PLAN.md`, `.agent-state/CURRENT.md`, `.agent-state/ACTIVE-TASK.md`.

Verify each against `backend/`, `agent/` and `docs/decisions/` before editing.

- [ ] `DATABASE.md`: §3.9 says roles are undecided and the auth tables are only proposed (ADR 0015, 0016, migrations 0003 to 0005); §8 says the baseline migration is empty; approval expiry ownership is marked Proposed (ADR 0015); §12 header, row 10 (ADR 0014) and footer ADR status list.
- [ ] `AGENT_RUNTIME.md` §16: queue (ADR 0002), checkpoint store (ADR 0014) and retention (ADR 0006) are listed as open.
- [ ] `THREAT_MODEL.md` §10: retention (ADR 0006) and approver model (ADR 0015) are answered.
- [ ] `API_CONTRACTS.md` §10: mark only what an Accepted ADR decides.
- [ ] `ARCHITECTURE.md`: §3 omits `agent/` and calls the layout a proposal; §4 lacks authentication and workspace; §12 lists decided items.
- [ ] `PROJECT_CONTEXT.md`: drop the planned `DEVFLOW_PASSWORD_HASH` and `DEVFLOW_CSRF_ENABLED` settings.
- [ ] `PLAN.md` Milestone 2 says no code reads or writes tasks.
- [ ] `.agent-state/`: record HEAD `33a75a5`, migrations, verified facts and this task. Claim only checks actually run.
- [ ] Run `powershell -File tools/validate-docs.ps1`; expect `RESULT: PASS`.
