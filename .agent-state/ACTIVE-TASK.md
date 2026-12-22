# Active task

```text
Task:       M6 6.5, issue #96
Branch:     feature/96-data-and-diagnostics
Goal:       data is shown and deleted on request; diagnostics hold no content
Done:       M5B 5B.1 to 5B.4 (real task in a Docker container with qwen3:8b on Windows); LF fix (#94); 6.5
Evidence:   on Windows: fmt, clippy -D warnings, test --workspace, typecheck, lint, vitest, build, Playwright, docs validator
Not tested: Podman; the window by hand
Blocked by: nothing
Next:       6.4 contributor files; 6.1 to 6.3 need the owner (money, signing, product name, pass mark)
M5 CI:      passed on the three systems, run 51134400886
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
