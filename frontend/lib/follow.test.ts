import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { follow, type Connection, type Change } from "./follow";
import type { Task } from "./old-tasks";

class Source {
  static all: Source[] = [];
  listeners: Record<string, (event: { data: string; lastEventId: string }) => void> = {};
  onopen?: () => void;
  onerror?: () => void;
  closed = false;
  constructor(readonly url: string) {
    Source.all.push(this);
  }
  addEventListener(name: string, listener: (event: { data: string; lastEventId: string }) => void) {
    this.listeners[name] = listener;
  }
  close() {
    this.closed = true;
  }
  emit(name: string, data: object, id = "") {
    this.listeners[name]?.({ data: JSON.stringify(data), lastEventId: id });
  }
}

const task = (status: string, updated_at = "2026-01-01T00:00:01Z") => ({ task_id: "task_1", status, updated_at }) as Task;
let current: Task;
let tasks: string[];
let connections: Connection[];
let changes: Change[];
const fetchTask = vi.fn(async () => current);

function start() {
  return follow("task_1", {
    fetchTask,
    open: (url) => new Source(url) as never,
    onTask: (seen) => tasks.push(seen.status),
    onConnection: (state) => connections.push(state),
    onChange: (change) => changes.push(change),
    onError: () => {},
  });
}
const flush = () => vi.advanceTimersByTimeAsync(0);
const last = () => Source.all.at(-1)!;

beforeEach(() => {
  vi.useFakeTimers();
  Source.all = [];
  current = task("running");
  [tasks, connections, changes] = [[], [], []];
  fetchTask.mockClear();
});
afterEach(() => vi.useRealTimers());

test("shows the snapshot, then records each change once and refetches", async () => {
  start();
  await flush();
  expect(tasks).toEqual(["running"]);
  last().onopen?.();
  current = task("needs_approval", "2026-01-01T00:00:02Z");
  const change = { seq: 2, to_status: "needs_approval", actor: "worker", occurred_at: "x" };
  last().emit("task.status_changed", change, "2");
  last().emit("task.status_changed", change, "2");
  await flush();
  expect(changes.map((c) => c.seq)).toEqual([2]);
  expect(tasks.at(-1)).toBe("needs_approval");
  expect(connections.at(-1)).toBe("live");
});

test("a dropped or expired stream resumes from the last event", async () => {
  start();
  await flush();
  last().emit("task.status_changed", { seq: 3, to_status: "running", occurred_at: "x" }, "3");
  last().emit("task.stream_error", { code: "stream_expired", retryable: true });
  await vi.advanceTimersByTimeAsync(2000);
  expect(Source.all).toHaveLength(2);
  expect(Source.all[0].closed).toBe(true);
  expect(last().url).toBe("/api/v1/tasks/task_1/events?last_event_id=3");
});

test("five failures in a row mean offline, and Reconnect tries again", async () => {
  const stream = start();
  await flush();
  for (let attempt = 0; attempt < 5; attempt++) {
    last().onerror?.();
    await vi.advanceTimersByTimeAsync(40_000);
  }
  expect(connections.at(-1)).toBe("offline");
  stream.reconnect();
  await flush();
  expect(connections.at(-1)).toBe("reconnecting");
});

test("offline keeps trying quietly, and comes back by itself", async () => {
  start();
  await flush();
  for (let attempt = 0; attempt < 5; attempt++) {
    last().onerror?.();
    await vi.advanceTimersByTimeAsync(40_000);
  }
  const tried = Source.all.length;
  const said = connections.length;
  last().onerror?.();
  await vi.advanceTimersByTimeAsync(31_000);
  expect(Source.all.length).toBeGreaterThan(tried);
  expect(connections.slice(said).every((state) => state === "offline")).toBe(true);
  last().onopen?.();
  expect(connections.at(-1)).toBe("live");
});

test("an expired stream is replaced without saying a word", async () => {
  start();
  await flush();
  last().onopen?.();
  const said = connections.length;
  last().emit("task.stream_error", { code: "stream_expired", retryable: true });
  await flush();
  expect(Source.all).toHaveLength(2);
  expect(connections.slice(said)).toEqual([]);
});

test("a stream that closes as the task finishes is not called a reconnect", async () => {
  start();
  await flush();
  last().onopen?.();
  current = task("completed", "2026-01-01T00:00:02Z");
  last().onerror?.();
  await flush();
  expect(connections.at(-1)).toBe("ended");
  expect(connections).not.toContain("reconnecting");
});

test("a finished task ends the stream instead of reconnecting", async () => {
  current = task("completed");
  start();
  await flush();
  last().onerror?.();
  await vi.advanceTimersByTimeAsync(40_000);
  expect(Source.all).toHaveLength(1);
  expect(connections.at(-1)).toBe("ended");
});

test("an older answer never replaces a newer one, and stop closes everything", async () => {
  const stream = start();
  await flush();
  last().emit("task.snapshot", task("completed", "2026-01-01T00:00:09Z"));
  current = task("running", "2026-01-01T00:00:05Z");
  await stream.refresh();
  expect(tasks.at(-1)).toBe("completed");
  stream.stop();
  last().onerror?.();
  await vi.advanceTimersByTimeAsync(40_000);
  expect(Source.all).toHaveLength(1);
  expect(last().closed).toBe(true);
});

test("overlapping connects leave one stream open", async () => {
  const stream = start();
  await flush();
  stream.reconnect();
  stream.reconnect();
  await flush();
  expect(Source.all.filter((source) => !source.closed)).toHaveLength(1);
});

test("shows a new stage without refetching", async () => {
  const stages: (string | undefined)[] = [];
  follow("task_1", {
    fetchTask,
    open: (url) => new Source(url) as never,
    onTask: (seen) => stages.push(seen.progress?.stage),
    onConnection: () => {},
    onChange: () => {},
    onError: () => {},
  });
  await flush();
  last().emit("task.progress", { stage: "verifying" });
  expect(stages).toEqual([undefined, "verifying"]);
  expect(fetchTask).toHaveBeenCalledTimes(1);
});
