# Active task

```text
Task:       M2 2.2, issue #21
Branch:     feature/21-anthropic
Goal:       stream a reply with tools through Anthropic, with known errors
Done:       code, tests, example, documents
Evidence:   on Windows: cargo fmt --check, clippy -D warnings, test --workspace pass
Not tested: a real key (cargo run -p devflow-engine --example ask -- anthropic "Say hello"); CI: see the pull request
Blocked by: nothing
Next:       the owner decides on the merge; then M2 task 2.3
Open:       before M4: newer Claude models refuse a history that was edited while thinking blocks are kept,
            and compaction (AGENT_RUNTIME.md section 5) edits it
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
