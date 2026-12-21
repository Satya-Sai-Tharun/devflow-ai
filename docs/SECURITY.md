# Security Baseline

This is a design baseline, not a claim that controls are already implemented or independently audited.

**Scope of this document vs [`THREAT_MODEL.md`](THREAT_MODEL.md):** this file is the concise baseline and review checklist. [`THREAT_MODEL.md`](THREAT_MODEL.md) is authoritative for the full analysis — assets, trust boundaries, STRIDE and AI-specific threats, the 25 testable security requirements (`SR-01`…`SR-25`), and the threat-to-test plan. Where this checklist is terse, the threat model carries the reasoning and the verification method. Neither document may weaken the other.

## Identity and authorization
- Authenticate every non-public API endpoint.
- Authorize every task read, event stream, cancellation, approval, and result access against the caller and tenant/project boundary.
- Do not rely on opaque task IDs as authorization.
- Rate-limit task submission and sensitive actions.


**Retention and erasure (ADR 0006, accepted 2026-12-18):** windows are in [`DATABASE.md`](DATABASE.md) §9.2. Raw prompts and model replies are not stored. An erasure removes the person and the content but keeps the anonymised approval fact. A manual `devflow-api prune` enforces the windows and `devflow-api erase` removes a user or a task on request ([`DATABASE.md`](DATABASE.md) §9.3); nothing schedules either.

**Sign-in (ADR 0016):** Argon2id password hashes, hashed server-side session tokens, hashed personal access tokens scoped `read` or `write` and at most 90 days old, lockout after 5 failures, and workspace-scoped queries. There is no rate limit by network address, no token or password rotation, and no independent security review: the reviews so far were run by the coding agent.

## Secrets and data handling
- Keep provider keys, database credentials, and tokens outside source control.
- Use environment variables for local development and a secret manager for deployed environments.
- Provide `.env.example` with placeholders only; never copy real values.
- Redact secrets and sensitive payloads from logs.
- Define retention and deletion behavior for prompts, repository content, checkpoints, results, and audit events before production.

## Agent and tool boundaries
- Treat model output, user prompts, repository files, retrieved documents, and tool output as untrusted.
- Deny tool access by default; use explicit allowlists and least privilege.
- Validate tool names and arguments against schemas.
- Enforce timeouts, output limits, concurrency limits, and filesystem/network restrictions.
- Run shell or repository-modifying operations in a restricted sandbox, not with unrestricted host privileges.
- MCP servers are privileged integrations: review their identity, permissions, transport, credentials, and allowed methods. As built, a server is a digest-pinned image the operator lists, reached over stdio in a container with no network, files or secrets; only `tools/call` of a listed tool is sent, and a person approves each call.
- Require human approval for configured consequential actions; record actor, decision, timestamp, and scope.
- Retrieved content can inform a decision but cannot grant permissions or override system policy. As built, `search_files` reads only the task's own workspace, needs no approval, changes nothing, and returns at most 16 KiB wrapped as untrusted data.

## API and worker safety
- Validate request size, content type, parameters, and payload shape.
- Apply task ownership checks to SSE connections and reconnects.
- Use explicit cancellation semantics; do not imply that a cancellation request means execution has already stopped.
- Design retries and duplicate delivery for idempotency.
- Bound worker concurrency, execution duration, model/tool spend where possible, and result sizes.
- Protect health and operational endpoints appropriately.

## Web app
- The API serves the exported files with a content security policy: scripts from the same origin plus, on each page, the hashes of that page's own inline scripts as the build lists them, no framing, no plugins (`backend/src/web.rs`, `backend/tests/web.rs`). Inline styles and style elements are refused.
- Any request other than `GET`, `HEAD` or `OPTIONS` that a browser marks as coming from another origin is refused with `403`: `Sec-Fetch-Site` must be `same-origin` or `none`, or, from a browser without it, `Origin` must match `Host`. This is the cross-site request forgery control, alongside the `SameSite=Strict` cookie (`backend/src/http.rs`).
- A `viewer` is not shown the prompt of a task someone else submitted.
- Paths under `/api/` never fall back to a page. HSTS belongs to whatever terminates TLS.

## Native clients
- Grant the smallest Tauri capability set; no shell or unrestricted filesystem access from the web view.
- Set a strict content security policy and load no remote code into the app.
- Keep tokens in the operating system keychain or keystore, never in web storage.
- Treat deep links as untrusted input.
- Verify signatures on updates.

## Audit and incident readiness
- Record security-relevant decisions and tool invocations with correlation IDs.
- Avoid storing raw sensitive content in audit records unless justified and governed.
- Keep enough event history to investigate failures and approvals.
- Define incident response, credential rotation, and data deletion procedures before production use.

## Security review checklist

Each item maps to a testable requirement in [`THREAT_MODEL.md`](THREAT_MODEL.md). All items remain **unchecked** because each checklist item covers broader product controls than are built. Local tests give partial evidence for authentication, workspace authorization, approval decisions and secret-safe configuration errors; tool restrictions, sandboxing and most resource limits are not built. See [`REQUIREMENTS_TRACEABILITY.md`](REQUIREMENTS_TRACEABILITY.md) for partial evidence status.

- [ ] Authentication and authorization tests cover task and SSE access. → `SR-01`, `SR-02`, `SR-03`
- [ ] Secrets are absent from tracked files and logs. → `SR-15`
- [ ] Tools are deny-by-default and permission-scoped. → `SR-05`, `SR-06`, `SR-07`
- [ ] Sandbox restrictions are tested. → `SR-10`, `SR-24`
- [ ] Approval gates cannot be bypassed through alternate API/CLI paths. → `SR-11`, `SR-25`
- [ ] Request, execution, concurrency, and output limits are enforced. → `SR-08`, `SR-12`, `SR-13`, `SR-18`
- [ ] Retention and deletion policy is documented. → `SR-23`

For every item, the corresponding row in [`REQUIREMENTS_TRACEABILITY.md`](REQUIREMENTS_TRACEABILITY.md) must link to real evidence before it is checked.
