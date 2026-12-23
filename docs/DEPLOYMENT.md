# Building and releasing

**Status:** the release workflow (`.github/workflows/release.yml`) builds unsigned files; no release has been made with it. Signing and updates are planned ([M6](milestones/M6-release.md)). There is nothing to deploy to a server. A release is a set of installers on GitHub Releases.

## What a release contains

| System | Files | Signing |
|---|---|---|
| Windows 10 and 11, x64 | NSIS installer, `devflow.exe` | Code-signing certificate or service |
| macOS 13 or later, Apple silicon and Intel | `.dmg`, `devflow` | Apple Developer ID and notarisation |
| Linux, x64 | `.AppImage`, `.deb`, `devflow` | Checksums |

Also `SHA256SUMS`, release notes from [`CHANGELOG.md`](../CHANGELOG.md), and the update feed when updates are on.

**Decided on 2026-12-23:** the first release ships unsigned and nothing is spent. Windows and macOS warn people about unsigned programs, so its release notes say so. Certificates are bought later; which signing service and Apple account is decided then. The Signing column above is for that time.

## The update key

Updates (task 6.3, not built) are signed with a key of their own, which costs nothing. **The owner holds it:** they create it on their own computer, back it up and add it to GitHub themselves. No agent generates, reads or stores it. In PowerShell, outside the repository:

```powershell
New-Item -ItemType Directory -Force "$env:USERPROFILE\.tauri"
npx @tauri-apps/cli@2.13.1 signer generate -w "$env:USERPROFILE\.tauri\devflow.key"
```

1. Give it a password when asked. `devflow.key` is the private key and `devflow.key.pub` the public one.
2. Back up `devflow.key` and the password somewhere off that computer. If either is lost, installed copies can no longer be updated.
3. In the repository on GitHub, under **Settings > Secrets and variables > Actions**, add the secret `TAURI_SIGNING_PRIVATE_KEY` with the content of `devflow.key`, and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` with the password.
4. The content of `devflow.key.pub` is not secret. It goes into `tauri.conf.json` with task 6.3.

## Steps

1. Every task of the milestone is done, and CI is green on `dev`.
2. Update `CHANGELOG.md` and the version in `Cargo.toml` (one version for the workspace), `tauri.conf.json` and `package.json`.
3. Run the evaluation set and publish its result.
4. Merge `dev` into `main` by pull request, then tag `vX.Y.Z`. The tag starts the release workflow, which makes a **draft** release. It stops when a file's version differs from the tag, when the programs would hold `fake-provider`, or when `CHANGELOG.md` has no `## X.Y.Z` part (`node tools/check-release.mjs` checks the first two). To try the build without a release, push a branch named `test/release-...`.
5. Do the manual check below with the draft's files.
6. The owner publishes the draft.

Merging, tagging and publishing need the owner's authorization each time.

## Manual check, on each system

- [ ] Installs on a computer that never had DevFlow, and opens without a security warning. An unsigned release warns: check that the warning can be passed and that the release notes say how.
- [ ] First start: add a provider, test it, open a project.
- [ ] A task with a command approval completes, and Apply writes the change.
- [ ] Close the app during a task. Open it: the task is interrupted and continues.
- [ ] Installing over the previous version keeps projects and tasks.
- [ ] Uninstalling removes the program and says where the data is.
- [ ] Works with the keyboard only, and in dark mode.

## Versions

`0.x` releases may break stored data and say so. From 1.0, a new version always opens older data. If a release is bad, publish a fixed higher version; an older app refuses a newer database, and the copy in `backups/` is the way back.
