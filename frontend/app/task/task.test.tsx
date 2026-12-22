// The activity of a task and its questions (docs/milestones/M5-desktop.md, task 5.5).
import { renderToStaticMarkup } from "react-dom/server";
import { expect, it, vi } from "vitest";
import { AgentText } from "../../components/agent-text";
import { CommandText } from "../../components/command-text";
import { useShell } from "../../lib/engine";
import type { Approval, FollowEvent } from "../../lib/engine-types";
import { fakeShell } from "../../lib/fake-shell";
import { newlyWaiting } from "../../components/sidebar";
import { ActivityView, atBottom, empty, next, SHOWN, type Activity } from "./activity";
import { ApprovalPanel, decider, focusHeading, needsNotice, Notice } from "./approval-panel";
import { Stopped } from "./task-view";
import { ToolLine } from "./tool-line";

let seq = 0;
const stored = (kind: string, data: object) => ({ seq: ++seq, at: seq, actor: "agent", kind, data }) as FollowEvent;
const run = (events: FollowEvent[], from: Activity = empty) => events.reduce(next, from);

const events = [
  stored("plan_updated", { steps: [{ text: "Find the export command", status: "done" }] }),
  stored("agent_text", { text: "I will look at how export prints." }),
  stored("tool_started", { tool: "run_command", description: "npm test" }),
  stored("tool_finished", { tool: "run_command", description: "npm test", status: "succeeded", duration_ms: 8000 }),
];

it("a_task_replays_the_same_after_reload", () => {
  const live: FollowEvent[] = [
    events[0],
    { kind: "text_delta", data: { text: "I will lo" } },
    events[1],
    events[2],
    { kind: "command_output", data: { text: "1 passed" } },
    events[3],
  ];
  const before = run(live);
  const after = run(events);

  // Output is not stored, so only that is gone after a reload.
  const unsaid = (a: Activity) => ({ ...a, lines: a.lines.map((line) => ({ ...line, output: "" })) });
  expect(unsaid(before)).toEqual(unsaid(after));
  expect(before.lines.map((line) => line.kind)).toEqual(["text", "tool"]);
  expect(before.plan).toHaveLength(1);
  // An event seen twice adds nothing.
  expect(run(events, after)).toEqual(after);
});

it("text_cannot_become_markup_or_a_link", () => {
  const hostile = '<img src=x onerror=alert(1)> [x](javascript:alert(1)) ![i](http://evil.example/i.png) <a href="javascript:1">y</a>';
  const html = renderToStaticMarkup(
    <>
      <AgentText>{hostile}</AgentText>
      <ActivityView activity={run([stored("agent_text", { text: hostile }), stored("tool_started", { tool: "read_file", description: hostile })])} />
      <ToolLine line={{ kind: "tool", seq: 1, tool: "run_command", description: hostile, status: null, duration_ms: null, output: hostile }} open />
    </>,
  );
  expect(html).not.toContain("<img");
  expect(html).not.toContain("<a ");
  expect(html).not.toContain("<script");
  expect(html).toContain("&lt;img");
});

it("the_whole_command_is_visible", () => {
  const command = `npm run build -- --flag=${"x".repeat(5000)}\nrm -rf dist   `;
  const html = renderToStaticMarkup(<CommandText command={command} />);
  expect(html).toContain(command);
  expect(html).toContain("whitespace-pre-wrap");
  expect(html).not.toContain("truncate");
  // A character that hides or reorders text is shown, not dropped: it is part of what runs.
  expect(renderToStaticMarkup(<CommandText command={"echo \u202egpj.exe\r\u200b"} />)).toContain("echo ⟨U+202E⟩gpj.exe⟨U+000D⟩⟨U+200B⟩");
});

const approval: Approval = {
  id: "a",
  task_id: "t",
  action: "run_command",
  detail: "npm install zod",
  requested_at: 0,
  expires_at: 10_000,
};
const panel = (now = 0) => renderToStaticMarkup(<ApprovalPanel approval={approval} project="my-app" now={now} busy={false} onDecide={() => {}} />);

it("each_choice_sends_its_decision_once", async () => {
  const { shell, asked } = fakeShell({ decide_approval: () => ({ id: "t" }) });
  useShell(shell);
  for (const decision of ["allow_once", "allow_always", "decline", "stop"] as const) {
    const decide = decider();
    await Promise.all([decide("a", decision), decide("a", decision)]);
  }
  expect(asked.map(([, input]) => (input as { decision: string }).decision)).toEqual(["allow_once", "allow_always", "decline", "stop"]);
  for (const label of ["Allow once", "Always allow in my-app", "Decline", "Stop"]) expect(panel()).toContain(`>${label}</button>`);
});

