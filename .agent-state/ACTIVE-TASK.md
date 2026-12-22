# Active task

```text
Task:       M5B 5B.3, issue #90
Branch:     feature/90-tasks-in-containers
Goal:       tasks of a project with an image run everything in it
Done:       5B.1 to 5B.3
Evidence:   on Windows with Docker: fmt, clippy -D warnings, test --workspace, the container tests (13), docs validator
Not tested: Podman; a Linux host (CI runs the container tests there); a real model in a container
Blocked by: nothing
Next:       5B.4, the window, command line and documents; then the M5B CI run
M5 CI:      passed on the three systems, run 51134400886 (macOS on the second try)
Open:       M2 "Finished when" hand checks; issue #23; M5 checks by hand; task images left by deleted projects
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
