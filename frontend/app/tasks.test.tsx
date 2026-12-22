// The task list and the new-task box (docs/milestones/M5-desktop.md, task 5.4).
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, expect, it, vi } from "vitest";
import { NewTaskView, starter, textAfter } from "../components/new-task";
import { TaskLine } from "../components/task-row";
import { useShell } from "../lib/engine";
import { fakeShell } from "../lib/fake-shell";
import { changeLabel, sortTasks, statusOf, watchTasks, whyStopped, type TaskRow } from "../lib/tasks";

const row = (over: Partial<TaskRow>): TaskRow =>
  ({ id: "t", title: "Add --json", state: "queued", created_at: 0, updated_at: 0, change: null, ...over }) as TaskRow;

const change = { status: "open", files_changed: 4, insertions: 120, deletions: 8 } as NonNullable<TaskRow["change"]>;

it("every_state_and_reason_has_its_label", () => {
  const rows: [Partial<TaskRow>, string, string, string][] = [
    [{ state: "queued" }, "Waiting", "clock", "neutral"],
    [{ state: "running", stage: "preparing" }, "Preparing", "loader", "info"],
    [{ state: "running", stage: "working" }, "Working", "loader", "info"],
    [{ state: "running", stage: "checking" }, "Checking", "loader", "info"],
    [{ state: "needs_approval" }, "Needs you", "shield", "attention"],
    [{ state: "blocked" }, "Paused", "pause", "warning"],
    [{ state: "completed", terminal_reason: "completed_verified" }, "Checks passed", "check", "success"],
    [{ state: "completed", terminal_reason: "completed_partial" }, "Not checked", "circle", "neutral"],
    [{ state: "failed", terminal_reason: "verification_failed" }, "Checks failed", "warning", "warning"],
    [{ state: "failed", terminal_reason: "internal_error" }, "Failed", "cross", "danger"],
    [{ state: "cancelled" }, "Cancelled", "ban", "neutral"],
    [{ state: "running", cancel_requested_at: 1 }, "Stopping", "loader", "neutral"],
    [{ state: "paused" as TaskRow["state"] }, "paused", "dot", "neutral"],
  ];
  for (const [task, label, icon, tone] of rows) expect(statusOf(row(task))).toEqual({ label, icon, tone });

  expect((["open", "applied", "branch_kept", "discarded"] as const).map(changeLabel)).toEqual([
    "Not applied",
    "Applied",
    "Kept as branch",
    "Discarded",
  ]);

  const reasons: [Partial<TaskRow>, string, string[]][] = [
    [{ terminal_reason: "verification_failed" }, "The agent could not make the checks pass.", ["See checks", "Ask for more"]],
    [{ terminal_reason: "approval_rejected" }, "You stopped the task.", ["Ask for more"]],
    [{ terminal_reason: "approval_expired" }, "Nobody answered for 7 days.", ["Ask for more"]],
    [{ terminal_reason: "retries_exhausted" }, "The model kept sending replies DevFlow could not use.", ["Ask for more", "Choose another model"]],
    [{ terminal_reason: "internal_error" }, "Something went wrong in DevFlow.", ["Create diagnostics file"]],
    [{ block_reason: "provider_auth" }, "Anthropic refused the key.", ["Replace key"]],
    [{ block_reason: "provider_credit" }, "Anthropic says there is no credit left.", ["Continue", "Choose another model"]],
    [{ block_reason: "provider_unavailable" }, "Anthropic is not answering.", ["Continue", "Choose another model"]],
    [{ block_reason: "budget_reached" }, "The task reached its limit.", ["Raise limit and continue"]],
    [{ block_reason: "interrupted" }, "DevFlow was closed while working.", ["Continue"]],
    [{ block_reason: "setup_failed" }, "The setup command failed.", ["See output", "Edit command"]],
    [{ block_reason: "workspace_missing" }, "The task's copy was deleted.", ["Cancel task"]],
  ];
  for (const [task, text, actions] of reasons) expect(whyStopped(row(task), "Anthropic")).toEqual({ text, actions });
  expect(whyStopped(row({ terminal_reason: "completed_verified" }), "Anthropic")).toBeNull();
});

