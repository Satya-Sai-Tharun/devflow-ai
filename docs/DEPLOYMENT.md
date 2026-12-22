# Building and releasing

**Status:** the release workflow (`.github/workflows/release.yml`) builds unsigned files; no release has been made with it. Signing and updates are planned ([M6](milestones/M6-release.md)). There is nothing to deploy to a server. A release is a set of installers on GitHub Releases.

## What a release contains

| System | Files | Signing |
|---|---|---|
| Windows 10 and 11, x64 | NSIS installer, `devflow.exe` | Code-signing certificate or service |
| macOS 13 or later, Apple silicon and Intel | `.dmg`, `devflow` | Apple Developer ID and notarisation |
| Linux, x64 | `.AppImage`, `.deb`, `devflow` | Checksums |

Also `SHA256SUMS`, release notes from [`CHANGELOG.md`](../CHANGELOG.md), and the update feed when updates are on.

**Owner decisions, unresolved:** which signing service and Apple account to pay for, and who holds the update signing key. Unsigned builds work for testing, but Windows and macOS warn people away from them.

## Steps

1. Every task of the milestone is done, and CI is green on `dev`.
2. Update `CHANGELOG.md` and the version in `Cargo.toml` (one version for the workspace), `tauri.conf.json` and `package.json`.
3. Run the evaluation set and publish its result.
4. Merge `dev` into `main` by pull request, then tag `vX.Y.Z`. The tag starts the release workflow, which makes a **draft** release. It stops when a file's version differs from the tag, when the programs would hold `fake-provider`, or when `CHANGELOG.md` has no `## X.Y.Z` part (`node tools/check-release.mjs` checks the first two). To try the build without a release, push a branch named `test/release-...`.
5. Do the manual check below with the draft's files.
6. The owner publishes the draft.

Merging, tagging and publishing need the owner's authorization each time.

## Manual check, on each system

- [ ] Installs on a computer that never had DevFlow, and opens without a security warning.
- [ ] First start: add a provider, test it, open a project.
- [ ] A task with a command approval completes, and Apply writes the change.
- [ ] Close the app during a task. Open it: the task is interrupted and continues.
- [ ] Installing over the previous version keeps projects and tasks.
- [ ] Uninstalling removes the program and says where the data is.
- [ ] Works with the keyboard only, and in dark mode.

## Versions

`0.x` releases may break stored data and say so. From 1.0, a new version always opens older data. If a release is bad, publish a fixed higher version; an older app refuses a newer database, and the copy in `backups/` is the way back.
