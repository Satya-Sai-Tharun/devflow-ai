# Active task

```text
Task:       M1 1.5, issue #15
Branch:     feature/15-keys-logs
Goal:       keys in the system keychain, and log files without content
Done:       code, tests, documents
Evidence:   on Windows: cargo fmt --check, clippy -D warnings, test --workspace and the real keychain test pass
            CI on pull request #16: all checks pass, real keychain on Windows and macOS
Not tested: the Linux Secret Service; a locked keychain
Blocked by: nothing
Next:       review by a second session, then the owner decides on the merge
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
