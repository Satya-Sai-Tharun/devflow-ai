# Active task

```text
Task:       M2 2.4, issue #25
Branch:     feature/25-presets-retries
Goal:       set up a provider in one step, retry what waiting can mend
Done:       code, tests, example, documents
Evidence:   on Windows: fmt, clippy -D warnings, test --workspace; by hand a wrong key (OpenAI, Gemini, OpenRouter,
            Anthropic), an unreachable address, and a reply from a local Ollama
Not tested: an answer from a hosted provider with a real key; a network cable actually pulled
Blocked by: nothing
Next:       the owner decides on the merge; then M2 task 2.5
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
