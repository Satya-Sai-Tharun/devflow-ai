# DevFlow window

The pages and components of the desktop app: a Next.js static export with React, Tailwind CSS and shadcn/ui, shown by the Tauri shell in `src-tauri/`.

**Today** the pages are still the 0.2.0 web app, which talks to the old server, while the shell in `src-tauri/` already holds the engine and `lib/engine.ts` talks to it. [M5](../docs/milestones/M5-desktop.md) rewrites the pages one task at a time. Change only what an M5 task names.

| Command | Does |
|---|---|
| `npm ci` | Installs dependencies. Node 22 or later |
| `npm run lint`, `npm test` | Lint and unit tests |
| `npm run build`, then `npm run typecheck` | Static export into `out/`, then types |
| `npm run e2e -- --trace off` | Browser tests |
| `npx tauri build` | The desktop program |

Design rules: [`Design-system.md`](../Design-system.md). Commands and events: [`docs/API_CONTRACTS.md`](../docs/API_CONTRACTS.md).
