# Code style

## Everywhere

- Write the simplest code that does the job. Add an abstraction at the second real use.
- One file, one responsibility. Split a file when you can no longer explain it in a sentence.
- Check input where it enters. Inside, trust the types.
- Comments say why. The code says what.
- Change only what the task needs.
- Never commit keys, `.env` files, build output or generated data, except the generated files named in a task.

## Rust

- `cargo fmt` and `cargo clippy --workspace --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panicking index outside tests and `main` start-up. `engine` returns its `Error`, which has a stable code.
- Do not block Tokio: use `spawn_blocking` for files, Git and the keychain.
- Everything that waits has a time limit. Everything that grows has a size limit.
- SQL values are bound. SQL text is a literal.
- A type that holds a key has no `Serialize` and a `Debug` that prints `[key]`.
- Paths from a model, a file or the window pass the path guard before use.
- Start programs with an argument list. The only place that uses a shell is `tools/command.rs`.
- Before adding a crate, check the standard library and the crates already here. Say in the pull request why it is needed.
- `unsafe` only for operating system calls, in one small function with a comment that justifies it.

## TypeScript and React

- Strict types and no `any`. Types from the engine are generated, never typed by hand.
- Only `frontend/lib/engine.ts` calls the shell.
- State that comes from the engine is not copied into other state.
- Use the parts in `components/ui/` and the tokens in [`Design-system.md`](Design-system.md).
- Text from models, files and commands goes through `AgentText`. `dangerouslySetInnerHTML` is not used.
- Every screen handles loading, empty, error and ready.

## Tests

[`docs/TESTING.md`](docs/TESTING.md). A test name states the behaviour: `declined_command_is_not_run`.

## Git

- Small commits that each build. Subject in the imperative with a type: `feat:`, `fix:`, `docs:`, `test:`, `chore:`, `refactor:`.
- No co-author or tool lines ([`AGENTS.md`](AGENTS.md)).
- The pull request says what changed, why, how it was tested and what was not.

## Python

Only `agent/` (0.2.0, frozen) and helper scripts. `ruff` and `pyright` stay clean there until M5 removes it.
