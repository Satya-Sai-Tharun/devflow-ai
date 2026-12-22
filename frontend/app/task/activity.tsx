"use client";

// What the agent said and did, built from the events of a task.
import { useEffect, useRef, useState } from "react";
import { AgentText } from "../../components/agent-text";
import { Button } from "../../components/ui/button";
import type { FollowEvent, PlanStep } from "../../lib/engine-types";
import { clean } from "../../lib/text";
import { ToolLine, type Tool } from "./tool-line";

type Said = { kind: "text"; seq: number; text: string; output: "" };

export type Activity = { seq: number; lines: (Said | Tool)[]; plan: PlanStep[]; writing: string };

export const empty: Activity = { seq: 0, lines: [], plan: [], writing: "" };

/** How many lines are on the page at first: a long task has thousands. */
export const SHOWN = 200;
const OUTPUT = 100_000;

/** One event more. Stored events carry everything a reload needs; the pieces in between do not. */
export function next(activity: Activity, event: FollowEvent): Activity {
  const { lines } = activity;
  if (!("seq" in event)) {
    if (event.kind === "text_restart") return { ...activity, writing: "" };
    if (event.kind === "text_delta") return { ...activity, writing: activity.writing + event.data.text };
    const at = lines.findLastIndex((line) => line.kind === "tool" && line.status === null);
    if (at < 0) return activity;
    // The end of the output is what says how it went.
    const output = (lines[at].output + event.data.text).slice(-OUTPUT);
    return { ...activity, lines: lines.with(at, { ...(lines[at] as Tool), output }) };
  }
  if (event.seq <= activity.seq) return activity;
  const now = { ...activity, seq: event.seq };
  switch (event.kind) {
    case "agent_text":
      return { ...now, writing: "", lines: [...lines, { kind: "text", seq: event.seq, text: event.data.text, output: "" }] };
    case "plan_updated":
      return { ...now, plan: event.data.steps };
    case "tool_started": {
      const { tool, description } = event.data;
      return { ...now, lines: [...lines, { kind: "tool", seq: event.seq, tool, description, status: null, duration_ms: null, output: "" }] };
    }
    case "tool_finished": {
      const { tool, description, status, duration_ms } = event.data;
      const at = lines.findLastIndex((line) => line.kind === "tool" && line.status === null && line.tool === tool);
      const started = at < 0 ? null : (lines[at] as Tool);
      const done: Tool = { kind: "tool", seq: started?.seq ?? event.seq, tool, description, status, duration_ms, output: started?.output ?? "" };
      return { ...now, lines: at < 0 ? [...lines, done] : lines.with(at, done) };
    }
    default:
      return now;
  }
}

/** Whether the view is at its end, so that new lines may move it. */
export const atBottom = (box: { scrollTop: number; clientHeight: number; scrollHeight: number }) =>
  box.scrollHeight - box.scrollTop - box.clientHeight < 40;

const MARKS: Record<string, string> = { done: "✓", in_progress: "○" };

export function ActivityView({ activity }: { activity: Activity }) {
  const [shown, setShown] = useState(SHOWN);
  const box = useRef<HTMLDivElement>(null);
  const stuck = useRef(true);
  useEffect(() => {
    if (stuck.current && box.current) box.current.scrollTop = box.current.scrollHeight;
  }, [activity]);
  const older = activity.lines.length - shown;

  return (
    <div id="activity" className="space-y-3">
      {activity.plan.length > 0 && (
        <section>
          <h2 className="text-lg font-semibold">Plan</h2>
          <ul className="text-sm">
            {activity.plan.map((step, i) => (
              <li key={i}>
                <span aria-hidden="true">{MARKS[step.status] ?? "·"} </span>
                {clean(step.text)}
                <span className="sr-only">, {clean(step.status.replace("_", " "))}</span>
              </li>
            ))}
          </ul>
        </section>
      )}
      <div
        ref={box}
        tabIndex={0}
        aria-label="Activity"
        className="max-h-[60vh] space-y-2 overflow-auto"
        onScroll={(event) => (stuck.current = atBottom(event.currentTarget))}
      >
        {older > 0 && (
          <Button type="button" variant="outline" onClick={() => setShown(shown + SHOWN)}>
            Show older
          </Button>
        )}
        {activity.lines.slice(-shown).map((line) =>
          line.kind === "text" ? <AgentText key={line.seq}>{line.text}</AgentText> : <ToolLine key={line.seq} line={line} />,
        )}
        {activity.writing && <AgentText>{activity.writing}</AgentText>}
      </div>
    </div>
  );
}
