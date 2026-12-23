# Active task

```text
Task:       M6 6.2, issue #104
Branch:     feature/104-release
Goal:       a version tag builds a draft release
Done:       M5B; 6.4; 6.5; 6.1 harness and first local result; 6.2 workflow
Evidence:   on Windows: fmt, clippy -D warnings, test --workspace, typecheck, vitest, tools/release.test.mjs (5), docs validator; Windows and Linux installers built on GitHub
Not tested: installing any installer (the macOS one builds); a tag; Podman; the window by hand; hosted models
Blocked by: nothing
Next:       what the owner decides: code of conduct address, hosted runs; the owner creates the update key, promotion to main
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
