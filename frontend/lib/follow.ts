/** Follows one task: the snapshot is the truth, the event stream says when to read it again. */
import type { ApiFailure } from "./api";
import { isTerminal, type Task } from "./old-tasks";

export type Connection = "live" | "reconnecting" | "offline" | "ended";
export type Change = { seq: number; to_status: string; actor?: string; reason?: string; occurred_at: string };

type Source = Pick<EventSource, "close"> & {
  onopen?: unknown;
  onerror?: unknown;
  addEventListener(name: string, listener: (event: MessageEvent) => void): void;
};

type Handlers = {
  fetchTask: () => Promise<Task>;
  open: (url: string) => Source;
  onTask: (task: Task) => void;
  onChange: (change: Change) => void;
  onConnection: (connection: Connection) => void;
  onError: (error: unknown) => void;
};

const EVENTS = [
  "task.status_changed",
  "task.completed",
  "task.failed",
  "task.cancelled",
  "task.cancellation_requested",
  "approval.requested",
  "approval.granted",
  "approval.rejected",
  "approval.expired",
];
const ATTEMPTS = 5;

export function follow(id: string, handlers: Handlers) {
  let source: Source | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let task: Task | undefined;
  let cursor = 0;
  let failures = 0;
  let stopped = false;

  function accept(next: Task) {
    // Answers can arrive out of order; a task only moves forward.
    if (stopped || (task && next.updated_at < task.updated_at)) return;
    task = next;
    handlers.onTask(next);
  }

  async function refresh() {
    try {
      accept(await handlers.fetchTask());
    } catch (error) {
      if (!stopped) handlers.onError(error);
      throw error;
    }
  }

  function close() {
    source?.close();
    source = undefined;
    clearTimeout(timer);
  }

  // A stream also closes when the task ends, so ask before calling it a reconnect.
  async function dropped() {
    close();
    if (stopped) return;
    await refresh().catch(() => {});
    retry();
  }

  function retry() {
    close();
    if (stopped) return;
    if (task && isTerminal(task.status)) return handlers.onConnection("ended");
    failures += 1;
    if (failures >= ATTEMPTS) {
      // Keep looking, quietly: a short outage must not leave the page stale for good.
      timer = setTimeout(connect, 30_000);
      return handlers.onConnection("offline");
    }
    handlers.onConnection("reconnecting");
    const delay = Math.min(30_000, 1000 * 2 ** (failures - 1)) * (0.75 + Math.random() / 2);
    timer = setTimeout(connect, delay);
  }

  async function connect() {
    // A refused stream gives no reason; the snapshot request does (401, 404).
    try {
      await refresh();
    } catch (error) {
      const status = (error as ApiFailure).status;
      return status === 401 || status === 404 ? close() : retry();
    }
    if (stopped) return;
    const query = cursor ? `?last_event_id=${cursor}` : "";
    // Two connects can overlap (a retry and "online"); only the newest stream stays.
    source?.close();
    const opened = handlers.open(`/api/v1/tasks/${id}/events${query}`);
    source = opened;
    opened.onopen = () => {
      handlers.onConnection("live");
    };
    opened.onerror = () => void dropped();
    opened.addEventListener("task.snapshot", (event) => {
      failures = 0;
      accept(JSON.parse(event.data) as Task);
    });
    // Advisory and unsequenced: shown as it arrives, with no refetch.
    opened.addEventListener("task.progress", (event) => {
      const { stage } = JSON.parse(event.data) as { stage: string };
      if (!stopped && task?.status === "running") accept({ ...task, progress: { stage } });
    });
    opened.addEventListener("snapshot_required", () => void refresh().catch(() => {}));
    opened.addEventListener("task.stream_error", (event) => {
      // An old stream is expected to expire: replace it without a word.
      if ((JSON.parse(event.data) as { code: string }).code !== "stream_expired") return retry();
      failures = 0;
      close();
      void connect();
    });
    for (const name of EVENTS) {
      opened.addEventListener(name, (event) => {
        const seq = Number(event.lastEventId);
        if (seq <= cursor) return;
        cursor = seq;
        if (name === "task.status_changed") handlers.onChange(JSON.parse(event.data) as Change);
        void refresh().catch(() => {});
      });
    }
  }

  function reconnect() {
    close();
    failures = 0;
    handlers.onConnection("reconnecting");
    void connect();
  }

  void connect();
  return {
    refresh: () => refresh().catch(() => {}),
    reconnect,
    stop() {
      stopped = true;
      close();
    },
  };
}