it("a_decision_made_elsewhere_closes_the_panel; an_expired_one_cannot_be_pressed", () => {
  // The task is read again after each event, and then has no question any more.
  const gone = renderToStaticMarkup(<ApprovalPanel approval={null} project="my-app" now={0} busy={false} onDecide={() => {}} />);
  expect(gone).toBe("");
  expect(panel(9_999).match(/disabled=""/g)).toBeNull();
  expect(panel(10_000).match(/disabled=""/g)).toHaveLength(4);
  expect(panel(10_000)).toContain("This request expired.");
});

it("focus_goes_to_the_panel_heading_and_not_to_a_button", () => {
  const html = panel();
  expect(html).toMatch(/<h2[^>]*tabindex="-1"[^>]*>DevFlow wants to run a command/);
  expect(html).not.toContain("autofocus");
  const focus = vi.fn();
  focusHeading({ focus } as unknown as HTMLElement);
  focusHeading(null);
  expect(focus).toHaveBeenCalledTimes(1);
});

it("the_first_allow_explains_the_risk", () => {
  expect(needsNotice("allow_once", false)).toBe(true);
  expect(needsNotice("allow_always", false)).toBe(true);
  expect(needsNotice("decline", false)).toBe(false);
  expect(needsNotice("stop", false)).toBe(false);
  // Once: after it was accepted it is saved, and not asked again.
  expect(needsNotice("allow_once", true)).toBe(false);
});

it("reading_older_lines_is_not_interrupted", () => {
  expect(atBottom({ scrollTop: 600, clientHeight: 400, scrollHeight: 1000 })).toBe(true);
  expect(atBottom({ scrollTop: 100, clientHeight: 400, scrollHeight: 1000 })).toBe(false);
});

it("ten_thousand_lines_stay_usable", () => {
  const many = run(Array.from({ length: 10_000 }, (_, i) => stored("agent_text", { text: `line ${i}.` })));
  const html = renderToStaticMarkup(<ActivityView activity={many} />);
  expect(many.lines).toHaveLength(10_000);
  expect(html.match(/line \d+\./g)).toHaveLength(SHOWN);
  expect(html).toContain("line 9999.");
  expect(html).toContain("Show older");
  // Output of one command does not grow without end either.
  let noisy = run([stored("tool_started", { tool: "run_command", description: "yes" })]);
  for (let i = 0; i < 100; i++) noisy = next(noisy, { kind: "command_output", data: { text: "y".repeat(10_000) } });
  expect(noisy.lines[0].output.length).toBeLessThanOrEqual(100_000);
});

it("each_block_reason_offers_its_action", () => {
  const reasons = {
    provider_auth: ["Replace key"],
    provider_credit: ["Continue", "Choose another model"],
    provider_unavailable: ["Continue", "Choose another model"],
    budget_reached: ["Raise limit and continue"],
    interrupted: ["Continue"],
    setup_failed: ["See output", "Edit command"],
    workspace_missing: ["Cancel task"],
  } as const;
  for (const [block_reason, actions] of Object.entries(reasons)) {
    const html = renderToStaticMarkup(
      <Stopped task={{ id: "t", project_id: "p", state: "blocked", block_reason } as never} provider="Anthropic" busy={false} onContinue={() => {}} onCancel={() => {}} />,
    );
    for (const action of actions) expect(html).toContain(`>${action}<`);
  }
});

it("the_notification_names_the_project_and_no_command", () => {
  const before = [{ id: "p", name: "my-app", waiting: 0 }];
  expect(newlyWaiting(before, [{ id: "p", name: "my-app", waiting: 1 }])).toEqual(["my-app needs you"]);
  expect(newlyWaiting(before, before)).toEqual([]);
  // The first look after a start is not news.
  expect(newlyWaiting(undefined, [{ id: "p", name: "my-app", waiting: 1 }])).toEqual([]);
});

it("the_first_allow_warning_says_whether_commands_are_contained", () => {
  const open = renderToStaticMarkup(<Notice image={null} network={false} />);
  expect(open).toContain("on your computer with your rights");
  const closed = renderToStaticMarkup(<Notice image="node:24" network={false} />);
  expect(closed).toContain("in a container");
  expect(closed).toContain("cannot use the network");
  expect(renderToStaticMarkup(<Notice image="node:24" network />)).toContain("It can use the network");

  const panelOf = (image: string | null) =>
    renderToStaticMarkup(<ApprovalPanel approval={approval} project="my-app" image={image} now={0} busy={false} onDecide={() => {}} />);
  expect(panelOf("node:24")).toContain("It runs in a container of node:24");
  expect(panelOf(null)).toContain("It runs on your computer with your rights.");
});

