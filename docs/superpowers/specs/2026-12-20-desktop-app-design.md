# Windows desktop app and native sign-in

**Date:** 2026-12-20 · **Milestone:** 4 · **ADR:** 0012 · **Status:** approved by the owner and built on 2026-12-20

## Goal

On Windows a person signs in, lists tasks, starts one, watches it live and decides an approval, in
a Tauri 2 app around the existing static export. The web build keeps working.

Not goals: signing, installers for release, auto-update, tray, notifications, other platforms.

## Approaches

How the one-time code reaches the app: **browser and loopback with PKCE (chosen)**, a code typed
into the app (simpler, more manual), or a password form in the app (handles the password).

## Sign-in

1. The person enters the server address once: `https`, or `http` to this machine only.
2. The app listens on a random port on `127.0.0.1` and opens the system browser at
   `/connect?port=…&challenge=…&state=…`.
3. The web page needs a signed-in session and shows what is being allowed. "Allow" calls
   `POST /api/v1/native/codes` (session only) and sends the browser to
   `http://127.0.0.1:<port>/callback?code=…&state=…`. Nothing but the port can be chosen.
4. The app checks `state` and calls `POST /api/v1/native/token {code, code_verifier}`.
5. The answer is a token with `write` scope for 30 days, named "Desktop app", listed and
   revocable like any other. The app keeps it in Windows Credential Manager.

A code is 32 random bytes, stored as a hash, valid 60 seconds, usable once (migration `0013`).
Every refusal looks the same. Issue and use are audited. The listener takes one callback and
closes, or gives up after 5 minutes. Sign-out revokes the token and deletes it.

## App

- `frontend/src-tauri/`. The web view never sees the token or talks to the server: it calls Rust
  commands (`sign_in`, `sign_out`, `api`, `follow`).
- `api` accepts `GET`, `POST` and `DELETE` on paths under `/api/v1/` of the configured server
  only; redirects are not followed. `follow` passes the event stream to the page.
- No shell, file or HTTP plugin is exposed to the web view; its content policy stays strict.
- The frontend picks Tauri or `fetch` in one place; screens do not change, except that the app has
  no password form and no token settings.
- New dependencies: `tauri`, a keychain crate, an HTTP client as in `cli/`, and the Tauri CLI as a
  frontend development dependency.

## Risks

- A program already running as this user could ask for a code and get one if the person clicks
  "Allow". It could also read the keychain, so this adds little.
- Unsigned builds: Windows warns when one is copied to another machine.

## Tests

API: code issue, exchange, reuse, expiry, wrong verifier, session-only, cross-origin refused,
audit. Rust: address rule, PKCE, callback and `state` parsing, path allowlist, redirect refusal.
Web: the connect page and the transport switch. Then the built app on Windows, driven through the
web view's debugging port: sign-in, list, new task, live task, approval, sign-out. A security
review before merging.
