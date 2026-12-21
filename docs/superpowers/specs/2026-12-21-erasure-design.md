# Data erasure (SR-23)

**Status:** Approved by the owner on 2026-12-21 and built.

## Intent

An operator can permanently remove a person, or one task, on request. The anonymised decision
facts stay ([ADR 0006](../../decisions/0006-data-retention-and-privacy.md)). `devflow-api prune`
only covers age; nothing erases today.

## Owner decisions (2026-12-21)

- Scope: one user, or one task. Not a whole workspace.
- Erasing a user deletes the tasks they created, also in shared workspaces.

## Commands

```text
devflow-api erase user <username> [--apply]
devflow-api erase task <task_id> [--apply]
```

Without `--apply` it is a dry run that prints a count per table and changes nothing. There is no
HTTP endpoint.

## Approaches

1. **Keep the `users` row as an anonymous placeholder (chosen).** Username, display name and
   password hash are overwritten and the account is deactivated. Audit rows keep pointing at a row
   that names nobody, so audit history needs no rewrite and no foreign key changes.
2. **Delete the `users` row and null every reference.** Rejected: references must become nullable,
   the approval check constraint requires `decided_by` for a decision, and audit rows would have to
   be updated.

## Erasing a task

The task's whole retry chain goes with it, because each retry carries the same prompt. In one
transaction: delete the LangGraph checkpoint rows for those tasks, then the `tasks` rows
(attempts, transitions, steps, approvals, events, outbox, idempotency keys and model calls
cascade). `audit_events` rows stay; they hold identifiers and digests, no content.

## Erasing a user

In one transaction:

1. Erase every task the user owns, and others' retries of them. A task of another person that the
   user only retried stays.
2. In other people's tasks, clear the free text the user typed: approval `decision_reason`, and
   the reason on cancellations and rejections in `task_events`.
3. Delete sessions, access tokens, native sign-in codes, idempotency keys and workspace
   memberships.
4. Delete workspaces the user owns that have no other member and no remaining task. Rename any
   other they own to `erased`; it keeps the placeholder as owner.
5. Overwrite the `users` row: username `erased-<public_id>`, display name `erased`, an unusable
   password hash, `is_active = false`.

Step 2 updates an append-only table. A migration lets its trigger pass only when the transaction
has set `devflow.erasure`. This guards against mistakes, not against a database owner.

## Safety

- Refuses, naming the tasks, while any task in scope is `running`. Cancel it or wait.
- Refuses an unknown username or task ID. A second run for an erased user finds no such username.
- One `audit_events` row, `erasure.applied` (actor `system`), records the scope, the public ID and
  the counts, never the username or content.
- ponytail: one transaction per erasure, not the batches of `DATABASE.md` § 9.3. A single user is
  small; batch it if a run ever reaches the statement timeout.

## Limits

- Database backups and already written logs are not changed.
- The placeholder keeps its random `public_id`, so events can still be grouped to one unnamed
  person.
- An operator who must erase a sole workspace owner leaves shared workspaces without an active
  owner.
- Legal hold stays an unresolved decision.

## Tests

On PostgreSQL, in `backend/tests/erasure.rs`: a dry run changes nothing; a task erase removes the
retry chain and checkpoints and keeps audit rows; a user erase leaves no username, prompt, answer
or typed reason anywhere, leaves other users' tasks, blocks sign-in and tokens; a running task is
refused; the append-only trigger still rejects an ordinary update.

## Documents to update when built

`DATABASE.md` § 9.3, `SECURITY.md`, `THREAT_MODEL.md` (SR-23), `REQUIREMENTS_TRACEABILITY.md`,
ADR 0006 status note.
