// The one way to the engine: commands by name, and the events of a task
// (docs/API_CONTRACTS.md). The types are made from the engine's own.
import { Channel, invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import type * as T from "./engine-types";

/** Input and output of every command. */
export type Commands = {
  app_status: { input: void; output: T.AppStatus };
  list_providers: { input: void; output: T.ProviderView[] };
  save_provider: { input: T.SaveProvider; output: T.ProviderView };
  test_provider: { input: T.ProviderId; output: T.ModelInfo[] };
  delete_provider: { input: T.ProviderId; output: null };
  open_key_page: { input: T.PresetId; output: null };
  inspect_folder: { input: T.Folder; output: T.FolderInfo };
  add_project: { input: T.ProjectInput; output: T.Project };
  update_project: { input: T.ProjectInput; output: T.Project };
  list_projects: { input: void; output: T.ProjectView[] };
  remove_project: { input: T.ProjectId; output: null };
  list_rules: { input: T.ProjectId; output: T.CommandRule[] };
  delete_rule: { input: T.RuleId; output: null };
  create_task: { input: T.NewRequest; output: T.Task };
  list_tasks: { input: T.ListTasks; output: T.TaskRow[] };
  get_task: { input: T.TaskId; output: T.TaskView };
  get_diff: { input: T.GetDiff; output: T.FileDiff[] };
  cancel_task: { input: T.TaskId; output: T.Task };
  continue_task: { input: T.ContinueTask; output: T.Task };
  follow_up: { input: T.FollowUp; output: T.Task };
  decide_approval: { input: T.Decide; output: T.Task };
  apply_changes: { input: T.TaskId; output: T.ChangeSet };
  keep_branch: { input: T.TaskId; output: T.ChangeSet };
  discard_changes: { input: T.TaskId; output: T.ChangeSet };
  delete_task: { input: T.TaskId; output: null };
  follow_task: { input: T.FollowTask; output: number };
  unfollow_task: { input: T.FollowId; output: null };
  get_settings: { input: void; output: T.Settings };
  save_settings: { input: T.SaveSettings; output: T.Settings };
  preview_diagnostics: { input: void; output: string };
  save_diagnostics: { input: T.SavePath; output: string };
  delete_all_data: { input: void; output: null };
};

/** The system's folder dialog. `null` when it was closed. */
export const pickFolder = () => open({ directory: true, multiple: false });

export const pickSaveFile = (name: string) => save({ defaultPath: name });

export class EngineError extends Error {
  constructor(
    readonly code: T.ErrorCode,
    message: string,
    readonly detail: string | null,
  ) {
    super(message);
    this.name = "EngineError";
  }
}

/** What carries a command to the engine. Tests put a fake one here. */
export type Shell = {
  invoke(name: string, input: unknown, onEvent?: (event: unknown) => void): Promise<unknown>;
};

let shell: Shell = {
  invoke(name, input, onEvent) {
    const args: Record<string, unknown> = input === undefined ? {} : { input };
    if (onEvent) args.channel = new Channel(onEvent);
    return invoke(name, args);
  },
};

export function useShell(other: Shell) {
  shell = other;
}

async function ask(name: string, input: unknown, onEvent?: (event: unknown) => void) {
  try {
    return await shell.invoke(name, input, onEvent);
  } catch (error) {
    // The engine's errors have a code. Anything else is a defect of the shell.
    const { code, message, detail } = (error ?? {}) as Partial<T.ErrorData>;
    throw new EngineError(code ?? "internal", message ?? String(error), detail ?? null);
  }
}

export async function call<K extends keyof Commands>(
  name: K,
  ...[input]: Commands[K]["input"] extends void ? [] : [Commands[K]["input"]]
): Promise<Commands[K]["output"]> {
  return (await ask(name, input)) as Commands[K]["output"];
}

/** A follow's events, and `reload` when some were missed: drop what is shown. */
export type Followed = T.FollowEvent | { kind: "reload"; data: T.TaskView };

const nextFrame = (work: () => void) =>
  typeof requestAnimationFrame === "function" ? requestAnimationFrame(work) : setTimeout(work, 16);

/** Events of a task from `afterSeq`, until the returned function is called. */
export function follow(taskId: string, afterSeq: number, on: (event: Followed) => void): () => void {
  let stopped = false;
  let last = afterSeq;
  // Each follow has a number, so that what still arrives from an old one is dropped.
  let current = 0;
  let follow_id: Promise<unknown> = Promise.resolve(null);
  let pieces: { kind: "text_delta" | "command_output"; text: string } | null = null;

  // Pieces come many times a second: they are joined and passed on once a frame.
  const flush = () => {
    if (!pieces) return;
    const { kind, text } = pieces;
    pieces = null;
    on({ kind, data: { text } });
  };

  const end = async () => {
    current += 1;
    const id = await follow_id.catch(() => null);
    if (typeof id === "number") await ask("unfollow_task", { follow_id: id });
  };

  const reload = async () => {
    pieces = null;
    await end();
    const data = await call("get_task", { task_id: taskId });
    if (stopped) return;
    on({ kind: "reload", data });
    last = 0;
    start();
  };

  const receive = (event: T.FollowEvent) => {
    if ("seq" in event) {
      if (event.seq <= last) return;
      if (event.seq !== last + 1) return void reload();
      last = event.seq;
      flush();
      on(event);
    } else if (event.kind === "text_restart") {
      pieces = null;
      on(event);
    } else {
      if (pieces && pieces.kind !== event.kind) flush();
      if (pieces) pieces.text += event.data.text;
      else {
        pieces = { kind: event.kind, text: event.data.text };
        nextFrame(() => !stopped && flush());
      }
    }
  };

  const start = () => {
    const mine = ++current;
    follow_id = ask("follow_task", { task_id: taskId, after_seq: last }, (event) => {
      if (!stopped && mine === current) receive(event as T.FollowEvent);
    });
  };

  start();
  return () => {
    stopped = true;
    void end();
  };
}
