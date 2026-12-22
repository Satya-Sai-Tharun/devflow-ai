# Active task

```text
Task:       M2 2.5, issue #27
Branch:     feature/27-prices
Goal:       the cost of a model call, or "unknown"
Done:       code, tests, documents
Evidence:   on Windows: fmt, clippy -D warnings, test --workspace, docs validator
Not tested: a real task's cost against the provider's usage page (needs a real key)
Blocked by: nothing
Next:       the owner decides on the merge; then check CI for M2 (the owner's rule of 2026-12-22)
Open:       M2 "Finished when": ask by hand with Anthropic and one other hosted provider, and the tests with
            the network off; recordings for four servers (issue #23)
            before M4: newer Claude models refuse a history that was edited while thinking blocks are kept,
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
