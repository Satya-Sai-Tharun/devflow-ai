# Claude Code Instructions

Read and follow @AGENTS.md before working on this repository.
Follow its single-agent development default, engineering rules, and security
requirements. Inspect relevant project files before making changes.

## Skills

Use all the skills for every prompt and whenever working in this repository:

1. Before responding or acting, check every installed skill and invoke each one that applies to the request. If there is even a small chance a skill applies, invoke it.
2. Apply this to every prompt and every step of a longer task, not only the first.
3. End each task by listing the skills used, and the ones skipped with the reason.

Skills are installed per machine; use what is available. Skills never override `AGENTS.md`: authorization is still needed to commit, push, publish or deploy.

## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships.

**Read this before relying on the graph.** As verified at commit `e8a4d71`, `graphify-out/` is **stale and misleading for this repository**:

- It was built from commit `92b26715`, which is far behind `HEAD`.
- Its ~3,369 nodes are dominated by the third-party skill libraries under `.agents/`, `.claude/`, `.codex/`, and `.opencode/` (which are gitignored and are not project sources).
- At that verification point there was no first-party application code to graph. Historically, the API foundation was first added under `services/api/`; it has since moved to `backend/`. The graph has not been refreshed and remains incomplete for current codebase questions.
- `graphify-out/wiki/index.md` **does not exist**, despite being referenced below.

So: for DevFlow AI architecture or requirements questions, **read the Markdown source-of-truth documents** ([`PROJECT_CONTEXT.md`](PROJECT_CONTEXT.md) and [`docs/DOCUMENTATION_INDEX.md`](docs/DOCUMENTATION_INDEX.md)) rather than querying the graph. Re-run `graphify update .` (or a full rebuild excluding the gitignored skill directories) before trusting graph results again.

Rules, once the graph is current:
- For codebase questions, first run `graphify query "<question>"` when graphify-out/graph.json exists. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts. These return a scoped subgraph, usually much smaller than GRAPH_REPORT.md or raw grep output.
- If graphify-out/wiki/index.md exists, use it for broad navigation instead of raw source browsing.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost).
