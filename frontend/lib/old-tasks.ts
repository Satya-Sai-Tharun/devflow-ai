/** What the UI derives from the API's task shapes, which are generated from docs/openapi.json. */
import type { components } from "./api-types";

type Schemas = components["schemas"];
export type TaskItem = Schemas["TaskListItem"];
export type Approval = Schemas["PendingApproval"];
export type Task = Schemas["Task"];
export type TaskPage = Schemas["TaskList"];

export type Tone = "success" | "warning" | "danger" | "info" | "attention" | "neutral";
export type Icon = "clock" | "dot" | "shield" | "check" | "cross" | "ban" | "pause" | "loader" | "warning";

const STATES: Record<string, { label: string; tone: Tone; icon: Icon }> = {
  queued: { label: "Queued", tone: "neutral", icon: "clock" },
  running: { label: "Running", tone: "info", icon: "dot" },
  needs_approval: { label: "Needs approval", tone: "attention", icon: "shield" },
  // Neutral until a passed check is seen.
  completed: { label: "Completed", tone: "neutral", icon: "check" },
  failed: { label: "Failed", tone: "danger", icon: "cross" },
  cancelled: { label: "Cancelled", tone: "neutral", icon: "ban" },
  blocked: { label: "Blocked", tone: "warning", icon: "pause" },
};

type Seen = {
  status: string;
  cancellation?: { requested: boolean; confirmed: boolean };
  result?: { verification: { status: string } } | null;
};

export function statusOf({ status, cancellation, result }: Seen): { label: string; tone: Tone; icon: Icon } {
  if (status === "running" && cancellation?.requested && !cancellation.confirmed) {
    return { label: "Cancelling", tone: "neutral", icon: "loader" };
  }
  if (status === "completed" && result?.verification.status === "passed") return { ...STATES.completed, tone: "success" };
  if (status === "completed" && result?.verification.status === "failed") {
    return { label: "Completed, checks failed", tone: "warning", icon: "warning" };
  }
  if (status === "completed" && result?.verification.status === "not_run") {
    return { ...STATES.completed, label: "Completed, not checked" };
  }
  return Object.hasOwn(STATES, status) ? STATES[status] : { label: status, tone: "neutral", icon: "dot" };
}

export const isTerminal = (status: string) => status === "completed" || status === "failed" || status === "cancelled";

export function mergeFirstPage(fresh: TaskItem[], loaded: TaskItem[]): TaskItem[] {
  const seen = new Set(fresh.map((task) => task.task_id));
  return [...fresh, ...loaded.filter((task) => !seen.has(task.task_id))];
}

export const PROMPT_LIMIT = 10_000;
/** Code points, which is what the server counts. */
export const promptLength = (prompt: string) => [...prompt].length;

/** The next page, without rows a first-page refresh had already brought back. */
export const appendPage = (loaded: TaskItem[], next: TaskItem[]) => [
  ...loaded,
  ...next.filter((item) => !loaded.some((seen) => seen.task_id === item.task_id)),
];
