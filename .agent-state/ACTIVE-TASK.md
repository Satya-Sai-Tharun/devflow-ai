# Active task

```text
Task:       the remaining milestone tasks, each merged once its local checks pass (the owner, 2026-12-22); now M4 4.8, issue #60
Branch:     feature/60-command-line
Goal:       `devflow run` completes a real task (M4)
Done:       M3 merged and its CI passed on the three systems (PR #44, run 51082676346); M4 4.1 to 4.7 merged
Evidence:   on Windows: fmt, clippy -D warnings, test --workspace, docs validator; on Linux (Docker): test --workspace
Not tested: macOS since M3 (CI runs at the end of M4)
Blocked by: nothing
Next:       the M4 threat model tests, the M4 CI run, then M5
Open:       M2 "Finished when": ask by hand with Anthropic, one other hosted provider and Ollama, and the tests
            with the network off; recordings for four servers (issue #23)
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
