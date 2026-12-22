// How the window names and orders tasks (Design-system.md §§ 2.3 and 3).
import { call } from "./engine";
import type { ChangeStatus, Task, TaskRow } from "./engine-types";

export type { TaskRow };

export type Tone = "success" | "warning" | "danger" | "info" | "attention" | "neutral";
export type Icon = "clock" | "circle" | "dot" | "shield" | "check" | "cross" | "ban" | "pause" | "loader" | "warning";

type Look = { label: string; tone: Tone; icon: Icon };
const look = (label: string, icon: Icon, tone: Tone): Look => ({ label, icon, tone });

type Seen = Partial<Pick<Task, "stage" | "terminal_reason" | "block_reason" | "cancel_requested_at">> & Pick<Task, "state">;

const STAGES = { preparing: "Preparing", working: "Working", checking: "Checking" };

export function statusOf({ state, stage, terminal_reason, cancel_requested_at }: Seen): Look {
  switch (state) {
    case "queued":
      return look("Waiting", "clock", "neutral");
    case "running":
      return cancel_requested_at
        ? look("Stopping", "loader", "neutral")
        : look(STAGES[stage ?? "working"], "loader", "info");
    case "needs_approval":
      return look("Needs you", "shield", "attention");
    case "blocked":
      return look("Paused", "pause", "warning");
    case "completed":
      // Green is used only for checks that passed.
      return terminal_reason === "completed_verified"
        ? look("Checks passed", "check", "success")
        : look("Not checked", "circle", "neutral");
    case "failed":
      return terminal_reason === "verification_failed"
        ? look("Checks failed", "warning", "warning")
        : look("Failed", "cross", "danger");
    case "cancelled":
      return look("Cancelled", "ban", "neutral");
    default:
      return look(state, "dot", "neutral");
  }
}

const CHANGES: Record<ChangeStatus, string> = {
  open: "Not applied",
  applied: "Applied",
  branch_kept: "Kept as branch",
  discarded: "Discarded",
};

export const changeLabel = (status: ChangeStatus) => CHANGES[status];

/** Why a task stopped, and what can be done about it. `null` when nothing needs saying. */
export function whyStopped(task: Seen, provider: string): { text: string; actions: string[] } | null {
  const why = (text: string, ...actions: string[]) => ({ text, actions });
  switch (task.block_reason ?? task.terminal_reason) {
    case "verification_failed":
      return why("The agent could not make the checks pass.", "See checks", "Ask for more");
    case "approval_rejected":
      return why("You stopped the task.", "Ask for more");
    case "approval_expired":
      return why("Nobody answered for 7 days.", "Ask for more");
    case "retries_exhausted":
      return why("The model kept sending replies DevFlow could not use.", "Ask for more", "Choose another model");
    case "internal_error":
      return why("Something went wrong in DevFlow.", "Create diagnostics file");
    case "provider_auth":
      return why(`${provider} refused the key.`, "Replace key");
    case "provider_credit":
      return why(`${provider} says there is no credit left.`, "Continue", "Choose another model");
    case "provider_unavailable":
      return why(`${provider} is not answering.`, "Continue", "Choose another model");
    case "budget_reached":
      return why("The task reached its limit.", "Raise limit and continue");
    case "interrupted":
      return why("DevFlow was closed while working.", "Continue");
    case "setup_failed":
      return why("The setup command failed.", "See output", "Edit command");
    case "workspace_missing":
      return why("The task's copy was deleted.", "Cancel task");
    default:
      return null;
  }
}

const rank = ({ state }: TaskRow) =>
  state === "needs_approval" || state === "blocked" ? 0 : state === "running" ? 1 : 2;

/** What needs the user first, then what runs, then the newest. */
export const sortTasks = (rows: TaskRow[]) =>
  [...rows].sort((a, b) => rank(a) - rank(b) || b.created_at - a.created_at);

/** Asked again and again, so that what the terminal does shows up within 2 s. */
export function watchTasks(project: string, on: (rows: TaskRow[]) => void, failed?: (message: string) => void) {
  let stopped = false;
  let timer: ReturnType<typeof setTimeout>;
  const load = async () => {
    try {
      // ponytail: the newest 100; page with `before` when a project has more.
      const rows = await call("list_tasks", { project_id: project });
      if (!stopped) on(rows);
    } catch (error) {
      if (!stopped) failed?.(error instanceof Error ? error.message : String(error));
    }
    // Only after the answer, so that a slow one is never overtaken.
    if (!stopped) timer = setTimeout(load, 1500);
  };
  void load();
  return () => {
    stopped = true;
    clearTimeout(timer);
  };
}
