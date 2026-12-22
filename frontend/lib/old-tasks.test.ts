import { expect, test } from "vitest";
import { appendPage, isTerminal, mergeFirstPage, promptLength, statusOf, type TaskItem } from "./old-tasks";

const item = (id: string, status = "queued") => ({ task_id: id, status }) as TaskItem;

test("every state has its own label, and an unknown one is shown as it is", () => {
  const labels = ["queued", "running", "needs_approval", "completed", "failed", "cancelled", "blocked"].map((s) => statusOf({ status: s }).label);
  expect(labels).toEqual(["Queued", "Running", "Needs approval", "Completed", "Failed", "Cancelled", "Blocked"]);
  expect(statusOf({ status: "paused" })).toMatchObject({ label: "paused", tone: "neutral" });
});

test("green only for verified work; cancelling is not cancelled", () => {
  expect(statusOf({ status: "completed", result: { verification: { status: "passed" } } }).tone).toBe("success");
  expect(statusOf({ status: "completed", result: { verification: { status: "failed" } } }).label).toBe("Completed, checks failed");
  expect(statusOf({ status: "completed", result: null }).tone).toBe("neutral");
  expect(statusOf({ status: "completed", result: { verification: { status: "not_run" } } })).toMatchObject({ label: "Completed, not checked", tone: "neutral" });
  expect(statusOf({ status: "running", cancellation: { requested: true, confirmed: false } }).label).toBe("Cancelling");
});

test("a refreshed first page keeps the older rows already loaded", () => {
  const merged = mergeFirstPage([item("c"), item("b", "completed")], [item("b"), item("a")]);
  expect(merged.map((task) => `${task.task_id}:${task.status}`)).toEqual(["c:queued", "b:completed", "a:queued"]);
});

test("counts characters as the server does, and knows what can still change", () => {
  expect(promptLength("a👍")).toBe(2);
  expect(["completed", "failed", "cancelled"].every(isTerminal)).toBe(true);
  expect(isTerminal("blocked")).toBe(false);
});

test("a page loaded twice adds no task twice", () => {
  const rows = (...ids: string[]) => ids.map((task_id) => ({ task_id }) as never);
  expect(appendPage(rows("a", "b"), rows("b", "c")).map((row) => row.task_id)).toEqual(["a", "b", "c"]);
});