it("green_only_for_passed_checks", () => {
  const states = ["queued", "running", "needs_approval", "blocked", "completed", "failed", "cancelled"] as const;
  const reasons = [null, "completed_partial", "verification_failed", "internal_error"] as const;
  for (const state of states)
    for (const terminal_reason of reasons) expect(statusOf(row({ state, terminal_reason })).tone).not.toBe("success");
});

const box = (dirty: number) => (
  <NewTaskView
    text=""
    onText={() => {}}
    providers={[]}
    provider=""
    onProvider={() => {}}
    model=""
    onModel={() => {}}
    limit="2.00"
    onLimit={() => {}}
    dirty={dirty}
    busy={false}
    problem=""
    onStart={() => {}}
  />
);

it("uncommitted_changes_are_mentioned_before_start", () => {
  expect(renderToStaticMarkup(box(3))).toContain("3 files have uncommitted changes. They will not be part of the task.");
  expect(renderToStaticMarkup(box(1))).toContain("1 file has uncommitted changes. It will not be part of the task.");
  expect(renderToStaticMarkup(box(0))).not.toContain("uncommitted");
});

it("a_double_press_starts_one_task", async () => {
  const { shell, asked } = fakeShell({ create_task: () => ({ id: "new" }) });
  useShell(shell);
  const start = starter();
  const request = { project_id: "p", prompt: "Do it" };

  const [first, second] = await Promise.all([start(request), start(request)]);

  expect(asked.filter(([name]) => name === "create_task")).toHaveLength(1);
  expect(first).toEqual({ task: { id: "new" } });
  expect(second).toBeNull();
  // Done with the first, the next one can start.
  expect(await start(request)).toEqual({ task: { id: "new" } });
});

it("a_failed_start_keeps_the_text", async () => {
  const { shell } = fakeShell({
    create_task: () => {
      throw { code: "invalid_input", message: "Choose a model.", detail: "model" };
    },
  });
  useShell(shell);

  const result = await starter()({ project_id: "p", prompt: "Do it" });

  expect(result).toEqual({ problem: "Choose a model." });
  expect(textAfter("Do it", result)).toBe("Do it");
  expect(textAfter("Do it", null)).toBe("Do it");
  expect(textAfter("Do it", { task: { id: "new" } as never })).toBe("");
});

it("tasks_that_need_the_user_come_first", () => {
  const rows = [
    row({ id: "old-done", state: "completed", created_at: 1 }),
    row({ id: "working", state: "running", created_at: 2 }),
    row({ id: "new-done", state: "failed", created_at: 5 }),
    row({ id: "asks", state: "needs_approval", created_at: 0 }),
    row({ id: "paused", state: "blocked", created_at: 3 }),
    row({ id: "waiting", state: "queued", created_at: 4 }),
  ];
  expect(sortTasks(rows).map((task) => task.id)).toEqual(["paused", "asks", "working", "new-done", "waiting", "old-done"]);
});

it("a_finished_change_says_not_applied", () => {
  const done = row({ state: "completed", terminal_reason: "completed_verified", change });
  expect(renderToStaticMarkup(<TaskLine task={done} />)).toContain("+120 −8 · 4 files · Not applied");
  // A follow-up goes on from it, so it is not the one to apply.
  expect(renderToStaticMarkup(<TaskLine task={done} continued />)).not.toContain("Not applied");
  expect(renderToStaticMarkup(<TaskLine task={row({ state: "running", change })} />)).not.toContain("Not applied");
});

afterEach(() => {
  vi.useRealTimers();
});

it("the_list_updates_when_the_terminal_changes_a_task", async () => {
  vi.useFakeTimers();
  let state = "queued";
  const { shell, asked } = fakeShell({ list_tasks: () => [row({ state: state as TaskRow["state"] })] });
  useShell(shell);
  const seen: string[] = [];
  const stop = watchTasks("p", (rows) => seen.push(rows[0].state));
  await vi.advanceTimersByTimeAsync(0);

  state = "running";
  await vi.advanceTimersByTimeAsync(2000);

  expect(seen.at(-1)).toBe("running");
  expect(asked[0]).toEqual(["list_tasks", { project_id: "p" }]);
  stop();
  const before = asked.length;
  await vi.advanceTimersByTimeAsync(5000);
  expect(asked).toHaveLength(before);
});
