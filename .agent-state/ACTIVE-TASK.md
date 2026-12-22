# Active task

```text
Task:       M1 1.3, issue #11
Branch:     feature/11-tasks-events
Goal:       store tasks and their events
Done:       code, tests, documents; dev with task 1.4 merged in
Evidence:   on Windows: cargo fmt --check, clippy -D warnings, test --workspace, validate-docs.ps1
Not tested: macOS: pending, skipped for now by the owner; Ubuntu and Windows pass in CI
Blocked by: nothing
Next:       review and merge the pull request; then task 1.5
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
