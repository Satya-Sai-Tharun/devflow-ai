# Active task

```text
Task:       M5B 5B.4, issue #92
Branch:     feature/92-container-window
Goal:       containers in the window, the command line and the documents
Done:       5B.1 to 5B.4
Evidence:   on Windows with Docker: fmt, clippy -D warnings, test --workspace, the container tests (14), typecheck, lint,
            vitest 58, build, Playwright 27, docs validator
Not tested: Podman; a Linux host; the window by hand
Blocked by: nothing
Next:       the M5B CI run; "Finished when" of M5B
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
