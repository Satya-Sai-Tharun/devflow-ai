# Active task

```text
Task:       M5B 5B.2, issue #88
Branch:     feature/88-run-in-container
Goal:       one command runs inside a container, ADR 0024 points 2, 4, 7 and 8
Done:       5B.1; 5B.2
Evidence:   on Windows with Docker: fmt, clippy -D warnings, test --workspace, the container tests (9), docs validator
Not tested: Podman; a Linux host (CI runs the container tests there); the window by hand
Blocked by: nothing
Next:       5B.3, setup with network and keeping what it installed; then 5B.4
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
