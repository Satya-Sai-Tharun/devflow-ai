# DevFlow design system

**Status: Proposed.** Sections 1 to 3, 8, 9 and 12 to 14 were rewritten on 2026-12-22 for the desktop app and are not built. Sections 4 to 7, 10 and 11 (tokens, contrast, themes, type) carry over from 0.2.0, where `frontend/` uses them. Use shadcn/ui parts; do not add a second component system.

Contents: [1 Direction](#1-direction) · [2 Screens](#2-screens) · [3 Status language](#3-status-language) · [4 Tokens](#4-tokens) · [5 Contrast](#5-contrast) · [6 Theme switching](#6-theme-switching) · [7 Type, space, shape, motion](#7-type-space-shape-motion) · [8 Components](#8-components) · [9 Layout and platforms](#9-layout-and-platforms) · [10 Accessibility](#10-accessibility) · [11 Performance and implementation](#11-performance-and-implementation) · [12 Wording](#12-wording) · [13 Later](#13-later) · [14 Owner decisions](#14-owner-decisions)

## 1. Direction

DevFlow works for minutes while the user does something else. The window must answer three questions at a glance: **what is it doing, does it need me, and can I trust the result?**

- **Neutral by default.** Near-black on near-white, and the reverse in dark mode.
- **Brand orange means "you need to act".** It marks waiting approvals, the active navigation item and keyboard focus. It is never decoration, a link or a normal button.
- **The change is the main thing.** The diff gets the most space. Chat, cost and details support it.
- **Plain words.** Say "Not checked", not "completed_partial".

## 2. Screens

### 2.1 Map

The app is a static export, so routes carry IDs in the query string.

| Route | Screen |
|---|---|
| `/welcome` | First start, until a provider and a project exist |
| `/` | Tasks of the chosen project, with the new-task box on top |
| `/task?id=…` | One task: activity, changes, checks |
| `/project?id=…` | Project settings: commands, always-allowed commands, model |
| `/settings` | Providers, limits, appearance, updates, data |

The sidebar lists projects, each with a count of tasks that wait for the user, then "Open project" and "Settings". Below 768 px it becomes a menu button.

Keys: `Ctrl/⌘ N` focuses the new-task box, `Ctrl/⌘ Enter` starts, `Ctrl/⌘ 1/2/3` switches the task's tabs, `Esc` closes a dialog. No key approves, applies or discards.

### 2.2 First start

```text
+--------------------------------------------------------------+
|  DevFlow                                      Step 1 of 3     |
|                                                              |
|  Where should the model run?                                 |
|  (•) With a provider, using my API key                       |
|      [Anthropic] [OpenAI] [Google Gemini] [OpenRouter]       |
|  ( ) On this computer, free                                  |
|      [Ollama] [LM Studio]                                    |
|  ( ) Another compatible server                               |
|                                                              |
|  API key [••••••••••••••••••••••]   Get a key (opens browser)|
|  Stored in your system keychain. Sent only to Anthropic.     |
|                                                              |
|  [Test]   Connected. Model [ choose a model        v]        |
|                                                   [Continue] |
+--------------------------------------------------------------+
```

Step 2 opens a folder. Step 3 shows the suggested setup and check commands for editing, and says: "DevFlow runs these commands on your computer without asking again. Your code is sent to Anthropic while a task runs." The provider's name replaces Anthropic.

If Git is missing, a page before step 1 says how to install it and has "Check again".

### 2.3 Tasks

```text
+-----------+--------------------------------------------------+
| Projects  | my-app                              main  [ ⚙ ]  |
| ● my-app 1| +----------------------------------------------+ |
|   website | | What should change?                          | |
|           | |                                              | |
|           | | Claude …  v   Limit US$2.00 v        [Start] | |
|           | +----------------------------------------------+ |
|           | ! 3 files have uncommitted changes. They will    |
|           |   not be part of the task.                       |
|           |--------------------------------------------------|
|           | ◆ Needs you    Add password reset        2 min   |
|           | ○ Working      Fix the flaky login test  5 min   |
|           | ✓ Checks passed  Add --json to export    1 h     |
|           |                  +120 −8 · 4 files · Not applied |
| + Open    | ✕ Failed       Upgrade the parser        3 h     |
| Settings  |                                                  |
+-----------+--------------------------------------------------+
```

- Tasks that need the user come first, then running, then newest.
- A finished change that is not applied yet says so, because it is unfinished business.
- Empty: "Describe a change to get started." with three example prompts that fill the box.

### 2.4 Task

```text
+--------------------------------------------------------------+
| < Add --json to export            ✓ Checks passed  [Cancel…] |
| [Activity]  [Changes 4]  [Checks 2]      38k tokens · $0.21  |
|--------------------------------------------------------------|
| Plan                                                         |
|  ✓ Find the export command                                   |
|  ○ Add the flag                                              |
|  · Test it                                                   |
|                                                              |
| I'll look at how export prints its rows.                     |
|  > Read src/export.ts                                        |
|  > Searched "printRows"  6 matches                           |
|  > Edited src/export.ts  +14 −2                              |
|  > Ran npm test  exit 0  8 s                          [show] |
|--------------------------------------------------------------|
| [ Apply to my folder ]  [Keep as branch]  [Discard…]         |
| Ask for more: [                                   ] [Send]   |
+--------------------------------------------------------------+
```

- **Activity:** the agent's text, and one line for each tool call that opens to show its output. New lines keep the view at the bottom only when it already was there.
- **Changes:** file list on the left and a unified diff on the right, or a side-by-side view when wide. Changed test files and check configuration have the badge "Test changed".
- **Checks:** each check in each round, with its output.
- The action bar appears when a change set exists. Before that it holds only Cancel.
- After Apply: "Applied to my-app. The edits are uncommitted." After a refusal it names the files and offers Keep as branch.

### 2.5 Approval

```text
+--------------------------------------------------------------+
| ◆ DevFlow wants to run a command                             |
|                                                              |
|   npm install zod                                            |
|                                                              |
|   In: the task's copy of my-app                              |
|   It runs on your computer with your rights.                 |
|                                                              |
|  [Allow once]  [Always allow in my-app]  [Decline]  [Stop]   |
+--------------------------------------------------------------+
```

- It sits above the action bar in every tab. Focus moves to its heading, never to a button.
- The command is monospace, wraps, shows its line breaks, and is never shortened.
- The words around the command come from DevFlow. The agent's own reason is below, in an agent-text box labelled "The agent says".
- The first time ever, a dialog explains what allowing means before the choice is accepted.
- When the window is not in front, a system notification says "my-app needs you". It holds no command text.

### 2.6 Settings

Providers (add, test, replace key, remove), default limits, appearance, updates (off until chosen), and data: the folder, its size, "Create diagnostics file" with a preview, and "Delete all DevFlow data".

## 3. Status language

### 3.1 Task states

One `StatusBadge` maps each state to a label, a [Lucide](https://lucide.dev) icon and a token pair. The label carries the meaning; the icon is hidden from screen readers.

| State | Label | Icon | Tokens |
|---|---|---|---|
| `queued` | Waiting | `Clock` | `neutral` |
| `running` | Preparing, Working or Checking, from `stage` | `LoaderCircle`; static in lists | `info` |
| `needs_approval` | Needs you | `ShieldAlert` | `attention` |
| `blocked` | Paused | `OctagonPause` | `warning` |
| `completed`, verified | Checks passed | `CircleCheck` | `success` |
| `completed`, partial | Not checked | `Circle` | `neutral` |
| `failed`, verification | Checks failed | `TriangleAlert` | `warning` |
| `failed`, other | Failed | `CircleX` | `danger` |
| `cancelled` | Cancelled | `Ban` | `neutral` |

`running` with a cancel request shows "Stopping". An unknown state shows its raw name in neutral. Green is used only for checks that passed.

### 3.2 Change status

| `change_sets.status` | Label |
|---|---|
| `open` | Not applied |
| `applied` | Applied |
| `branch_kept` | Kept as branch, with its name and Copy |
| `discarded` | Discarded |

### 3.3 Why it stopped

| Reason | Text | Action offered |
|---|---|---|
| `verification_failed` | The agent could not make the checks pass. | See checks, Ask for more |
| `approval_rejected` | You stopped the task. | Ask for more |
| `approval_expired` | Nobody answered for 7 days. | Ask for more |
| `retries_exhausted` | The model kept sending replies DevFlow could not use. | Ask for more, choose another model |
| `internal_error` | Something went wrong in DevFlow. | Create diagnostics file |
| `provider_auth` | {provider} refused the key. | Replace key |
| `provider_credit` | {provider} says there is no credit left. | Continue, choose another model |
| `provider_unavailable` | {provider} is not answering. | Continue, choose another model |
| `budget_reached` | The task reached its limit. | Raise limit and continue |
| `interrupted` | DevFlow was closed while working. | Continue |
| `setup_failed` | The setup command failed. | See output, edit command |
| `workspace_missing` | The task's copy was deleted. | Cancel task |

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
- A small **external** script, `/theme.js`, is loaded synchronously in `<head>` before the body renders. It reads the preference, resolves System through `matchMedia('(prefers-color-scheme: dark)')`, sets or removes the `dark` class on `<html>`, and listens for system changes while the preference is System. Because the script is external, `script-src 'self'` allows it without `'unsafe-inline'`; the framework's own inline scripts are covered by hashes ([web foundation design](https://github.com/Satya-Sai-Tharun/devflow-ai/blob/v0.2.0/docs/superpowers/specs/2026-12-19-web-foundation-design.md)) (Tauri row in [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md)). Do not use a theme library that injects an inline script. If the script fails, the page renders in light mode.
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

Primitives are shadcn/ui parts on Radix in `frontend/components/ui/`.

- **Buttons:** at most one primary button in a view. `outline` for others, `ghost` for toolbar icons with a name, `destructive` for Discard, Delete and Stop. The brand colour is never a button fill.
- **Focus:** a full-opacity 2 px `ring-ring` with a 2 px offset. Replace the half-opacity ring that new shadcn/ui parts come with; it fails 3:1 (§ 5).
- **`StatusBadge`** is the only thing that colours a state.
- **`AgentText`** shows every string that comes from a model, file or command. It renders text nodes and removes control and text-direction characters. In the Activity tab it may format paragraphs, lists and code blocks by itself. It makes no links, images or HTML.
- **`DiffView`** shows one file: line numbers, `+` and `−` signs as well as colour, "Show more" after 2,000 lines, and a plain message for binary files.
- **`CommandText`** shows a command (§ 2.5).
- **Toasts** confirm a finished action. An error is shown next to its cause, never only in a toast.
- **Confirmation dialogs** are used for Cancel, Discard and Delete. They name the object and the consequence: "Discard this change? 4 changed files will be deleted. This cannot be undone."

Every surface handles loading, empty, error and ready.

## 9. Layout and platforms

- The window is 1100 × 760 at first and works down to 480 px wide.
- From 1024 px: sidebar and content. The Changes tab uses the full width; text stays under 80 characters per line.
- Use the system's own title bar, file dialog, notifications and menus. On macOS use `⌘` in shortcuts and labels.
- System web views differ, so check each release on Windows, macOS and Linux.
- Targets are at least 32 × 32 px, and 44 × 44 px in the action bar and approval panel.
- Close with work running: "2 tasks are working. They will pause and you can continue them later." [Keep open] [Close].

## 10. Accessibility

- Target WCAG 2.2 AA where practical.
- Use semantic HTML, labels, accessible names, logical heading order, visible focus, keyboard-operable controls, and sufficient contrast (§ 5).
- Use one polite live region per task page. Announce only status changes ("Needs you", "Checks passed"), never each activity line.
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

## 12. Wording

- Name the user's things: "my-app", not "the workspace". Never show an internal name such as `needs_approval`.
- A button says what happens: "Apply to my folder", not "OK".
- An error says what happened and what to do, without blame.
- Money: `$0.21`, and "under $0.01". Unknown price: "Price unknown", with the tokens.
- Do not promise: "Checks passed", never "Correct" or "Safe".

## 13. Later

Editing the diff in the app, comments on lines, several windows, choosing parts of a change to apply, and pull requests.

## 14. Owner decisions

**Unresolved** until the owner has seen the screens in M5:

1. Orange only for "you need to act", focus and the active item.
2. Four choices in the approval panel, with Allow once first.
3. Green only when checks passed, so a finished but unchecked task looks neutral.
4. The dark palette (§ 4.2).
5. Whether the name stays "DevFlow AI" or becomes "DevFlow". The documents use both; the app needs one.
