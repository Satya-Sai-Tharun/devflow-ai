# Active task

```text
Task:       M2 2.3, issue #23
Branch:     feature/23-openai-compatible
Goal:       the same neutral replies from any OpenAI-compatible server
Done:       code, tests, example, documents
Evidence:   on Windows: cargo fmt --check, clippy -D warnings, test --workspace; ask example against a local Ollama
Not tested: OpenAI, Gemini, OpenRouter and LM Studio (fixtures written from documentation, not recorded); real Anthropic
Blocked by: keys for hosted providers, for the recordings
Next:       M2 task 2.4
CI:         by the owner's rule of 2026-12-22, checked once for M2, after its last task
Open:       before M4: newer Claude models refuse a history that was edited while thinking blocks are kept,
            and compaction (AGENT_RUNTIME.md section 5) edits it
```

**Left for the owner:** require `engine (ubuntu-latest)`, `engine (windows-latest)` and `engine (macos-latest)` once they reach `main`. The single check `engine` no longer exists.

## Template for the next task

```text
Task:       milestone and number
Branch:
Goal:       one sentence
Done:       steps finished
Evidence:   commands run and their results
Not tested:
Blocked by:
Next:
```

Replace the content for each task. Git keeps the old text.
