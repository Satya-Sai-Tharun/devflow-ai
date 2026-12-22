# Performance

This document is authoritative for performance budgets.

**Status:** the budgets are targets for 1.0 and only worktree creation has been measured against them.

## Budgets

| What the user feels | Target |
|---|---:|
| App start to a usable window, p95 | < 2 s |
| Any command that reads local data, p95 | < 50 ms |
| Start pressed to task visible, p95 | < 200 ms |
| Worktree ready, repository of 10,000 files, without setup | < 5 s |
| Diff of 100 changed files shown | < 500 ms |
| Delay DevFlow adds between model turns, p95 | < 100 ms |
| Cancel pressed to everything stopped, p95 | < 2 s |
| Memory, idle, all processes | < 300 MB |
| Installer size | < 30 MB |
| Interaction to Next Paint | <= 200 ms |

Model time, command time and DevFlow's own time are always reported separately.

## How to keep them

- Send one `text_delta` per 50 ms at most, joined, and render at most once per frame.
- Load the diff file by file. Show the first 2,000 lines of a file and offer the rest.
- Virtualise the activity list above 200 rows.
- Save per turn, not per token.
- Measure before optimising.

## Recording a measurement

State the system, hardware, version, workload, number of runs, whether it was a warm start, p50, p95, and the exact command. One run is not a result.

## Worktree creation, engine, 2026-12-22

| | |
|---|---|
| System | Windows 11 (10.0.26300), AMD Ryzen 7 260, 15 GB RAM |
| Workload | `worktree::create` on 10,000 files of 15 bytes in 100 folders, without setup |
| Runs | 10, warm |
| p50 / p95 | 3.99 s / 4.16 s (target < 5 s) |

`cargo test -p devflow-engine --release --test worktree -- --ignored --nocapture`

Small files: a repository with larger ones takes longer.

The measurements of version 0.2.0 are in tag `v0.2.0`.
