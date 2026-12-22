# Active task

```text
Task:       M3 3.1, issue #31
Branch:     feature/31-git-inspect
Goal:       run Git safely and read what a folder holds
Done:       code, tests, documents
Evidence:   on Windows: fmt, clippy -D warnings, test --workspace, docs validator
Not tested: Linux and macOS (CI runs at the end of M3)
Blocked by: nothing
Next:       the owner decides on the merge; then M3 3.2
Open:       content filters (filter.*.clean) still run in `git status` (M3 3.1, S13); the owner decides
            M2 "Finished when": ask by hand with Anthropic, one other hosted provider and Ollama, and the tests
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
