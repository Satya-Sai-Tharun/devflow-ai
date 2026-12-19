# Web app foundation

**Date:** 2026-12-19. **Status:** Proposed; awaiting owner approval. Serving approach A was chosen by the owner on 2026-12-19.

## Intent

Give the web app a base that builds, is served safely and is tested, so each screen can be added on its own. Screens, flows and tokens are in [`Design-system.md`](../../../Design-system.md) and are not repeated here.

## Scope

In: the Next.js project in `frontend/`, theme tokens and the theme switch, the app shell with navigation and empty route pages, static file serving in the API, the image build and a CI job.

Out: sign-in and every other screen's behaviour, API data changes, Tauri, TLS.

## Approaches

| | Approach | Trade-off |
|---|---|---|
| **A (chosen)** | The Rust API serves the exported files | One origin and one container; a web change rebuilds the API image |
| B | A Caddy or nginx container in front of both | Gives TLS a home; one more service to run and configure |
| C | Separate origins with CORS | Adds CORS and cross-origin cookie handling for no gain; rejected |

The files are plain static output, so moving to B later needs no change to the app.

## Design

**Frontend.** TypeScript, Next.js App Router with `output: 'export'` and `trailingSlash: true`, Tailwind CSS v4, shadcn/ui, npm, Node 22 LTS (ADR 0007). Exact versions are the current stable ones at scaffold time, pinned by the lockfile.

**Routes.** `/sign-in/`, `/`, `/new/`, `/task/?id=`, `/settings/`, and a not-found page. A static export cannot pre-build one page per task.

**Serving.** New setting `DEVFLOW_WEB_DIR`. Unset, the API behaves as it does today. Set, unmatched `GET` and `HEAD` requests are served from that directory with `tower-http` `ServeDir` (a new dependency, preferred over hand-written path handling). Unknown paths under `/api/` never return the web app's HTML. A missing page returns the exported `404.html` with status 404.

**Headers on served files.** `Content-Security-Policy` (`default-src 'self'`, `style-src 'self' 'unsafe-inline'` because the UI components set style attributes, `frame-ancestors 'none'`, `object-src 'none'`, `base-uri 'none'`), `X-Content-Type-Options: nosniff` and `Referrer-Policy: no-referrer`. `/_next/static/` is cached as immutable; HTML is `no-cache`. HSTS belongs to whatever terminates TLS.

**Inline scripts.** A Next.js export contains inline scripts, which `script-src 'self'` blocks, and a static build cannot use per-request nonces. A build step writes the SHA-256 hash of each inline script into a file that the API reads at startup and adds to `script-src`. `'unsafe-inline'` is not used for scripts. The first implementation task confirms this against a real build.

**Development.** `next dev` forwards `/api/` to `127.0.0.1:8000`; the rewrite exists only in development. The `Secure` session cookie works on `http://localhost` in Chrome and Firefox. Whether the dev proxy delays the event stream is checked when the task screen is built.

**Image.** `backend/Dockerfile` gains a Node stage that builds `frontend/` and copies the output into the final image. `.dockerignore` stops excluding `frontend`. The image sets `DEVFLOW_WEB_DIR`.

**Checks.**

- Rust tests: files are served with the headers above; path traversal is refused; `/api/` never falls back to HTML; `/task?id=x` reaches the task page with its query; with the setting unset nothing changes.
- One Playwright test against the built app served by the API: the page hydrates with no policy violation and the theme switch works.
- CI job: locked install, lint, type check, build, then the browser test.

## Left to the builder

File layout inside `frontend/`, component names and the lint configuration.
