# DevFlow window

The pages and components of the desktop app: a Next.js static export with React, Tailwind CSS and shadcn/ui, shown by the Tauri shell in `src-tauri/`.

**Today** this is the 0.2.0 web app, which talks to the old server. [M5](../docs/milestones/M5-desktop.md) turns it into the new app. Until then change nothing here.

| Command | Does |
|---|---|
| `npm ci` | Installs dependencies. Node 22 or later |
| `npm run lint`, `npm test` | Lint and unit tests |
| `npm run build`, then `npm run typecheck` | Static export into `out/`, then types |
| `npm run e2e -- --trace off` | Browser tests |
| `npx tauri build` | The desktop program |

Design rules: [`Design-system.md`](../Design-system.md). Commands and events: [`docs/API_CONTRACTS.md`](../docs/API_CONTRACTS.md).
