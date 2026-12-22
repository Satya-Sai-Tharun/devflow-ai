# Active task

```text
Task:       M1 1.5, issue #15
Branch:     feature/15-keys-logs
Goal:       keys in the system keychain, and log files without content
Done:       code, tests, documents; reviewed by a second agent and its findings fixed; dev with 1.3 merged in
Evidence:   on Windows: cargo fmt --check, clippy -D warnings, test --workspace and the real keychain test pass
            CI on pull request #16 (4b1d146): all checks but macOS pass, real keychain on Windows; macOS pending
Not tested: the Linux Secret Service; a locked keychain
Blocked by: nothing
Next:       the owner decides on the merge; open question: bind a stored key to its address?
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
