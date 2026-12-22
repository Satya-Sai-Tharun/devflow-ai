# Active task

```text
Task:       M3, all of it (the owner, 2026-12-22); now 3.6, issue #41
Branch:     feature/41-changes (on top of feature/39-commands)
Goal:       the engine works in its own copy and brings the result back
Done:       3.1 merged; 3.2 to 3.6 code, tests, documents; 3.3, 3.5 and 3.6 reviewed, findings fixed
Evidence:   on Windows: fmt, clippy -D warnings, test --workspace, docs validator; on Linux (Docker): the engine tests
Not tested: macOS; Linux clippy (CI runs at the end of M3)
Blocked by: nothing
Next:       the owner approves the merges of #34, #36, #38, #40, #42, in that order; then CI for M3
Open:       M2 "Finished when": ask by hand with Anthropic, one other hosted provider and Ollama, and the tests
            with the network off; recordings for four servers (issue #23)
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
