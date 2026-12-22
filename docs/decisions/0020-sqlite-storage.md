# 0020. SQLite as the local database

- **Status:** **Accepted** by the project owner, 2026-12-22
- **Date:** 2026-12-22
- **Deciders:** project owner, on an agent's recommendation
- **Supersedes:** 0002, 0008, 0011, 0015

## Context

PostgreSQL is a server that someone has to install, secure and migrate. A desktop app needs a file.

## Decision

1. One SQLite file in the app's data folder, in WAL mode, opened through SQLx.
2. The app applies migrations when it opens the database. It copies the file first when a migration is pending.
3. IDs are UUIDv7 text. Times are Unix milliseconds in UTC. Tables are `STRICT`.
4. There is no outbox. A task row is the job: an engine claims it by writing its `runner_id` in one statement, and refreshes a heartbeat while it works.
5. The desktop app and the CLI may have the file open at once. Every write by a runner names its `runner_id`, so a runner that lost its claim changes nothing.

The schema is [`engine/migrations/0001_initial.sql`](../../engine/migrations/0001_initial.sql), explained in [`DATABASE.md`](../DATABASE.md).

## Alternatives considered

- **Embedded PostgreSQL.** Keeps the migrations, but ships and supervises a database server on every computer.
- **JSON files.** Simple until two processes write, or a crash lands in the middle of a write.

## Consequences

- Data from 0.2.0 is not carried over. It was development data in a database few people have.
- One writer at a time. Writes are short, and model output is saved per turn, not per token.

## Verification

[M1](../milestones/M1-engine.md) tasks 1.2 and 1.3, including two processes on one file.
