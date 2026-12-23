# User guide

> **This describes version 1.0, which is not released yet.** The window and the command line described here are built and run from the source. The installers and updates come with M6. The window has been tested with a fake engine, not yet followed by hand.

## Install

1. Install [Git](https://git-scm.com) if `git --version` shows nothing in a terminal.
2. Download DevFlow for your system from the project's Releases page:

| System | File |
|---|---|
| Windows 10 or 11 | `.exe` installer |
| macOS 13 or later | `.dmg` |
| Linux | `.AppImage` or `.deb` |

3. Open it. There is no account to create.

## First start

**1. Add a model.** Choose where the model runs:

| Choice | You need | Cost |
|---|---|---|
| Anthropic, OpenAI, Google Gemini, OpenRouter | An API key from that provider's website | You pay the provider for what you use |
| Ollama, LM Studio | That program running, with a model downloaded | Free, and nothing leaves your computer. Results depend on the model and your hardware |
| Other | The address of an OpenAI-compatible server | Depends |

Paste the key and press **Test**. DevFlow checks it and lists the models you can use. A chat subscription such as ChatGPT Plus or Claude Pro is not an API key; the API is billed separately.

**2. Open a project.** Choose a folder that is a Git repository with at least one commit.

**3. Confirm the commands.** DevFlow looks at your files and suggests:

- **Setup:** what a fresh copy needs, such as `npm ci`.
- **Checks:** what proves a change works, such as `npm test`.

Correct them if they are wrong. Without checks DevFlow still works, but it can only say "not checked".

## Do a task

In the window, choose the project in the list on the left. **Ctrl+N** (⌘N on macOS) goes to the task box and **Ctrl+Enter** starts. A task page has Activity, Changes and Checks, on **Ctrl+1**, **2** and **3**.

**Write it** the way you would brief a colleague: what should change, where if you know, and how you will judge it.

| Vague | Clear |
|---|---|
| Fix the login bug | Login fails when the email has a capital letter. Compare emails without case, and add a test |
| Improve the export | Add a `--json` flag to `export` that prints the same rows as JSON. Update the README |

**Start it.** DevFlow makes a separate copy of your last commit. Changes you have not committed are not in it, and DevFlow tells you when there are some. Keep working in your own folder meanwhile.

**Answer questions.** When the agent wants to run a command you have not allowed:

| Button | Meaning |
|---|---|
| Allow once | Run this command now |
| Always allow | Run it now, and never ask again for exactly this command in this project |
| Decline | Do not run it. The agent looks for another way |
| Stop | Do not run it, and end the task |

Read the command first. It runs on your computer with your rights, or in a container when the project names an image. The first time you allow one, DevFlow explains this and asks you to confirm. A character that hides or reorders text is shown as its code, such as `⟨U+202E⟩`.

While the window is not in front, a notification says which project needs you.

**Review the result:**

| You see | It means |
|---|---|
| Checks passed | Every check ran on the final change and succeeded |
| Not checked | The project has no checks, or the task changed nothing |
| Checks failed | The agent could not make them pass. You can still look at the change, continue or apply it |

**Decide:**

- **Apply** puts the change in your folder as uncommitted edits. You commit it yourself.
- **Keep as branch** leaves it on its own Git branch.
- **Ask for more** starts a follow-up in the same copy: "Use the existing date helper instead." The follow-up is then the one to apply.
- **Discard** deletes it, after asking.

A changed test or check setting is marked **Test changed**. Look at those first.

If you close the window while tasks run, DevFlow asks. Closing pauses them, and **Continue** goes on later.

## Costs and limits

Each task shows its tokens, and its cost when DevFlow knows the model's price. The default limits are 2,000,000 tokens and US$2.00. When one is reached the task pauses; raise the limit and press Continue, or leave it. Your provider's own bill is the authority on cost.

## When something is wrong

| Message | What to do |
|---|---|
| The key was refused | Copy it again from the provider's website. Check that it has not been revoked |
| No credit left | Add credit with the provider. The task waits |
| This folder is not a Git repository | Run `git init`, add your files and commit once |
| Setup failed | Open the output, correct the command in project settings, press Continue |
| The task was interrupted | DevFlow was closed while it worked. Press Continue |
| The change does not fit your folder | You edited the same files. Commit or set aside your edits and press Apply again, or use Keep as branch |

## From the terminal

The command line uses the same data as the window. Both are built from the source today (see the README).

```text
devflow provider add anthropic --model MODEL
cd my-project
devflow project add
devflow run "Add a --json flag to export and test it"
devflow show 9c41ab3e --diff
devflow apply 9c41ab3e
```

**Add a model.** The choices are `anthropic`, `openai`, `gemini`, `openrouter`, `ollama` and `lmstudio`. A key is asked for and not shown; it is never an argument. `devflow provider test NAME` lists the models the provider offers. Without `--model` here, name one with `devflow run --model`.

**Add a repository.** `devflow project add` shows the commands it suggests and asks before saving them, because saved commands run without asking. In a script, `--accept` saves them. Set your own with `--setup "COMMAND"` and `--check NAME=COMMAND`, later also with `devflow project set`.

**Contain its commands.** With Docker or Podman installed, `devflow project set --image node:24` (or **Container image** in the project's settings) runs setup, checks and the agent's commands in a container that sees only the task's copy. Choose an image that has your project's tools, and let setup install the rest. Only setup has network, unless you add `--image-network true`. Git does not work inside. `--image ""` turns it off.

**Run a task.** `devflow run` shows progress and stays until the task ends. When the agent wants to run a command you have not allowed, answer `y` (once), `a` (always), `n` (decline) or `s` (stop the task). Without a terminal it stops and tells you how to go on; `--yes-to "COMMAND"` allows exactly that command for this run; with `--decline-others` every other command is refused and the task goes on. Ctrl+C pauses the task, a second Ctrl+C ends at once, and `devflow continue TASK` goes on.

**Ignore build output.** A change holds everything in the copy that `.gitignore` does not name, also files a test run leaves behind, such as `__pycache__/`.

**Look and decide.** `devflow tasks` lists them, newest first. The short id at the start of each line is enough. `devflow show TASK --diff` prints the change. Then `apply`, `keep` (as a branch), `discard` (asks first; `--yes` in a script) or `continue TASK "what else"`. `devflow cancel TASK` stops a task and keeps what it changed.

Exit codes: 0 completed with every check passed, or "not checked", 1 failed or cancelled, 2 wrong usage, 3 paused or waiting for you. `--json` prints one JSON object per line; a task's line says what it used (tokens, cost in millionths of a dollar, turns). Where there is no keychain, such as in CI, `DEVFLOW_API_KEY` supplies the key for that run only.

`devflow --help` lists everything.

## Your data

Tasks, conversations and results are in one file on your computer, in your user's application data folder. **Settings → Data** shows where and how large it is. A project is removed in its project settings; your folder is not changed. Deleting a single task is not in the window yet. **Delete all DevFlow data** there, or `devflow data delete`, removes every task, project, provider and key, with the tasks' copies and branches; your folders and the branches you kept stay. `devflow diagnostics` shows the diagnostics file, and `--save FILE` writes it. Keys are in Windows Credential Manager, the macOS Keychain or the Linux Secret Service.
