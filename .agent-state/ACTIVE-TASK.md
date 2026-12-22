# Active task

```text
Task:       M1 1.4, issue #12
Branch:     feature/12-providers-projects-settings
Goal:       storage of providers, projects, command rules and settings
Done:       code, tests, documents
Evidence:   on Windows: cargo fmt --check, clippy -D warnings and test --workspace pass
Not tested: the symlink case of one_folder_is_one_project (Unix) runs only in CI
Blocked by: nothing
Next:       review and merge the pull request; task 1.5 also needs 1.3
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
