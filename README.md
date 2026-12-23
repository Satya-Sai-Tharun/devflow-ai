# DevFlow AI

An open-source app that does coding tasks in your repository, on your computer, with your own API key.

You describe a change. DevFlow works on a separate copy of your project, runs your tests, and shows you the diff. Your files stay as they are until you press Apply.

> **Status: being rebuilt.** Tasks run from a terminal ([how](docs/USER_GUIDE.md#from-the-terminal)) and there is a window that has only been tested with a fake engine. There is no installer and no released build yet, so you build it from source. It has run small tasks with a local model on Windows and Linux; no hosted provider has been tried with a real key. Follow the work in [`PLAN.md`](PLAN.md).

To try it, with [Git](https://git-scm.com) and [Rust](https://rustup.rs) installed (on Linux also `pkg-config` and the D-Bus development package):

```sh
cargo install --path cli --locked
devflow --help
```

![A task that asks before it runs a command](docs/images/task.png)

*The window, with sample data.*

## How it will work

1. **Install** DevFlow on Windows, macOS or Linux. You need [Git](https://git-scm.com). You do not need Docker, a database or an account.
2. **Add a model.** Paste an API key from Anthropic, OpenAI, Google Gemini or OpenRouter, or use a free local model through Ollama or LM Studio.
3. **Open a project.** Choose a folder that is a Git repository. DevFlow suggests the commands that install and test it.
4. **Describe the task.** For example: "Add a `--json` flag to the export command and test it."
5. **Watch or walk away.** DevFlow asks before it runs a command you have not allowed.
6. **Review and apply.** Read the diff and the test results. Apply the change, keep it as a branch, ask for more, or discard it.

The [user guide](docs/USER_GUIDE.md) covers each step.

## What to know first

- **Your code goes to the model provider you choose.** Use a local model if it must not leave your computer.
- **You pay your provider directly.** Every task has a limit, and DevFlow pauses when it is reached.
- **Commands you allow run with your user rights.** DevFlow is not a sandbox unless you give a project a container image. Use it on repositories you trust. [Why](docs/SECURITY.md#what-devflow-does-not-protect-you-from)
- **DevFlow has no server and no telemetry.** Keys are kept in your system keychain.

## Build it with us

| You want to | Read |
|---|---|
| Understand the product | [`PRD.md`](PRD.md) |
| See how it is put together | [`ARCHITECTURE.md`](ARCHITECTURE.md) |
| Pick up a task | [`PLAN.md`](PLAN.md) and [`docs/milestones/`](docs/milestones/README.md) |
| Contribute | [`CONTRIBUTING.md`](CONTRIBUTING.md) |
| Code of conduct | [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md) |
| See what it is built from | [`THIRD_PARTY_LICENSES`](THIRD_PARTY_LICENSES) |
| Follow the working rules | [`AGENTS.md`](AGENTS.md), [`CODE_STYLE.md`](CODE_STYLE.md) |
| Find any other document | [`docs/DOCUMENTATION_INDEX.md`](docs/DOCUMENTATION_INDEX.md) |

Run this once per clone, so a commit stops when the documentation check fails:

```powershell
git config core.hooksPath .githooks
```

To run the old 0.2.0 server, check out tag `v0.2.0` and follow the README there.

## License

[Apache License 2.0](LICENSE). Versions up to 0.2.0 were released under the MIT License, which still applies to them.
