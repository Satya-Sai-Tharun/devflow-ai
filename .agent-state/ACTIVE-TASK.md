# Active task

```text
Task:       M2 2.1, issue #19
Branch:     feature/19-neutral-types
Goal:       neutral provider types and a scripted fake provider
Done:       code, tests, documents
Evidence:   on Windows: cargo fmt --check, clippy -D warnings, test --workspace pass
Not tested: CI on the pull request: see it
Blocked by: nothing
Next:       the owner decides on the merge; then M2 task 2.2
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
