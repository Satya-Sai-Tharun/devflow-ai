# DevFlow AI Design System

**Status: Proposed (2026-12-19).** The UX, token values, theme switching and component rules below are a design proposal awaiting owner review. None of it is approved, but the web app in `frontend/` follows it, with the shadcn/ui parts in `frontend/components/ui/` ([`frontend/README.md`](frontend/README.md)). This document is the only source. Use shadcn/ui as the component foundation; do not introduce a second component system without a clear reason. The brand values in § 4.1 predate this proposal and stay unchanged in light mode.

Contents: [1 Direction](#1-direction) · [2 UX](#2-ux) · [3 Status language](#3-status-language) · [4 Tokens](#4-tokens) · [5 Contrast](#5-contrast) · [6 Theme switching](#6-theme-switching) · [7 Type, space, shape, motion](#7-type-space-shape-motion) · [8 Components](#8-components) · [9 Layout and platforms](#9-layout-and-platforms) · [10 Accessibility](#10-accessibility) · [11 Performance and implementation](#11-performance-and-implementation) · [12 API changes this design needs](#12-api-changes-this-design-needs) · [13 Later](#13-later) · [14 Owner decisions](#14-owner-decisions)

## 1. Direction

**Proposed.** DevFlow AI is a console for work that runs for minutes while the user does something else. The UI should feel precise, fast and calm, dense without clutter, and trustworthy during long-running work. Status and control come before decoration.

- **Neutral by default.** Near-black on near-white in light mode and the reverse in dark mode. Nearly every surface is greyscale.
- **The brand orange means "you need to act".** Accent `#FF5C35` and its accessible variant are reserved for tasks waiting for the user's decision, the active navigation item and the keyboard focus ring. They are never decoration, a link colour or a generic primary button. This is the one bold choice; everything around it stays quiet.
- **Platform text and model text look different.** Anything the agent wrote (approval summary, result summary) sits in a distinct, labelled container, set apart from facts the platform asserts (TM-AI-14, [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md)).
- **Honest states.** "Cancelling" is not "Cancelled". "Completed, checks failed" is not green. "Reconnecting" is not an error.

## 2. UX

### 2.1 Information architecture

**Proposed.** The app is a Next.js static export, so routes with an ID use a query string (ADR [0012](docs/decisions/0012-rust-backend-and-tauri-clients.md)).

| Route | Screen | Nav item |
|---|---|---|
| `/sign-in` | Sign in | none |
| `/` | Task list | Tasks |
| `/new` | Submit a task | New task |
| `/task?id=task_…` | Task detail, including approval | none (reached from the list) |
| `/files` | Upload, list and delete the files tasks can search | Files |
| `/settings` | Appearance, access tokens, sign out | Settings |

- Desktop (≥ 1024 px): left sidebar with the four items, the brand mark at the top, and sign out at the bottom. Tablet (768 to 1023 px): the sidebar collapses to a 72 px rail with each icon above a short visible label, so nothing depends on a hover tooltip. Mobile (< 768 px): bottom navigation with the same four items, so it stays under the five-item limit.
- The sidebar uses `--sidebar-*` tokens. The active item has a 3 px `--brand-strong` bar on its leading edge plus `--sidebar-accent` fill, so it does not rely on colour alone.
- Keyboard (desktop only): `Alt + N` opens New task, `Ctrl/⌘ + Enter` submits the prompt, `Esc` closes a dialog, `Ctrl/⌘ + B` collapses the sidebar. Every shortcut uses a modifier, so none fires while typing (WCAG 2.1.4). No shortcut approves, rejects or cancels; those stay deliberate clicks (TM-AI-13).
- Any `401` sends the user to `/sign-in?next=<path>`. `next` is accepted only when it is a same-origin path starting with `/` and not with `//` or `/\`; otherwise it is dropped (open-redirect guard).
- There is no "current user" endpoint, so the UI shows no username or role. It cannot know whether the user may approve, cancel or retry (the `viewer` role and `read` tokens get `403`), so it shows these actions and handles `403` inline: "Your role can't do this in this workspace." See § 12.

### 2.2 Flows

**Proposed.** Request and response details live in [`docs/API_CONTRACTS.md`](docs/API_CONTRACTS.md) § 4; this section only says what the user sees.

| Flow | Steps the user sees | Key rules |
|---|---|---|
| Sign in | Username, password, Sign in. Success goes to `next` or `/`. | One message for every `401`: "Username or password is wrong." It never says which. The button shows a spinner and stays disabled while the request runs. |
| Submit | `/new`: prompt textarea, live character count (1 to 10 000), Start task. Success goes to `/task?id=…`. | The client creates an `Idempotency-Key` on the first press, reuses it for automatic network retries, and makes a new one after success or when the prompt changes (a reused key with a different body is `409`). `429` disables Start task and counts down `Retry-After`: "You've started 60 tasks in the last minute. Try again in 42 s." `503 dispatch_unavailable`: "The task wasn't created. Try again." The prompt is kept in memory only, never in storage. |
| Watch | The task page fetches the snapshot, then opens the event stream. The header shows the status badge and a connection indicator (§ 3.2). | The snapshot is the truth ([API § 7.7](docs/API_CONTRACTS.md#77-snapshot-reconciliation-rule)). Refetch it after every reconnect, `snapshot_required`, `task.stream_error` or `seq` gap. `stream_expired` (after 30 min) reconnects silently with `Last-Event-ID`. Open a stream only on the task page, never per list row: the server allows 10 streams per user. |
| Approve or reject | The approval panel (§ 2.3.5) states the scope, expiry and gate ID, the agent's summary in its own container, an optional reason (≤ 500 characters), and Approve and Reject. | Send the `approval_id` the user saw. On `409 conflict_approval_not_pending`, refetch and say: "This request expired or changed. Review the current state." Disable both buttons at `expires_at`, then refetch. No swipe gestures. Approve uses the primary button and Reject uses the destructive outline button, so neither stands out more than the other. |
| Cancel | Cancel task, then a confirmation: "Cancel this task? The agent stops at its next checkpoint. A cancelled task can't be resumed." The buttons are Keep running and Cancel task. | `202` on a `running` task shows "Cancelling" until the snapshot says `cancelled`. On other states the `202` is already confirmed. `409 conflict_task_terminal`: refetch and show the real state. |
| Retry | On a `failed` task: Retry as new task. Success goes to the new task, which shows "Retry of task_…" linking back. | Retry makes a new task; the failed one never reopens. The source task cannot link forward to its retry: the API has no such field. Use one `Idempotency-Key` per source task per press, so a double tap makes one task. |
| Manage tokens | Settings → Access tokens: a list, then Create token (name 1 to 100, scope Read or Write, expiry 1 to 90 days, default 30). | The secret is shown once in a dialog with Copy and the warning "Copy it now. You won't see it again." Closing the dialog asks for confirmation if Copy was not pressed. Revoke asks for confirmation and names the token. Token routes need a cookie session; a bearer-token client gets `403`: "Manage tokens from the web app." |
| Sign out | Settings, or the bottom of the sidebar. | Clear in-memory state. If the `DELETE` fails, stay on the page and say the user is still signed in; a `401` counts as signed out. |

Every error shows the envelope's `message` as plain text, plus the `request_id` with a Copy button, so the user can report it.

### 2.3 Screens

Wireframes show structure, not pixel layout. `[ ]` is a button and `( )` is a status badge (§ 3). Desktop is 1280 px wide; mobile is 390 px.

#### 2.3.1 Sign in

```text
Desktop                                    Mobile
+----------------------------------------+ +----------------------+
|                                        | | DevFlow AI           |
|          DevFlow AI                    | |                      |
|          Sign in to your workspace     | | Username             |
|          Username [______________]     | | [__________________] |
|          Password [______________]     | | Password             |
|          ! Username or password is     | | [__________________] |
|            wrong.                      | | [ Sign in          ] |
|          [ Sign in                ]    | |                      |
+----------------------------------------+ +----------------------+
```

States: idle, submitting (spinner in the button, inputs disabled), error (inline alert above the button, focus moves to it), offline ("You're offline."). A locked account gets the same `401` as a wrong password, so there is no separate lockout state.

#### 2.3.2 Task list

```text
Desktop
+---------+----------------------------------------------------------+
| DevFlow | Tasks                                [Refresh] [New task]|
|         |----------------------------------------------------------|
| >Tasks  | ! 2 tasks on this page need your approval                |
|  New    |----------------------------------------------------------|
|  Settngs| Status            Prompt                  Created  Updated|
|         | (Needs approval)  Add password reset t…   14:05    14:07  |
|         | (Running)         Fix flaky test in au…   13:58    14:06  |
|         | (Completed)       Upgrade SQLx to 0.9 …   Yesterday        |
|         | (Failed)          Rename the CLI flag …   Yesterday        |
|         |                     [ Load more ]                        |
| Sign out|                                                          |
+---------+----------------------------------------------------------+

Mobile
+----------------------+
| Tasks      [Refresh] |
| ! 2 need approval    |
|----------------------|
| (Needs approval)     |
| Add password reset…  |
| 14:05                |
|----------------------|
| (Running)            |
| Fix flaky test in…   |
|----------------------|
|    [ Load more ]     |
|----------------------|
| Tasks  New  Settings |
+----------------------+
```

- Rows are links to `/task?id=…`. Newest first, 25 per page, Load more uses `next_cursor`. Load more is a button, not infinite scroll.
- The Prompt column needs the API change in § 12. Until then the row shows the task ID in monospace.
- The list has no live stream. It refetches the first page when the window regains focus and when Refresh is pressed, and every 30 s while the page is visible and a row on the first page is not terminal (**Proposed** interval).
- The banner counts only loaded rows; the API cannot filter by status, so there is no approvals inbox (§ 13).
- Empty: "No tasks yet. Describe the work you want done." [New task]. Loading: six skeleton rows that keep the row height. Error: "Couldn't load tasks." [Try again] and the request ID. Offline: the last loaded page stays visible under a banner "You're offline. Showing tasks from 14:07."

#### 2.3.3 Submit a task

```text
Desktop                                        Mobile
+---------+-------------------------------+    +----------------------+
| sidebar | New task                      |    | < New task           |
|         | Describe the work             |    | Describe the work    |
|         | +---------------------------+ |    | +------------------+ |
|         | |                           | |    | |                  | |
|         | |                           | |    | |                  | |
|         | +---------------------------+ |    | +------------------+ |
|         | 1 240 / 10 000                |    | 1 240 / 10 000       |
|         | ! You've started 60 tasks...  |    |----------------------|
|         |        [Cancel] [Start task]  |    | [ Start task       ] |
+---------+-------------------------------+    +----------------------+
```

- The textarea uses 16 px text, so iOS does not zoom it, and grows to 60 % of the viewport height before it scrolls. On mobile, Start task sits in a bar above the on-screen keyboard.
- The counter reads "N / 10 000". It turns `--danger` with the message "Shorten the prompt by N characters" above 10 000, and Start task stays disabled while the prompt is empty or too long.
- Leaving with unsent text asks for confirmation: "Discard this prompt?"

#### 2.3.4 Task detail

```text
Desktop
+---------+-------------------------------------------------------------+
| sidebar | < Tasks                                                     |
|         | (Running)  task_01JQ8Z2K…  [copy]        ● Live  [Cancel task]|
|         |-------------------------------------------------------------|
|         | Prompt                                                      |
|         | Add password reset to this repository and test it.          |
|         |-------------------------------------------------------------|
|         | [approval panel, result or failure panel, by state]         |
|         |-------------------------------------------------------------|
|         | Timeline                                                    |
|         | 14:05:09  Queued                                            |
|         | 14:05:11  Running            worker                         |
|         | 14:07:22  Needs approval     worker                         |
|         |-------------------------------------------------------------|
|         | Details: created, started, finished, attempt, retry of      |
+---------+-------------------------------------------------------------+

Mobile
+----------------------+
| < Tasks     ● Live   |
| (Running)            |
| task_01JQ8Z… [copy]  |
|----------------------|
| Prompt               |
| Add password reset…  |
| [Show all]           |
|----------------------|
| [state panel]        |
|----------------------|
| > Timeline           |
| > Details            |
|----------------------|
| [ Cancel task      ] |
+----------------------+
```

The timeline comes from `task.status_changed` events. It shows time, the new state (with the status icon) and the actor. When events have been pruned it says "History is no longer available." On mobile, Timeline and Details are collapsed sections, and the main action sits in a bottom bar above the safe-area inset.

The panel and actions follow the snapshot:

| Snapshot | Panel | Actions |
|---|---|---|
| Loading | Skeleton header and panel; no status guess | none |
| `404` | "Task not found. It doesn't exist, or you don't have access." [Back to tasks]. One message for both cases (API § 4.6). | none |
| `queued` | "Waiting for a worker." | Cancel task |
| `running` | "The agent is working.", or the current stage: "The agent is planning.", "…carrying out the plan.", "…checking the result." No progress bar: the API sends no percentage (§ 13). | Cancel task |
| `running` with cancellation requested and not confirmed | Badge "Cancelling". "Stopping at the next checkpoint." | none |
| `needs_approval` | Approval panel (§ 2.3.5) | Approve, Reject, Cancel task |
| `blocked` | "Blocked. It can return to Queued." The API records no block reason (§ 13). | Cancel task |
| `completed` | Result panel: summary in the agent-text container, a verification line ("Checks passed" or "Checks failed"), and the badge "Truncated" plus "The result was cut off at the size limit" when `truncated` is true. | none |
| `completed` with `result` null | "Result no longer available." No verification line; the badge is neutral "Completed" with `CircleCheck`, not green, because nothing verified is shown. | none |
| `failed` | Failure panel: "Failed: <reason>", reason text from § 3.3. | Retry as new task |
| `cancelled` | "Cancelled at <time>." | none |

Reconnecting and offline states keep the last snapshot on screen. The connection indicator changes (§ 3.2), and actions stay enabled, because each one is a separate request that reports its own error.

#### 2.3.5 Approval panel

```text
Desktop (inside the task page)                 Mobile (fills the viewport)
+-------------------------------------------+  +----------------------+
| (Needs approval)  Decision needed         |  | (Needs approval)     |
| Scope      tool:repository.write          |  | Scope                |
| Expires    20 Dec 2026, 14:07 (in 23 h)   |  | tool:repository.write|
| Requested  19 Dec 2026, 14:07             |  | Expires in 23 h      |
| Gate       appr_01JQ8ZB3…                 |  | 20 Dec 14:07         |
| +- Written by the agent, not verified --+ |  | +- Written by the ---+|
| | Apply patch to 3 files and run the    | |  | | agent, not       ||
| | test suite.                           | |  | | verified         ||
| +---------------------------------------+ |  | | Apply patch to … ||
| Reason (optional) [___________________]   |  | +------------------+|
|                    [Reject]  [Approve]    |  |----------------------|
+-------------------------------------------+  | [Reject] [Approve]   |
                                               +----------------------+
```

- Platform facts (scope, expiry, requested time and gate ID) are a definition list in the normal text colour. The scope is shown verbatim in monospace and never paraphrased.
- The agent's summary sits in a container with `--muted` fill, a dashed `--border` edge, a quote icon, and the label "Written by the agent, not verified." Long summaries scroll inside a box capped at 40 % of the viewport, so the buttons never scroll away.
- On mobile the decision bar is fixed above the safe-area inset. It shows the scope again in one line next to the buttons.
- Expiry shows the absolute local time and the relative time. Under one hour left, the relative time uses `--warning`. At expiry: "This request expired. The task failed with reason approval expired," then refetch.
- After a decision the panel shows "Approved by you at 14:10" or "Rejected", then the snapshot takes over.

#### 2.3.6 Settings

```text
Desktop                                          Mobile
+---------+------------------------------------+ +----------------------+
| sidebar | Settings                           | | Settings             |
|         | Appearance                         | | Appearance           |
|         | (o) System ( ) Light ( ) Dark      | | (o) System           |
|         |------------------------------------| | ( ) Light ( ) Dark   |
|         | Access tokens         [New token]  | |----------------------|
|         | Name    Scope  Expires  Last used  | | Access tokens        |
|         | laptop  Write  18 Jan   2 h ago [Revoke]| laptop  Write      |
|         | ci      Read   Revoked             | | Expires 18 Jan [Revoke]|
|         |------------------------------------| | [ New token        ] |
|         | [Sign out]                         | | [ Sign out         ] |
+---------+------------------------------------+ +----------------------+
```

- Token list states: loading (three skeleton rows), empty ("No tokens. Create one to use the CLI."), error with Try again, and `403` from a bearer client ("Manage tokens from the web app"). Revoked and expired tokens stay listed in `text-muted-foreground` (never reduced opacity, which would drop below 4.5:1), with the text "Revoked" or "Expired" and no Revoke button.
- The create dialog shows the secret in a read-only monospace field with Copy. The secret is never put in the URL, in storage or in logs, and it is dropped from memory when the dialog closes.

## 3. Status language

### 3.1 Lifecycle states

**Proposed.** There is one treatment per state in `backend/src/task.rs`. Every badge pairs a text label with a [Lucide](https://lucide.dev) icon, so colour is never the only signal. The badge uses the state's text colour on its `-soft` fill. The icon has `aria-hidden="true"`; the label carries the meaning.

| State | Label | Icon | Token pair | Notes |
|---|---|---|---|---|
| `queued` | Queued | `Clock` | `neutral` / `neutral-soft` | |
| `running` | Running | `LoaderCircle` | `info` / `info-soft` | The icon spins only in the task-page header and only without reduced motion. List rows use a static `CircleDot`. |
| `needs_approval` | Needs approval | `ShieldAlert` | `attention` / `attention-soft` | Brand family. List rows also get a 3 px `--attention` leading bar. |
| `completed` | Completed | `CircleCheck` | `success` / `success-soft` | Only when `verification.status` is `passed`. |
| `failed` | Failed | `CircleX` | `danger` / `danger-soft` | Terminal. |
| `cancelled` | Cancelled | `Ban` | `neutral` / `neutral-soft` | Terminal. Same colour as Queued; the icon and label tell them apart. |
| `blocked` | Blocked | `OctagonPause` | `warning` / `warning-soft` | Not terminal. |

States the UI derives from the snapshot:

| Derived state | Condition | Label | Icon | Token pair |
|---|---|---|---|---|
| Cancelling | `running` and `cancellation.requested` and not `confirmed` | Cancelling | `LoaderCircle` (static in lists) | `neutral` / `neutral-soft` |
| Completed, checks failed | `completed` and `verification.status` is `failed` | Completed, checks failed | `TriangleAlert` | `warning` / `warning-soft` |
| Truncated (second badge) | `result.truncated` is true | Truncated | `Scissors` | `warning` / `warning-soft` |
| Retry (second badge) | `retry_of` is set | Retry | `RotateCcw` | `neutral` / `neutral-soft` |

An unknown `status` string renders as a neutral badge with the raw value as text, never as a guessed state.

### 3.2 Connection states

**Proposed.** These states belong to the stream, not to the task. They appear only in the task-page header, never as the task's status.

| State | When | Indicator | Token |
|---|---|---|---|
| Live | Stream open | `Radio` icon and "Live" | `success` |
| Reconnecting | Stream dropped, `stream_expired`, or a retryable `task.stream_error`. Retries with exponential backoff and jitter, from 1 s up to 30 s. | `RefreshCw` icon and "Reconnecting…" | `warning` |
| Offline | `navigator.onLine` is false, or five attempts in a row failed. The page keeps trying every 30 s, quietly. | `WifiOff` icon and "Offline. Showing the state from 14:07." [Reconnect] | `neutral` |
| Ended | The stream closed after a terminal event | No indicator. "Final" in the Details section. | none |

Only Offline is announced to screen readers; Reconnecting is too noisy to announce. A non-retryable `task.stream_error` (for example `unauthenticated`) follows the normal `401` handling.

### 3.3 Terminal reasons

The snapshot does not include the terminal reason. It reaches the client only as `reason` on a replayed `task.status_changed` event, and it is lost once events are pruned (§ 12). The page shows:

| Reason | Text |
|---|---|
| `completed_verified` | Checks passed |
| `completed_partial` | Partly completed |
| `approval_rejected` | Approval was rejected |
| `approval_expired` | Approval expired before anyone decided |
| `verification_failed` | The agent's checks failed |
| `retries_exhausted` | Stopped after repeated errors |
| `budget_exhausted` | Ran out of time (30-minute limit) |
| `policy_denied` | Stopped by a policy rule |
| `internal_error` | Internal error. Report it with the request ID. |
| `cancelled_by_request` | Cancelled |
| missing or unknown | Reason unavailable |

## 4. Tokens

### 4.1 Decisions

**Proposed:**

- **Format:** hex values in CSS custom properties, for Tailwind CSS v4 with `@theme inline` and shadcn/ui's v4 variable names. Hex matches the brand values and the contrast table exactly; oklch would change the computed ratios. Tailwind v3 config is out of scope.
- **Brand mapping.** The brand's Primary `#1A1A1A` is the shadcn `--primary`: near-black primary buttons with white text. Brand Accent `#FF5C35` is **not** the shadcn `--accent`. In shadcn, `--accent` is the neutral hover fill of menus and list items. The brand colour gets its own `--brand` tokens.
- **Accent `#FF5C35`.** It fails 3:1 next to `#FAFAFA` (2.94) and `#F4F4F5` (2.80), and white text on it fails (3.07). The brand colour is kept in `--brand` for fills with `#1A1A1A` text (5.66) and for marks on pure white (3.07). An accessible variant, `--brand-strong` (`#C2410C` light, `#FF7A59` dark), carries text, indicators, `--attention` and `--ring` everywhere else. On `--sidebar-accent` it is only a mark (4.20, passes 3:1), never text.
- **Muted text `#6B7280`.** It passes on `#FFFFFF` (4.83) and `#FAFAFA` (4.63) but fails on the tinted hover, selected and sidebar surfaces (3.92 to 4.40). The brand value is kept as the reference; the `--muted-foreground` token uses the accessible variant `#60666F` in light mode, so one token is safe on every surface.
- **Border `#E5E7EB`** is kept for dividers and card edges, which are decorative (1.24:1). Form controls use `--input` (`#8B9099`, 3.07 and up), because a field's edge is the only thing that identifies it.
- **Background `#FAFAFA`, Surface `#FFFFFF`** (`--card`, `--popover`) and **Primary `#1A1A1A`** (`--foreground`, `--primary`) are kept unchanged.
- `chart-*` tokens are omitted: there are no charts.

### 4.2 CSS

Paste this into `app/globals.css` below the imports that `shadcn init` writes. Components use tokens only (`bg-card`, `text-muted-foreground`, `bg-success-soft text-success`), never raw colours.

```css
@custom-variant dark (&:is(.dark *));

:root {
  color-scheme: light;
  --radius: 0.5rem;

  --background: #FAFAFA;
  --foreground: #1A1A1A;
  --card: #FFFFFF;
  --card-foreground: #1A1A1A;
  --popover: #FFFFFF;
  --popover-foreground: #1A1A1A;
  --primary: #1A1A1A;
  --primary-foreground: #FFFFFF;
  --secondary: #F2F2F3;
  --secondary-foreground: #1A1A1A;
  --muted: #F4F4F5;
  --muted-foreground: #60666F;
  --accent: #F2F2F3;
  --accent-foreground: #1A1A1A;
  --destructive: #B91C1C;
  --destructive-foreground: #FFFFFF;
  --overlay: rgb(0 0 0 / 0.4); /* dialog backdrop */
  --border: #E5E7EB;
  --input: #8B9099;
  --ring: #C2410C;

  --brand: #FF5C35;
  --brand-foreground: #1A1A1A;
  --brand-strong: #C2410C;

  --sidebar: #F4F4F5;
  --sidebar-foreground: #1A1A1A;
  --sidebar-primary: #1A1A1A;
  --sidebar-primary-foreground: #FFFFFF;
  --sidebar-accent: #E7E7EA;
  --sidebar-accent-foreground: #1A1A1A;
  --sidebar-border: #E5E7EB;
  --sidebar-ring: #C2410C;

  --success: #15803D;
  --success-soft: #ECFDF3;
  --warning: #A16207;
  --warning-soft: #FEF9E7;
  --danger: #B91C1C;
  --danger-soft: #FEF2F2;
  --info: #1D4ED8;
  --info-soft: #EFF6FF;
  --attention: #C2410C;
  --attention-soft: #FFF1EC;
  --neutral: #4B5563;
  --neutral-soft: #F3F4F6;
}

.dark {
  color-scheme: dark;

  --background: #141414;
  --foreground: #EDEDED;
  --card: #1C1C1C;
  --card-foreground: #EDEDED;
  --popover: #232323;
  --popover-foreground: #EDEDED;
  --primary: #F2F2F2;
  --primary-foreground: #1A1A1A;
  --secondary: #262626;
  --secondary-foreground: #EDEDED;
  --muted: #262626;
  --muted-foreground: #A3A3A3;
  --accent: #2A2A2A;
  --accent-foreground: #EDEDED;
  --destructive: #F87171;
  --destructive-foreground: #1A1A1A;
  --overlay: rgb(0 0 0 / 0.6);
  --border: #2E2E2E;
  --input: #6E6E6E;
  --ring: #FF7A59;

  --brand: #FF5C35;
  --brand-foreground: #1A1A1A;
  --brand-strong: #FF7A59;

  --sidebar: #181818;
  --sidebar-foreground: #EDEDED;
  --sidebar-primary: #F2F2F2;
  --sidebar-primary-foreground: #1A1A1A;
  --sidebar-accent: #262626;
  --sidebar-accent-foreground: #EDEDED;
  --sidebar-border: #2E2E2E;
  --sidebar-ring: #FF7A59;

  --success: #4ADE80;
  --success-soft: #0F2A1B;
  --warning: #FACC15;
  --warning-soft: #2A230A;
  --danger: #F87171;
  --danger-soft: #2E1414;
  --info: #60A5FA;
  --info-soft: #0F1E36;
  --attention: #FF8A66;
  --attention-soft: #33190F;
  --neutral: #A3A3A3;
  --neutral-soft: #262626;
}

@theme inline {
  --color-background: var(--background);
  --color-foreground: var(--foreground);
  --color-card: var(--card);
  --color-card-foreground: var(--card-foreground);
  --color-popover: var(--popover);
  --color-popover-foreground: var(--popover-foreground);
  --color-primary: var(--primary);
  --color-primary-foreground: var(--primary-foreground);
  --color-secondary: var(--secondary);
  --color-secondary-foreground: var(--secondary-foreground);
  --color-muted: var(--muted);
  --color-muted-foreground: var(--muted-foreground);
  --color-accent: var(--accent);
  --color-accent-foreground: var(--accent-foreground);
  --color-destructive: var(--destructive);
  --color-destructive-foreground: var(--destructive-foreground);
  --color-overlay: var(--overlay);
  --color-border: var(--border);
  --color-input: var(--input);
  --color-ring: var(--ring);
  --color-brand: var(--brand);
  --color-brand-foreground: var(--brand-foreground);
  --color-brand-strong: var(--brand-strong);
  --color-sidebar: var(--sidebar);
  --color-sidebar-foreground: var(--sidebar-foreground);
  --color-sidebar-primary: var(--sidebar-primary);
  --color-sidebar-primary-foreground: var(--sidebar-primary-foreground);
  --color-sidebar-accent: var(--sidebar-accent);
  --color-sidebar-accent-foreground: var(--sidebar-accent-foreground);
  --color-sidebar-border: var(--sidebar-border);
  --color-sidebar-ring: var(--sidebar-ring);
  --color-success: var(--success);
  --color-success-soft: var(--success-soft);
  --color-warning: var(--warning);
  --color-warning-soft: var(--warning-soft);
  --color-danger: var(--danger);
  --color-danger-soft: var(--danger-soft);
  --color-info: var(--info);
  --color-info-soft: var(--info-soft);
  --color-attention: var(--attention);
  --color-attention-soft: var(--attention-soft);
  --color-neutral: var(--neutral);
  --color-neutral-soft: var(--neutral-soft);

  --radius-sm: calc(var(--radius) - 4px);
  --radius-md: calc(var(--radius) - 2px);
  --radius-lg: var(--radius);
  --radius-xl: calc(var(--radius) + 4px);

  --font-sans: "Inter Variable", "Inter", ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
  --font-mono: ui-monospace, "SF Mono", "Cascadia Mono", "Roboto Mono", Consolas, monospace;
}

@layer base {
  * { @apply border-border; }
  body { @apply bg-background text-foreground font-sans antialiased; }
  :focus-visible { outline: 2px solid var(--ring); outline-offset: 2px; }
}
```

## 5. Contrast

**Method.** WCAG 2.2 relative luminance in sRGB: ratio = (L1 + 0.05) / (L2 + 0.05). The minimum is 4.5:1 for text, including badge text, which is small, and 3:1 for non-text marks (input edges, focus rings, indicator bars). A script computed every ratio below from the values in § 4.2. Its own self-check asserts black on white = 21.00 and `#777777` on white = 4.48. All pairs in the main table pass in both themes. The script is not tracked in the repository; rerun an equivalent check whenever a token changes.

| Pair | Use | Min | Light | Dark |
|---|---|---|---|---|
| `foreground` on `background` | body text | 4.5:1 | 16.67 | 15.74 |
| `card-foreground` on `card` | card text | 4.5:1 | 17.40 | 14.56 |
| `popover-foreground` on `popover` | menu text | 4.5:1 | 17.40 | 13.42 |
| `primary-foreground` on `primary` | primary button | 4.5:1 | 17.40 | 15.55 |
| `secondary-foreground` on `secondary` | secondary button | 4.5:1 | 15.56 | 12.93 |
| `muted-foreground` on `background` | metadata on page | 4.5:1 | 5.55 | 7.30 |
| `muted-foreground` on `card` | metadata on card | 4.5:1 | 5.79 | 6.76 |
| `muted-foreground` on `muted` | metadata on muted | 4.5:1 | 5.27 | 6.00 |
| `muted-foreground` on `popover` | metadata in menu | 4.5:1 | 5.79 | 6.23 |
| `muted-foreground` on `accent` | metadata in hovered menu item | 4.5:1 | 5.17 | 5.69 |
| `muted-foreground` on `sidebar` | metadata in sidebar | 4.5:1 | 5.27 | 7.04 |
| `muted-foreground` on `sidebar-accent` | metadata in active sidebar item | 4.5:1 | 4.69 | 6.00 |
| `accent-foreground` on `accent` | hovered menu item | 4.5:1 | 15.56 | 12.26 |
| `destructive-foreground` on `destructive` | destructive button | 4.5:1 | 6.47 | 6.29 |
| `destructive` on `card` | destructive outline and error text | 4.5:1 | 6.47 | 6.16 |
| `brand-foreground` on `brand` | text on brand fill | 4.5:1 | 5.66 | 5.66 |
| `brand` on `card` | brand fill edge on card | 3:1 | 3.07 | 5.55 |
| `brand-strong` on `background` | brand text or indicator on page | 4.5:1 | 4.96 | 7.18 |
| `brand-strong` on `card` | brand text or indicator on card | 4.5:1 | 5.18 | 6.64 |
| `brand-strong` on `muted` | brand indicator on muted | 4.5:1 | 4.71 | 5.89 |
| `brand-strong` on `sidebar` | active-item indicator in sidebar | 4.5:1 | 4.71 | 6.92 |
| `brand-strong` on `sidebar-accent` | active-item bar on active sidebar item | 3:1 | 4.20 | 5.89 |
| `sidebar-foreground` on `sidebar` | sidebar text | 4.5:1 | 15.83 | 15.17 |
| `sidebar-accent-foreground` on `sidebar-accent` | active sidebar item | 4.5:1 | 14.10 | 12.93 |
| `sidebar-primary-foreground` on `sidebar-primary` | sidebar primary | 4.5:1 | 17.40 | 15.55 |
| `input` on `card` | input edge on card | 3:1 | 3.21 | 3.34 |
| `input` on `background` | input edge on page | 3:1 | 3.07 | 3.61 |
| `ring` on `background` | focus ring on page | 3:1 | 4.96 | 7.18 |
| `ring` on `card` | focus ring on card | 3:1 | 5.18 | 6.64 |
| `ring` on `sidebar-accent` | focus ring on active sidebar item | 3:1 | 4.20 | 5.89 |
| `sidebar-ring` on `sidebar` | focus ring in sidebar | 3:1 | 4.71 | 6.92 |
| `primary` on `background` | primary button edge | 3:1 | 16.67 | 16.46 |
| `border` on `card` | decorative divider (exempt) | none | 1.24 | 1.25 |
| `success` on `success-soft` | success badge text and icon | 4.5:1 | 4.76 | 8.81 |
| `success` on `card` | success text on card | 4.5:1 | 5.02 | 9.78 |
| `success` on `background` | success text on page | 4.5:1 | 4.81 | 10.57 |
| `warning` on `warning-soft` | warning badge text and icon | 4.5:1 | 4.67 | 10.21 |
| `warning` on `card` | warning text on card | 4.5:1 | 4.92 | 11.13 |
| `warning` on `background` | warning text on page | 4.5:1 | 4.72 | 12.03 |
| `danger` on `danger-soft` | danger badge text and icon | 4.5:1 | 5.91 | 6.19 |
| `danger` on `card` | danger text on card | 4.5:1 | 6.47 | 6.16 |
| `danger` on `background` | danger text on page | 4.5:1 | 6.20 | 6.66 |
| `info` on `info-soft` | info badge text and icon | 4.5:1 | 6.16 | 6.56 |
| `info` on `card` | info text on card | 4.5:1 | 6.70 | 6.70 |
| `info` on `background` | info text on page | 4.5:1 | 6.42 | 7.25 |
| `attention` on `attention-soft` | needs-approval badge text and icon | 4.5:1 | 4.70 | 7.06 |
| `attention` on `card` | attention text on card | 4.5:1 | 5.18 | 7.37 |
| `attention` on `background` | attention text on page | 4.5:1 | 4.96 | 7.96 |
| `neutral` on `neutral-soft` | queued, cancelled and cancelling badge | 4.5:1 | 6.87 | 6.00 |
| `neutral` on `card` | neutral text on card | 4.5:1 | 7.56 | 6.76 |
| `neutral` on `background` | neutral text on page | 4.5:1 | 7.24 | 7.30 |

Brand values as given, and why § 4.1 adds variants:

| Brand hex | On | Ratio | Min | Verdict |
|---|---|---|---|---|
| `#FF5C35` | `#FFFFFF` | 3.07 | 3:1 | passes |
| `#FF5C35` | `#FAFAFA` | 2.94 | 3:1 | fails: use `--brand-strong` |
| `#FF5C35` | `#F4F4F5` | 2.80 | 3:1 | fails: use `--brand-strong` |
| `#FFFFFF` | `#FF5C35` | 3.07 | 4.5:1 | fails: use `#1A1A1A` text on brand fills |
| `#1A1A1A` | `#FF5C35` | 5.66 | 4.5:1 | passes |
| `#6B7280` | `#FFFFFF` | 4.83 | 4.5:1 | passes |
| `#6B7280` | `#FAFAFA` | 4.63 | 4.5:1 | passes |
| `#6B7280` | `#F4F4F5` | 4.40 | 4.5:1 | fails: token uses `#60666F` |
| `#6B7280` | `#F2F2F3` | 4.32 | 4.5:1 | fails: token uses `#60666F` |
| `#6B7280` | `#E7E7EA` | 3.92 | 4.5:1 | fails: token uses `#60666F` |
| `#E5E7EB` | `#FFFFFF` | 1.24 | 3:1 | fails: dividers only; form controls use `--input` |

shadcn defaults that blend tokens with transparency:

| shadcn default | Colour | On | Ratio | Min | Verdict |
|---|---|---|---|---|---|
| `ring-ring/50` on light card | `#E0A086` | `#FFFFFF` | 2.20 | 3:1 | fails: use the full-opacity ring (§ 8) |
| `ring-ring/50` on dark page | `#8A4736` | `#141414` | 2.66 | 3:1 | fails: use the full-opacity ring (§ 8) |
| `dark:bg-input/30` fill: text | `#EDEDED` | `#353535` | 10.48 | 4.5:1 | passes |
| `dark:bg-input/30` fill: placeholder | `#A3A3A3` | `#353535` | 4.86 | 4.5:1 | passes |

Ratios are computed, not measured on screens. Check them again in each platform's web view (§ 9).

## 6. Theme switching

**Proposed.**

- The preference is one of System (the default), Light or Dark. It is stored in `localStorage` under `devflow-theme`. It is not sensitive and is not sent to the server.
- A small **external** script, `/theme.js`, is loaded synchronously in `<head>` before the body renders. It reads the preference, resolves System through `matchMedia('(prefers-color-scheme: dark)')`, sets or removes the `dark` class on `<html>`, and listens for system changes while the preference is System. Because the script is external, `script-src 'self'` allows it without `'unsafe-inline'`; the framework's own inline scripts are covered by hashes ([web foundation design](docs/superpowers/specs/2026-12-19-web-foundation-design.md)) (Tauri row in [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md)). Do not use a theme library that injects an inline script. If the script fails, the page renders in light mode.
- `color-scheme` is set per theme (§ 4.2), so scrollbars, form controls and the Tauri web view follow the theme.
- The control is a radio group in Settings → Appearance. Changing it takes effect immediately, without a transition on colours.

## 7. Type, space, shape, motion

**Proposed.**

**Typeface.** Inter (variable, Latin subset, one self-hosted `woff2`, `font-display: swap`) with the system sans fallback. Code, IDs, scopes and secrets use the system monospace stack; no monospace font is shipped. Nothing loads from a font CDN, so the app works offline in Tauri and needs no extra CSP origin.

| Role | Size / line height | Weight | Use |
|---|---|---|---|
| Page title | 24 / 32 px | 600 | One per screen |
| Section title | 18 / 28 px | 600 | Panel headings |
| Body | 16 / 24 px | 400 | Prompt, result and approval summary, inputs |
| UI text | 14 / 20 px | 400 or 500 | Tables, buttons, navigation, metadata |
| Small | 12 / 16 px | 500 | Badges, counters, timestamps; the smallest size |
| Mono | 13 / 20 px | 400 | IDs, scopes, token secrets |

- Use sentence case everywhere: no all-caps labels and no letter-spaced eyebrow labels.
- Use tabular numerals (`tabular-nums`) for times, counters and durations.
- Keep prose under 80 characters per line (`max-w-prose`).
- Preserve whitespace in agent text (`whitespace-pre-wrap`) and wrap long tokens (`break-words`).

**Spacing.** 4 px base, using Tailwind's default scale only: 4, 8, 12, 16, 24, 32, 48, 64 px. Use 16 px padding inside cards and 24 px between sections. Table rows are 44 px tall on desktop; mobile list items are at least 56 px.

**Radii.** `--radius` is 8 px. Use `rounded-sm` (4 px) for badges and inputs, `rounded-md` (6 px) for buttons, `rounded-lg` (8 px) for cards and `rounded-xl` (12 px) for dialogs and sheets. Badges are not pills: the radius follows hierarchy, not habit.

**Elevation.** Light mode: cards have a border and no shadow; popovers and menus use `shadow-md`; dialogs use `shadow-lg` over a `#000` scrim at 40 %. Dark mode: no shadows. Elevation is the surface step from `background` to `card` to `popover`.

**Motion.** Hover and press feedback takes 100 ms. Enter animations take 150 to 200 ms with ease-out; exits take 120 ms. Animate only `opacity` and `transform`.

- Allowed: dialog and sheet enter and exit, toast slide-in, the header spinner on Running, and the skeleton shimmer.
- Not allowed: page-load choreography, row entrance animations, or animating a list when it refreshes.
- With `prefers-reduced-motion: reduce`, motion is replaced by an instant change, the spinner becomes a static icon, and the shimmer becomes a flat fill.

## 8. Components

Primitives are shadcn/ui components styled with the tokens (`frontend/components/ui/`), built on Radix (owner-approved, 2026-12-21; [design](docs/superpowers/specs/2026-12-21-shadcn-design.md)). `components/shared.tsx` holds what the screens share.

**Proposed rules:**

- **Buttons:** `default` (primary) is the main action of a screen, at most one per view. Use `secondary` and `outline` for others, `ghost` for toolbar icons with an accessible name, and `destructive` (outline on the approval panel, solid in confirmation dialogs) for Reject, Cancel task and Revoke. Do not use the brand fill on buttons.
- **Focus:** after adding a component, replace `focus-visible:ring-ring/50` with a full-opacity `ring-ring` 2 px ring with a 2 px offset. The half-opacity ring fails 3:1 (§ 5).
- **Status badge:** one `StatusBadge` component maps a state to its label, icon and token pair (§ 3). No component colours a status by itself.
- **Agent text:** one `AgentText` component renders model-written strings as React text nodes. Never use `dangerouslySetInnerHTML`, Markdown or links built from that text. It strips control and text-direction characters (U+202A to U+202E and U+2066 to U+2069) before display. The same applies to every server string, including error messages and approval scopes.
- **Toasts** confirm completed actions ("Task started", "Token revoked"). They are never the only place an error appears; errors stay inline next to their cause.
- **Confirmation** uses Alert Dialog. Cancel task, Revoke and Discard prompt name the object and the consequence. Approve and Reject need no second dialog; the approval panel already is the confirmation.

Every async surface accounts for: idle or empty, loading (skeleton), running, needs approval, completed, blocked, failed (terminal), cancelled, and disconnected or reconnecting. § 2.3 gives the content for each.

**Two corrections to that list, both resolved against the authoritative documents:**

1. **"Permission denied" is deliberately not a distinct state.** [`docs/API_CONTRACTS.md`](docs/API_CONTRACTS.md) § 4.6 makes a resource outside the caller's authorization boundary indistinguishable from a nonexistent one (a uniform `not_found`), on purpose, to prevent enumeration. A distinct "permission denied" surface is therefore **unreachable** and, if built, would leak the very distinction the API refuses to reveal. Render the `not_found` response as an ordinary not-found state. Do not try to infer authorization failures from response shape. A `403` on an action (role or token scope) is different: it is about an operation on a task the user can already see, and it is shown inline (§ 2.1).
2. **`failed` is terminal.** A "Retry" control on a `failed` task calls `POST /api/v1/tasks/{task_id}/retry`, which creates a **new task** linked by `retry_of` (`docs/API_CONTRACTS.md` § 4.7). Show it as a new task, never as the failed one reopening.

## 9. Layout and platforms

- Desktop: persistent navigation, a clear task list and detail hierarchy, and a readable timeline. The content column is at most 1120 px wide; the prompt and result are at most 80 characters per line.
- Tablet: collapsible navigation and adaptive panels.
- Mobile: put task state, approvals and core task actions first. Secondary metadata goes in collapsible sections.
- Avoid fixed widths that cause viewport overflow. Only the token table may scroll horizontally.
- Keep focus visible and keyboard navigation predictable.

One UI ships to the web and, through Tauri 2, to Windows 11, macOS, Android, and iOS.

- Touch targets are at least 44×44 px with at least 8 px between them; nothing depends on hover.
- Respect safe-area insets and the on-screen keyboard; support the Android back action and the iOS swipe-back gesture.
- Under 768 px use bottom navigation with at most five items; on desktop use a sidebar and keyboard shortcuts.
- Follow the system light or dark setting and reduced-motion preference (§ 6).
- Approval screens show the exact action, scope and expiry without scrolling past the decision buttons, and never use swipe to approve (§ 2.3.5).
- Check each release on every shipped platform; system web views render differently.
- A deep link to `/task?id=…` only opens the task. It never approves, submits or cancels (Tauri row in the threat model).

## 10. Accessibility

- Target WCAG 2.2 AA where practical.
- Use semantic HTML, labels, accessible names, logical heading order, visible focus, keyboard-operable controls, and sufficient contrast (§ 5).
- Announce meaningful asynchronous state changes without flooding screen readers with every update. Use one polite live region per task page, announcing only status changes ("Task needs approval", "Task completed"), and an assertive announcement only for an expiring approval (under 5 minutes left) and for Offline.
- Support reduced motion and zoom up to 200 % without loss of content or function.
- Confirmation dialogs identify the action and its consequence; destructive actions need clear confirmation where appropriate.
- Moving focus: after navigation, focus goes to the page title. After an inline error, focus goes to the error. After a dialog closes, focus returns to the control that opened it.

## 11. Performance and implementation

- The app is a static export: render what is static at build time and fetch live data in Client Components.
- Lazy-load expensive editors and visualizations.
- Avoid unnecessary client dependencies and duplicated state.
- Use stable keys and targeted state updates. Apply stream events through one reducer keyed by `seq`, and batch renders to at most one per animation frame.
- Measure bundle size, Core Web Vitals and interaction responsiveness before and after major UI changes. [`docs/PERFORMANCE.md`](docs/PERFORMANCE.md) owns the budgets.
- Define tokens as CSS variables and map them into Tailwind and shadcn through § 4.2. `frontend/app/globals.css` holds that block.
- Do not create a second, competing token system, and do not let a third-party skill's palette override this document's brand values. The generic design-system skills under the gitignored `.agents`, `.claude` and `.opencode` trees may supply mechanics, never design authority.
- Avoid one-off colours, spacing, radii and motion values.

## 12. API changes this design needs

**Proposed.** The prompt, its list preview and the terminal reason were added on 2026-12-19 (API § 4); this one is not in the API. Contracts belong in [`docs/API_CONTRACTS.md`](docs/API_CONTRACTS.md); the owner decides.

| Change | Why | Until it exists |
|---|---|---|
| Return the caller's role or allowed actions (`allowed_transitions`, § 4.2 of the contracts) | Hide actions the caller can't take, instead of failing with `403` | Show the actions and handle `403` inline |

## 13. Later

These need data the API does not provide, so they are not designed yet: progress bars and percentages, token and cost usage, model and tool names, logs (`task.log`), artifacts and diffs, a block reason (`task.blocked` `reason` and `requires`), a status filter, search, an approvals inbox, a forward link from a failed task to its retry, notifications, and sign-in for the native apps (the native sign-in flow in ADR 0012 is still **Proposed**).

## 14. Owner decisions

All **Unresolved** until the owner reviews this document:

1. Brand orange reserved for "needs your decision", focus and the active nav item (§ 1). Needs approval and the focus ring are both orange; they differ by shape, icon and text.
2. The accessible variants `#C2410C` (brand text, ring, attention) and `#60666F` (muted text) in light mode (§ 4.1).
3. Queued, Cancelled and Cancelling share the neutral treatment; their icons and labels tell them apart (§ 3.1).
4. Approve as a near-black primary button rather than an orange one, to avoid prompting reflex approval (§ 2.2).
5. The dark palette (§ 4.2), which has no brand precedent.
6. Theme switching by an external blocking script (§ 6).
7. List refresh every 30 s while visible, rather than a list event stream (§ 2.3.2).
8. Inter self-hosted, with system monospace (§ 7).
