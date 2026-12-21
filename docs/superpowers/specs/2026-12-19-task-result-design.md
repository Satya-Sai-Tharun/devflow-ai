# Task result on the task snapshot

**Status:** Approved by the owner on 2026-12-19.

## Intent
`GET /api/v1/tasks/{task_id}` returns `"result": null` even for a completed task. A client that was not listening to the event stream cannot see the outcome.

## Design
For a `completed` task, `result` is `{"summary", "truncated", "verification": {"status"}}`, read from the stored `task.completed` event. Otherwise it is `null`. `task.snapshot` on the event stream carries the same value.

- Access: whoever can read the task. The stream already sends the summary and verification status to the same readers.
- Only these three fields are copied; nothing else in the stored payload is returned.
- The worker records `truncated` when it cuts the summary at 200 characters.
- The task list never includes `result`.
- Once `prune` deletes a task's events (90 days), `result` is `null` again.

Not built: check counts, `evidence_url` and `artifacts` from the contract's example. Nothing produces them.

## Security check, 2026-12-19
On a running API with a real worker, a second user, forged credentials and a hostile stored summary.

| Attempt | Outcome |
|---|---|
| No credential, forged cookie, forged token | `401`, nothing from the task in the body |
| Another user: read, event stream, list | `404`, `404`, empty list |
| SQL fragment in the task ID | `404` |
| Cross-origin request | No `Access-Control-Allow-Origin` |
| Editing a stored event in the database | Refused: the table is append-only |
| Terminal control characters in the summary | The API passed C1 and text-direction characters through; `devflow` printed them. Fixed: `devflow` escapes them |
| Caching of the response | No `Cache-Control`. Fixed: `no-store` |
| `<script>` in the summary | Returned as JSON text. A future web client must not render it as markup |

Left open: a model can put secrets or prompt text in its summary and nothing redacts it (no redaction layer); anyone with database insert rights can add an event; no request rate limit existed at the time (submissions are limited since 2026-12-19). This was a targeted check, not a penetration test.

## Approaches
1. Read the `task.completed` event (chosen): no migration, no new data, but the result lasts only as long as the events.
2. A result column on `tasks`: outlives events, needs a migration and a retention rule of its own.
3. A separate result endpoint with its own permission: stronger separation, but there is no permission model to hang it on, and the stream already sends the summary.
