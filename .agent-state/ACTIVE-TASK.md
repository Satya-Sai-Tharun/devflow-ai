# Active task

```text
Task:       M5B 5B.1, issue #86
Branch:     feature/86-container-image-setting
Goal:       the container image is saved with the project; nothing runs on this computer in its place
Done:       ADR 0024 accepted (PR #85); 5B.1
Evidence:   on Windows: fmt, clippy -D warnings, test --workspace, typecheck, lint, vitest 57, docs validator
Not tested: the window by hand; a hosted provider with a real key
Blocked by: nothing
Next:       5B.2, running one command inside (its tests need a runtime, on Linux)
Open:       M2 "Finished when" hand checks; issue #23; M5 checks by hand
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
