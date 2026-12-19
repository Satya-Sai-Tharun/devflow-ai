# Web Screens Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Every screen of the web app working against the real API and worker.

**Architecture:** Client components in the static export call the API on the same origin through one small `fetch` wrapper; the task page reads the snapshot and follows the event stream with `EventSource`. Logic lives in `frontend/lib/` as plain functions with unit tests; flows are tested in a browser against PostgreSQL, the API and the worker.

**Spec:** [`Design-system.md`](../../../Design-system.md) §§ 2, 3, 8, 9, 10; [`../../API_CONTRACTS.md`](../../API_CONTRACTS.md) § 4.

**Branches (owner, 2026-12-19):** work collects on `feature/frontend` (from `dev`), with one short branch per task merged back into it. Nothing is merged into `dev` or pushed until the owner has checked the whole UI. The owner was away and asked for recommended choices instead of questions; they are listed below.

## Global Constraints

- Server text is rendered as React text, with control and text-direction characters removed. No `dangerouslySetInnerHTML`, Markdown or links made from it.
- No secret or prompt in storage, the URL or logs.
- Tokens only, no raw colours. Touch targets at least 44 px. Every async surface has loading, empty and error states.
- No commit on `dev` or `main`, no push.

## Choices made without the owner

- Native `<dialog>`, inputs and buttons styled with the tokens, instead of shadcn/ui: fewer dependencies for the same behaviour. Cost if wrong: swap the small components in `frontend/components/`.
- The API returns `prompt`, `prompt_preview` (200 characters) and `terminal_reason` (`Design-system.md` § 12). The caller's role is not added: the UI shows actions and handles `403` inline.

## Review Focus

- A `next` value after sign-in that points off the site.
- A response that is not the JSON envelope (proxy error page, network down): a readable error, no crash.
- Double press on Start task, Retry or Approve: one effect.
- An approval that expires or changes while the panel is open.
- A stream that drops, expires or is refused: the page keeps the last state and recovers.

## Tasks

1. **API fields** — `prompt` and `terminal_reason` in the task snapshot, `prompt_preview` in list items, `Cache-Control: no-store` on the list. Tests in `backend/tests/tasks_api.rs`.
2. **Client and sign-in** — `lib/api.ts` (request, error envelope, `401` redirect), `lib/next-path.ts`, `lib/text.ts`, small components, `/sign-in/`, sign out. Browser test setup: migrate, create a user, start the worker.
3. **Tasks and new task** — `/` with refresh, load more, approval banner; `/new/` with counter, idempotency key, rate-limit countdown.
4. **Task page** — snapshot, event stream, connection indicator, result, failure, timeline, cancel, retry.
5. **Approval panel** — facts, agent summary, reason, approve and reject, expiry.
6. **Access tokens** — list, create with the secret shown once, revoke.
7. **Quality** — accessibility pass, keyboard shortcuts, size record, documents, CI, whole-branch review.

Each task: failing test first, then code, then `npm test`, `lint`, `build`, `typecheck` and the browser tests.
