# 0015. Workspace roles, cancellation, approval expiry and event sequencing

- **Status:** **Superseded** by [0020](0020-sqlite-storage.md), 2026-12-22
- **Date:** 2026-12-18
- **Deciders:** project owner
- **Supersedes / Superseded by:** resolves the workspace-roles item ADR 0003 left open
- **Related requirements:** PR-003, PR-006
- **Related documents:** `docs/DATABASE.md`, `docs/API_CONTRACTS.md` §7, ADRs 0002, 0003, 0010

> **Owner decision (2026-12-18):** Accept the four proposals in [`docs/reviews/2026-12-18-architecture-gaps.md`](https://github.com/Satya-Sai-Tharun/devflow-ai/blob/v0.2.0/docs/reviews/2026-12-18-architecture-gaps.md) set out below.

## Context

The Milestone 2 task tables depend on four points that earlier records left open.

## Decision

1. **Workspace roles** are `owner`, `member` and `viewer`. Only `owner` and `member` may approve or reject.
2. **Cancellation:** the API cancels `queued`, `blocked` and `needs_approval` tasks itself, in the request transaction. Only `running` tasks wait for the worker to confirm.
3. **Approval expiry:** the worker runs a periodic query that moves overdue approvals to `failed` (`approval_expired`) in one transaction.
4. **Events:** only stored events take a sequence number. Progress events have no `seq` and no SSE `id`, are not stored, and may be dropped.

## Alternatives considered

None recorded beyond the proposals themselves.

## Consequences

- A client that reconnects does not replay progress; it reads the task snapshot.
- If the worker is down, approvals are not marked expired until it returns. An overdue approval must still be refused when a decision arrives.
- What a `viewer` or `member` may do beyond approving, such as submitting and cancelling, is not decided here.

## Verification

None yet: no workspace, approval, task or event tables exist.
