// A small engine inside the page, in the place of the Tauri shell.
import { test as base, expect, type Locator, type Page } from "@playwright/test";

/** `ready` has a project and a task that asks before a command; without it, nothing is set up. */
export async function fakeEngine(page: Page, ready = false) {
  await page.addInitScript(install, ready);
}

// Runs in the page, so it uses nothing from outside itself.
function install(ready: boolean) {
  const provider = {
    id: "a", kind: "anthropic", name: "Anthropic", base_url: "https://api.anthropic.com", needs_key: true,
    default_model: "model-1", has_key: true, last_checked_at: null, last_check_error: null, created_at: 0,
  };
  const project = {
    id: "p", name: "my-app", path: "/code/my-app", provider_id: "a", model: null, setup_command: null, container_image: null, container_network: false,
    created_at: 0, last_opened_at: 0, checks: [{ name: "test", command: "npm test", timeout_s: 600 }],
  };
  const task = {
    id: "t", project_id: "p", parent_id: null, title: "Add --json to export", prompt: "Add a --json flag to export.",
    provider_id: "a", model: "model-1", state: "needs_approval", terminal_reason: null, block_reason: null, stage: "working",
    branch: "devflow/t", token_limit: 2_000_000, cost_limit_microusd: 2_000_000, cancel_requested_at: null, created_at: 0, updated_at: 0,
  };
  const fresh = () => ({
    providers: ready ? [provider] : [],
    projects: ready ? [project] : [],
    task: ready ? task : null,
    change: null as null | Record<string, unknown>,
    settings: { token_limit: 2_000_000, cost_limit_microusd: 2_000_000, max_running: 2, theme: "system", check_for_updates: false, command_notice_seen: false },
  });
  // Kept across page loads, as the database would be.
  const saved = sessionStorage.getItem("fake-engine");
  const state: ReturnType<typeof fresh> = saved ? JSON.parse(saved) : fresh();
  const save = () => sessionStorage.setItem("fake-engine", JSON.stringify(state));

  const callbacks = new Map<number, (message: unknown) => void>();
  let ids = 0;
  let channel: ((message: unknown) => void) | undefined;
  let sent = 0;
  let seq = 0;
  const event = (kind: string, data: unknown) => channel?.({ index: sent++, message: { seq: ++seq, at: 0, actor: "agent", kind, data } });
  const history = () => {
    event("agent_text", { text: "I will look at how export prints." });
    event("tool_started", { tool: "read_file", description: "read_file src/export.ts" });
    event("tool_finished", { tool: "read_file", description: "read_file src/export.ts", status: "succeeded", duration_ms: 3 });
  };

  const commands: Record<string, (input: never) => unknown> = {
    app_status: () => ({ version: "0.4.0", data_folder: "/data", data_bytes: 1000, git_version: "2.50", setup_done: state.providers.length > 0 && state.projects.length > 0 }),
    list_providers: () => state.providers,
    save_provider: ({ provider: next }: { provider: typeof provider }) => {
      state.providers = [{ ...next, id: "a", has_key: true }];
      return state.providers[0];
    },
    test_provider: () => [{ id: "model-1", name: "Model 1", context_window: null }],
    "plugin:dialog|open": () => "/code/my-app",
    inspect_folder: () => ({ root: "/code/my-app", name: "my-app", branch: "main", head: "abc", dirty_files: 0, submodules: false, setup: null, checks: project.checks }),
    add_project: ({ project: next }: { project: typeof project }) => {
      state.projects = [{ ...next, id: "p" }];
      return state.projects[0];
    },
    list_projects: () => state.projects.map((p) => ({ ...p, waiting: state.task?.state === "needs_approval" ? 1 : 0 })),
    list_rules: () => [],
    create_task: ({ prompt }: { prompt: string }) => {
      state.task = { ...task, prompt };
      return state.task;
    },
    list_tasks: () => (state.task ? [{ ...state.task, change: state.change }] : []),
    get_task: () => ({
      task: state.task,
      approval: state.task?.state === "needs_approval" ? { id: "x", task_id: "t", action: "run_command", detail: "npm test", requested_at: 0, expires_at: Date.now() + 3_600_000 } : null,
      checks: state.change ? [{ id: "c", round: 1, name: "test", command: "npm test", status: "passed", exit_code: 0, output: "1 passed" }] : [],
      change: state.change,
      used: { tokens: 38_000, cost_microusd: 210_000, turns: 3 },
    }),
    decide_approval: () => {
      state.task = { ...state.task!, state: "completed", terminal_reason: "completed_verified" as never };
      state.change = { task_id: "t", status: "open", files_changed: 1, insertions: 1, deletions: 1 };
      save();
      setTimeout(() => {
        event("tool_started", { tool: "run_command", description: "run_command npm test" });
        event("tool_finished", { tool: "run_command", description: "run_command npm test", status: "succeeded", duration_ms: 2000 });
        event("status_changed", { from: "running", to: "completed", reason: null });
      }, 50);
      return state.task;
    },
    get_diff: ({ path }: { path?: string }) => [
      { path: "src/export.ts", truncated: false, text: path ? "diff --git a/src/export.ts b/src/export.ts\n--- a/src/export.ts\n+++ b/src/export.ts\n@@ -1 +1 @@\n-print(rows)\n+print(json(rows))\n" : "" },
    ],
    apply_changes: () => (state.change = { ...state.change!, status: "applied" }),
    get_settings: () => state.settings,
    save_settings: ({ settings }: { settings: typeof state.settings }) => (state.settings = settings),
    follow_task: () => {
      setTimeout(history, 20);
      return 1;
    },
  };

  Object.assign(window, {
    __TAURI_INTERNALS__: {
      transformCallback: (callback: (message: unknown) => void) => {
        callbacks.set(++ids, callback);
        return ids;
      },
      unregisterCallback: (id: number) => callbacks.delete(id),
      invoke: async (name: string, args: { input?: never; channel?: { id: number } } = {}) => {
        if (name === "follow_task") {
          channel = callbacks.get(args.channel!.id);
          sent = seq = 0;
        }
        const result = commands[name]?.(args.input as never) ?? null;
        save();
        return structuredClone(result);
      },
    },
  });
}

/** Moves with Tab only, as someone without a mouse does, and presses nothing. */
export async function tabTo(page: Page, target: Locator) {
  await expect(target).toBeVisible();
  for (let i = 0; i < 60; i++) {
    if (await target.evaluate((node) => node === document.activeElement)) return;
    await page.keyboard.press("Tab");
  }
  throw new Error("Tab never reached the control");
}

export const test = base;
export { expect };
