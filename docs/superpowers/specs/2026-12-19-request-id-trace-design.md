# Request ID from the API to the worker

**Date:** 2026-12-19 · **Requirement:** PR-012 (correlation across API, queue and worker)

## Goal

Given the `X-Request-ID` of a submission, find the task and the worker's log lines for it.

## Approaches

1. **Keep the ID on `tasks.correlation_id` (column already in the schema) and on
   `audit_events.correlation_id`; log it on both sides (chosen).** No migration, no new dependency.
2. OpenTelemetry trace context. Gives spans and timing, but adds an SDK to both processes and a
   collector that nothing here runs yet.

## Design

- The API writes the request's ID on the task it creates, and on the audit row of every submit,
  retry, cancel and approval decision. It logs `task accepted` with the task and request IDs.
- The worker logs the task's ID on the claim and outcome lines of each job, and writes it on its
  own audit rows.
- The ID is the accepted form of `X-Request-ID` (1 to 64 of `A-Z a-z 0-9 - _ .`). A client can
  choose it, so it is for finding records and never for authorization.

## Not included

Metrics, spans, tool-call correlation (no tools exist) and log redaction.
