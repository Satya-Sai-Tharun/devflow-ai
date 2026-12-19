# Web app

Next.js static export with React, TypeScript and Tailwind CSS, managed with npm. The API serves the built files from the same origin (`DEVFLOW_WEB_DIR`). Tauri packaging for Windows 11, macOS, Android and iOS comes later ([ADR 0012](../docs/decisions/0012-rust-backend-and-tauri-clients.md)). Screens and tokens: [`Design-system.md`](../Design-system.md).

**Built so far:** light and dark themes, navigation and empty pages. No screen calls the API yet.

| Command | What it does |
|---|---|
| `npm ci` | Install from the lockfile (Node 22 or newer) |
| `npm run dev` | Development server; forwards `/api/` to `127.0.0.1:8000` |
| `npm run build` | Export to `out/` and write the inline-script hashes |
| `npm run lint`, `npm run typecheck`, `npm test` | Checks; type check after a build |
| `npm run e2e -- --trace off` | Browser test against `out/` served by the API; needs `cargo` and `npx playwright install chromium` |
