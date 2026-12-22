# Active task

```text
Task:       issue #17, follow-up to M1 1.5
Branch:     fix/17-bind-key-address
Goal:       a key saved for one address is never returned for another
Done:       code, tests, documents
Evidence:   on Windows: cargo fmt --check, clippy -D warnings, test --workspace, the real keychain test pass
            CI on the pull request: see it; macOS pending
Not tested: the Linux Secret Service; a locked keychain
Blocked by: nothing
Next:       the owner decides on the merge; then M2 task 2.1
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
