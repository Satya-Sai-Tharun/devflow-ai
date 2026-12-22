# 0018. Built-in coding agent with the user's own API key

- **Status:** **Accepted** by the project owner, 2026-12-22
- **Date:** 2026-12-22
- **Deciders:** project owner
- **Supersedes:** 0005

## Context

ADR 0005 allowed only a mock model and local Ollama. The agent answered prompts and could run Python in an empty container. The owner wants people to add their own API key and finish real work.

## Decision

1. DevFlow has its own coding agent. It reads a repository, edits files, runs commands and repairs failing checks.
2. Users bring their own key. DevFlow never supplies, proxies or resells model access.
3. Two wire protocols cover the supported providers: the Anthropic Messages API, and OpenAI-compatible chat completions for OpenAI, Gemini, OpenRouter, Ollama, LM Studio and any other compatible address.
4. Keys are kept in the operating system keychain. They are never in the database, a log, a prompt or the environment of a command.
5. Every task has a token limit, and a cost limit when the model's price is known. Reaching a limit pauses the task; the user decides whether to go on.
6. Tests and CI use a scripted fake provider and make no network calls.

## Alternatives considered

- **Drive other agents** such as Claude Code or Codex. Useful sooner, but users must install them first and DevFlow inherits their behaviour. Not planned; it needs a new decision.
- **One adapter per provider.** More code for the same result while most providers accept a compatible format.

## Consequences

- The quality of the agent is ours to build and measure ([M6](../milestones/M6-release.md) task 6.1).
- Repository content is sent to the chosen provider. The app says so before the first task.
- Provider formats change, so each adapter is tested against recorded responses and checked by hand before a release.

## Verification

[M2](../milestones/M2-providers.md) and [M4](../milestones/M4-agent.md).
