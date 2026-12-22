# Documentation index

Each subject has one owner document. Change the owner first, then anything that repeats it, in the same pull request. Prefer a link to a repetition.

## Which document owns what

| Subject | Document |
|---|---|
| First impression | [`README.md`](../README.md) |
| Using the app | [`USER_GUIDE.md`](USER_GUIDE.md) |
| Why, for whom, and what is in 1.0 | [`PRD.md`](../PRD.md) |
| Behaviour, states, limits, command line | [`SPEC.md`](../SPEC.md) |
| Parts, layout, data flow | [`ARCHITECTURE.md`](../ARCHITECTURE.md) |
| Agent loop, tools, providers | [`AGENT_RUNTIME.md`](AGENT_RUNTIME.md) |
| Commands and events between window and engine | [`API_CONTRACTS.md`](API_CONTRACTS.md) |
| Columns and constraints | [`engine/migrations/`](../engine/migrations/0001_initial.sql), explained in [`DATABASE.md`](DATABASE.md) |
| Screens, tokens, wording, accessibility | [`Design-system.md`](../Design-system.md) |
| Security rules | [`SECURITY.md`](SECURITY.md) |
| Threats and accepted risks | [`THREAT_MODEL.md`](THREAT_MODEL.md) |
| Test levels and rules | [`TESTING.md`](TESTING.md) |
| Performance budgets and measurements | [`PERFORMANCE.md`](PERFORMANCE.md) |
| Building and releasing | [`DEPLOYMENT.md`](DEPLOYMENT.md) |
| Order of work | [`PLAN.md`](../PLAN.md) |
| Each task in detail | [`milestones/`](milestones/README.md) |
| Requirement, task, evidence | [`REQUIREMENTS_TRACEABILITY.md`](REQUIREMENTS_TRACEABILITY.md) |
| Reasons for decisions | [`decisions/`](decisions/README.md) |
| Rules for people and agents working here | [`AGENTS.md`](../AGENTS.md) |
| Code conventions | [`CODE_STYLE.md`](../CODE_STYLE.md) |
| Orientation and glossary | [`PROJECT_CONTEXT.md`](../PROJECT_CONTEXT.md) |
| What is true right now | [`.agent-state/CURRENT.md`](../.agent-state/CURRENT.md) |
| The task in progress | [`.agent-state/ACTIVE-TASK.md`](../.agent-state/ACTIVE-TASK.md) |

`CLAUDE.md`, `GEMINI.md` and `.github/copilot-instructions.md` point to `AGENTS.md` and add no project rules.

## History, not guidance

Kept as they were written. Do not build from them and do not update them:

- [`superpowers/`](superpowers/README.md): plans and designs of version 0.2.0.
- [`reviews/`](reviews/2026-12-18-repository-review.md): reviews from 2026-12-18.
- `openapi.json`: the 0.2.0 HTTP API, removed in M5.

## If documents disagree

1. The owner's latest explicit decision.
2. Security rules.
3. The owner document in the table above.
4. Everything else.

If it is still unclear, stop and ask.

## Writing rules

- Say whether something exists. "Target" is not built. Never describe a plan as a fact.
- Name the test or the dated check behind a claim that something works.
- Mark an undecided matter **Proposed** or **Unresolved**.
- Do not delete a document without the owner's approval.

## The check

```powershell
powershell -File tools/validate-docs.ps1
```

It also runs in CI and in the commit hook. It finds broken links, unbalanced code fences, broken diagrams, unsupported claims, missing decision statuses, missing task states, an unknown commit in `CURRENT.md`, absolute paths and wrong line endings. It cannot tell whether a document is right.
