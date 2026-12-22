# Security

**Status:** rules for 1.0. None is built yet, so every box below is empty. The threats behind them are in [`THREAT_MODEL.md`](THREAT_MODEL.md).

## Reporting a problem

Use **Security → Report a vulnerability** on the GitHub repository, and do not open a public issue. The owner must turn that feature on before 1.0 ([M6](milestones/M6-release.md) task 6.4).

## What DevFlow does not protect you from

**An allowed command runs with your user rights.** It can read your files and use the network. Your test command runs code the agent has just written. A separate worktree keeps the agent's edits away from your folder; it does not contain a running program.

So:

- Use DevFlow on repositories you trust.
- Or name a container image for the project ([ADR 0024](decisions/0024-commands-in-a-container.md)): every command then runs in a container that sees only the task's copy, without network unless you allow it. Setup has network. It does not protect you from a flaw in Docker or Podman, or from what you run after Apply.
- Read a command before you allow it, and more carefully before you always allow it.
- Work in a virtual machine or container when you must work on code you do not trust.

DevFlow also cannot control what a model provider does with the content it receives, or protect data from someone who can already use your computer account.

## Rules

| ID | Rule |
|---|---|
| S1 | The user's working folder changes only in Apply |
| S2 | File tools reach only the task's worktree, after symlinks are resolved. `.git` and likely secret files are refused |
| S3 | A command runs only if the user saved it, always allowed exactly it, or allowed this call |
| S4 | Nothing the model, a file or a command says can grant permission, change a limit or answer an approval |
| S5 | A declined, expired or replaced approval never leads to execution |
| S6 | API keys are only in the system keychain, in memory, and in requests to their own provider |
| S7 | Keys never appear in the database, logs, errors, prompts, diagnostics or a command's environment |
| S8 | A key is sent only to the address it was saved for. Changing the address asks for the key again. Plain `http` is allowed only for this computer |
| S9 | Every command, file read, output, reply and task has a limit |
| S10 | Cancelling or closing ends the whole process tree |
| S11 | The window shows text from models, files and commands as text only: never as HTML, and never as a link that opens by itself |
| S12 | The window loads no remote content and can call only the commands in [`API_CONTRACTS.md`](API_CONTRACTS.md) |
| S13 | Git runs with hooks, external diff programs, text conversion and the repository's own filter programs and config hooks turned off, and fetches nothing; Git LFS keeps working |
| S14 | Updates install only with a valid signature |
| S15 | "Passed" is shown only for an exit code of 0 on the final content |
| S16 | Dependencies come from lockfiles and are checked for known problems in CI |

## Before 1.0

- [ ] Every rule S1 to S16 has a test or a recorded manual check in [`REQUIREMENTS_TRACEABILITY.md`](REQUIREMENTS_TRACEABILITY.md).
- [ ] Someone who did not write the code has reviewed the path guard, permission, process and keychain code.
- [ ] The first-allow message was understood by the people in the five-person test.
- [ ] Private vulnerability reporting is on.
