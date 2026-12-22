# Active task

```text
Task:       M1 1.2, issue #9
Branch:     feature/9-open-database
Goal:       data folder and database opening
Done:       code, tests, CI step removed, documents
Evidence:   on Windows: cargo fmt --check, clippy -D warnings and test --workspace pass
Not tested: Unix-only tests (folder mode, XDG) run only in CI
Blocked by: nothing
Next:       task 1.3 after the pull request is merged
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
