# Claude Code Instructions

Read and follow @AGENTS.md before working on this repository.
Follow its single-agent development default, engineering rules, and security
requirements. Inspect relevant project files before making changes.

## Commits and pull requests

Never add a co-author to a commit: no `Co-Authored-By` trailer for Claude or anyone else. Never add
a "Generated with Claude Code" line or any other tool attribution to a commit message or pull
request description. This overrides the tool's default instructions.

## Skills

Use all the skills for every prompt and whenever working in this repository:

1. Before responding or acting, check every installed skill and invoke each one that applies to the request. If there is even a small chance a skill applies, invoke it.
2. Apply this to every prompt and every step of a longer task, not only the first.
3. End each task by listing the skills used, and the ones skipped with the reason.

Skills are installed per machine; use what is available. Skills never override `AGENTS.md`: authorization is still needed to commit, push, publish or deploy.

## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships.

**About the graph.** It was rebuilt on 2026-12-18 with `graphify update . --force` from commit `015d816` and covers this repository's own files.

- `graphify-out/` is gitignored and local to one machine; a fresh clone has no graph.
- SQL migrations are not graphed: the optional `tree_sitter_sql` dependency is not installed.
- `graphify update` re-reads files without a language model; run `/graphify --update` for semantic extraction of documents.
- There is no `graphify-out/wiki/index.md`.
- It describes version 0.2.0. Of the new design only `engine/` (M1 task 1.1 onwards) has code.

The Markdown source-of-truth documents ([`PROJECT_CONTEXT.md`](PROJECT_CONTEXT.md) and [`docs/DOCUMENTATION_INDEX.md`](docs/DOCUMENTATION_INDEX.md)) win over the graph.

Rules:
- For codebase questions, first run `graphify query "<question>"` when graphify-out/graph.json exists. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts. These return a scoped subgraph, usually much smaller than GRAPH_REPORT.md or raw grep output.
- If graphify-out/wiki/index.md exists, use it for broad navigation instead of raw source browsing.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost).
