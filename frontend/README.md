# Web app

Next.js static export with React, TypeScript and Tailwind CSS, managed with npm. The API serves the built files from the same origin (`DEVFLOW_WEB_DIR`). Tauri packaging for Windows 11, macOS, Android and iOS comes later ([ADR 0012](../docs/decisions/0012-rust-backend-and-tauri-clients.md)). Screens and tokens: [`Design-system.md`](../Design-system.md).

**Built so far:** sign-in and sign-out, the task list, new task, the live task page with result, history, cancel, retry and approval, and access tokens in Settings, in light and dark themes. It runs against the mock model only. Tauri and native sign-in are not built.

Controls are shadcn/ui components in `components/ui/`, styled with Tailwind. The Content Security Policy allows no inline style: see the [design](../docs/superpowers/specs/2026-12-21-shadcn-design.md) before adding a Radix part.

| Command | What it does |
|---|---|
| `npm ci` | Install from the lockfile (Node 22 or newer) |
| `npm run dev` | Development server; forwards `/api/` to `127.0.0.1:8000` |
| `npm run build` | Export to `out/`, flatten Next's segment files, write each page's inline-script hashes and a gzip copy of each text file |
| `npm run lint`, `npm run typecheck`, `npm test` | Checks; type check after a build |
| `npm run types` | Regenerates `lib/api-types.ts` from `docs/openapi.json` |
| `npm run e2e -- --trace off` | Browser tests against `out/` served by the API, with the real worker. Needs a build, `cargo`, `uv`, `npx playwright install chromium` and a PostgreSQL database they may write to: `DEVFLOW_E2E_DATABASE_URL` (default `postgres://devflow:ci_only@127.0.0.1:5432/devflow_test`) |
