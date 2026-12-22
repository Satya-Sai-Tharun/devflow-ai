# Testing

**Status:** target for the new code. The 0.2.0 suites run in CI only when that code changes, until M5 removes it.

## Levels

| Level | Where | Covers | Uses |
|---|---|---|---|
| Unit | Beside the code in `engine/src/` | Transitions, permission, path guard, stream parsing, prices | No I/O |
| Engine | `engine/tests/` | Whole tasks: success, failure, approval, cancel, crash, limits | Real SQLite file, real Git, temporary repositories, the fake provider |
| Provider | `engine/tests/provider_*.rs` | Each protocol | A local HTTP server that replays recorded streams |
| CLI | `cli/tests/` | Arguments, output, exit codes | The real program with the fake provider |
| Interface | `frontend/` with Vitest | Components and state | A fake shell |
| Flow | `frontend/e2e/` with Playwright | First start to Apply, keyboard, accessibility | A fake shell with scripted answers |
| App | Manual list in [`DEPLOYMENT.md`](DEPLOYMENT.md) | The installed app on each system | A real provider |
| Evaluation | `evals/` | Quality with real models | Costs money; run by hand |

## Rules

1. Write the failing test first. Say in the pull request how it failed.
2. No test needs the network, a key, or a program other than Git and the toolchain.
3. No sleeping to wait for something. Wait for the event, with a time limit.
4. Tests of paths, processes and Git run on Windows, macOS and Linux.
5. A bug fix has a test that fails without it.
6. A skipped test is reported as skipped, never as passed.
7. `DEVFLOW_FAKE_SCRIPT` selects the fake provider for the CLI. It exists only in builds with the `fake-provider` feature, which release builds do not have.

## Commands

From the repository root, once M1 has created the workspace:

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm --prefix frontend run lint
npm --prefix frontend test
npm --prefix frontend run e2e -- --trace off
powershell -File tools/validate-docs.ps1
```

## Security scans

The `security` CI job runs gitleaks over the whole history, `cargo audit` on every Rust lockfile and `npm audit` on the web lockfile. Failure rule, accepted by the owner on 2026-12-22: any secret found, any Rust vulnerability advisory, or an npm advisory rated high or critical. Unmaintained Rust crates are only reported. The Python lockfile is not audited, because Python leaves the project in M5.

## A change is ready when

The commands above succeed locally (CI is checked once per milestone, see [`AGENTS.md`](../AGENTS.md#github-workflow)), the behaviour matches the documents or the documents changed with it, and the pull request states what was not tested.
