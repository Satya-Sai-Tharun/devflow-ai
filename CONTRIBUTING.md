# Contributing to DevFlow AI

## From clone to a running app

You need [Git](https://git-scm.com), [Rust](https://rustup.rs) and [Node](https://nodejs.org) 22 or newer. On Linux, also the packages the window builds on, as listed in [`ci.yml`](.github/workflows/ci.yml).

```sh
git clone https://github.com/Satya-Sai-Tharun/devflow-ai.git
cd devflow-ai
git switch dev
npm --prefix frontend ci
cd frontend
npx tauri dev
```

For the command line alone, `cargo install --path cli --locked` in the repository is enough.

## Choosing a task

Pick an open [issue](https://github.com/Satya-Sai-Tharun/devflow-ai/issues), or open one first and say what you want to do. The planned work and its order are in [`PLAN.md`](PLAN.md) and [`docs/milestones/`](docs/milestones/README.md). One task is one branch and one pull request.

## A good pull request

- Branches from `dev`, named `<type>/<issue number>-<short-description>`, and goes into `dev`.
- Has a test that fails without the change.
- Passes the commands in [`docs/TESTING.md`](docs/TESTING.md).
- Changes the document that owns the subject, in the same pull request.
- Says what was not tested.
- Weakens no rule in [`docs/SECURITY.md`](docs/SECURITY.md).

The full rules are in [`AGENTS.md`](AGENTS.md) and [`CODE_STYLE.md`](CODE_STYLE.md). They apply to people and to coding agents.

## Conduct

Everyone taking part follows the [code of conduct](CODE_OF_CONDUCT.md), which says how to report a problem.

## Licence

Contributions are under the [Apache License 2.0](LICENSE). Every dependency must have a licence that goes with it: `node tools/licenses.mjs` checks this and writes `THIRD_PARTY_LICENSES`, which you commit with a dependency change.
