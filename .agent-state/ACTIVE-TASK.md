# Active task

```text
Task:       M1 1.1, issue #7
Branch:     feature/7-workspace-lifecycle
Goal:       Cargo workspace, engine error type and task lifecycle rules
Done:       code, tests, CI job, documents, reviewed once
Evidence:   cargo fmt --check, clippy -D warnings and test --workspace pass on Windows (8 tests);
            backend `cargo test --locked` passes, its database tests ignored
Not tested: CI, macOS, Linux, cargo audit
Blocked by: nothing
Next:       owner reviews and merges the pull request into dev; then task 1.2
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
