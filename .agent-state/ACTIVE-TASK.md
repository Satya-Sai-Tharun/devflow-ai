# Active task

```text
Task:       M6 6.1, issue #102
Branch:     feature/102-evals
Goal:       the agent is measured with hidden checks, within a cost limit
Done:       M5B; 6.4; 6.5; 6.1 harness and 20 tasks
Evidence:   on Windows: fmt, clippy -D warnings, test --workspace, evals/test_run.py (6), run.py --verify (20 of 20), docs validator
Not tested: Podman; the window by hand; hosted models
Blocked by: nothing
Next:       first local result (evals/results); 6.2 release workflow without tagging; hosted runs, signing, names, pass mark are the owner's
M5 CI:      passed on the three systems, run 51134400886
Open:       M2 "Finished when" hand checks; issue #23; M5 checks by hand
```

**Left for the owner:** require `engine (ubuntu-latest)`, `engine (windows-latest)` and `engine (macos-latest)` once they reach `main`. The single check `engine` no longer exists.

## Template for the next task

```text
Task:       milestone and number
Branch:
Goal:       one sentence
Done:       M5B; 6.4; 6.5; 6.1 harness and 20 tasks
Evidence:   on Windows: fmt, clippy -D warnings, test --workspace, evals/test_run.py (6), run.py --verify (20 of 20), docs validator
Not tested:
Blocked by:
Next:
```

Replace the content for each task. Git keeps the old text.
