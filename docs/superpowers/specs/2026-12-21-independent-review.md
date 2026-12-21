# Security and recovery review by a separate agent (2026-12-21)

**Reviewer:** a new coding agent with no memory of the implementation, reading the code only. It ran no tests or containers. This is not a human audit or a penetration test.

It reported no critical findings, 2 important and 6 minor.

| # | Severity | Finding | Outcome |
|---|---|---|---|
| 1 | Important | Unlimited concurrent sign-ins could exhaust memory through Argon2id | Fixed: 4 checks at once, `429` after 5 s |
| 2 | Important | A full sandbox runner failed tasks for good | Fixed: the job is tried again later, within the task deadline |
| 3 | Minor | Erasure left an erased task's sandbox running | Fixed: migration `0016` |
| 4 | Minor | Erasure could leave checkpoints with no task | Fixed: the sweep removes them |
| 5 | Minor | A worker outage over 30 minutes fails waiting work | Kept: the deadline counts time in `running` across attempts (owner decision, 2026-12-19) |
| 6 | Minor | A tool call with a lost reply was not audited | Fixed |
| 7 | Minor | Some characters that render as nothing passed the approval screen check | Fixed; emoji variation selectors are now refused too |
| 8 | Minor | A `viewer` reads results but not prompts | Kept: decided in ADR 0016 |

Also noted as already known: the API and worker connect as the PostgreSQL superuser and `audit_events` accepts `DELETE` (SR-22), and there is no rate limit by address.

**Checked by the reviewer and found sound:** session and token handling, desktop and CLI sign-in, workspace isolation, approval binding and replay, sandbox and MCP container settings, leases and recovery, upload limits, secret handling and web security headers.

**Not checked:** runtime behaviour, dependency vulnerabilities, most frontend screens, git history for secrets, TLS and production deployment.
