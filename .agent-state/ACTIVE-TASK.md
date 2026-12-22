# Active task

```text
Task:       none active; M2 tasks 2.1 to 2.5 are merged
Branch:     docs/29-record-m2-ci (status documents only)
Goal:       close out M2
Done:       2.5 merged (#28); M2 CI check
Evidence:   CI run 51054237838 on 876c5a9: engine on Ubuntu, Windows and macOS, security, docs and changes passed
Not tested: a real task's cost against the provider's usage page (needs a real key)
Blocked by: real provider keys, for the checks under Open
Next:       the owner picks the next task
Open:       M2 "Finished when": ask by hand with Anthropic, one other hosted provider and Ollama, and the tests
            with the network off; recordings for four servers (issue #23)
            before M4: newer Claude models refuse a history that was edited while thinking blocks are kept,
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
