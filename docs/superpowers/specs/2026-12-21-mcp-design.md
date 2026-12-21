# MCP tools

**Date:** 2026-12-21 · **Milestone:** 7 · **ADR:** 0009 · **Status:** approved by the owner and built on 2026-12-21

## Goal

A task can call tools of MCP servers that the operator listed, through the existing gateway, runner
and approval gate. Nothing a server says widens what is allowed or reaches the instructions.

Not goals: HTTP transport, network access, credentials or environment variables for servers, host
files, MCP resources, prompts or sampling, tool discovery, managing servers from the web app.

## Approaches

- Where a server runs: **in a container with the sandbox limits (owner-chosen)**, or as a host
  process with the operator's rights.
- Approval: **every call (owner-chosen)**, or an opt-out per tool in the configuration.
- Server life: **one container per call (proposed)**, stateless and nothing to clean up; or one per
  task, which keeps server state and needs the sandbox life cycle a second time.
- Protocol client: **a few JSON-RPC messages with the standard library (proposed)**, or the `mcp`
  SDK, a large dependency for three messages.

## Configuration

The runner reads the JSON file named by `DEVFLOW_MCP_CONFIG`; without it, nothing changes.

```json
{
  "servers": {
    "docs": {
      "image": "example/docs-mcp@sha256:<64 hex digits>",
      "command": ["docs-mcp", "--stdio"],
      "tools": {"search": "Search the bundled manuals. Arguments: {\"query\": text}"}
    }
  }
}
```

- Server and tool names match `[a-z0-9_-]{1,32}`. An image must be pinned by digest and already be
  present (`--pull=never`). At most 16 tools in total; a description is at most 500 characters.
- A file that breaks a rule stops the runner at start.
- **The operator writes each description.** The runner never asks a server for `tools/list`, so a
  server cannot put text in front of the model as instructions (SR-14).

## Parts

- **Runner:** `GET /v1/tools` returns the configured names and descriptions. `POST /v1/call` with
  `server.tool` starts `docker run --interactive --rm` with the sandbox flags (no network,
  read-only, user 65534, no capabilities, memory, process and CPU limits, no mounts), sends
  `initialize`, `notifications/initialized` and `tools/call`, and removes the container. A request
  from the server is answered "method not found"; notifications are ignored. Only text content comes
  back; other content is named and dropped; `isError` is an error result. 60 s, 64 KiB of output,
  at most 4 calls at once.
- **Gateway:** the allowed names are the fixed sandbox tools plus the runner's list. Arguments are
  one JSON object of at most 64 KiB with no hidden characters. The server checks its own argument
  types. Every MCP call is consequential. It counts against 5 calls per step and 40 per task, and
  writes the same audit row.
- **Model:** the Ollama reply schema gains the configured names and an `arguments` object; the
  descriptions are listed in the system prompt. The mock model is unchanged.
- **Approval:** the action is `server.tool (N bytes)`, the scope `mcp:server.tool`, and the detail
  the exact arguments as indented JSON. The web app and the CLI already show it as plain text.

## Found while building

A small local model left `arguments` empty when the reply schema listed it last, so it now comes
right after `tool`. An extra prompt line about MCP made it repeat calls, so the names and the form
are in the system prompt only.

## Failures

| Case | Outcome |
|---|---|
| Name not listed, bad arguments | denied and audited; the model may try again within its limits |
| Server exits, answers badly, errs or runs too long | an error result for the model |
| Runner or Docker unreachable, image missing | the task fails `retries_exhausted` |

## What this can and cannot do

A server gets no network, files or secrets, so only self-contained servers are useful: computation,
or data built into the image. A redelivered job can run an approved call again; the container is
discarded, so it has no lasting effect. Resources, secrets or network access would each need their
own design.

## Tests

Gateway and runner with a fake server and fake Docker: unlisted name, bad configuration, oversized
and hidden-character arguments, a server that injects instructions, sends its own request, floods
or hangs. Against real Docker: one call to a stub stdio server, no network, and no container left.
