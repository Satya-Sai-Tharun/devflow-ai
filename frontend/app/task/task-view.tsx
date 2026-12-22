"use client";

import Link from "next/link";
import { useCallback, useEffect, useRef, useState } from "react";
import { Dialog } from "../../components/shared";
import { StatusBadge } from "../../components/status-badge";
import { Button } from "../../components/ui/button";
import { Input } from "../../components/ui/input";
import { Label } from "../../components/ui/label";
import { call, EngineError, follow } from "../../lib/engine";
import type { ContinueTask, Decision, FollowEvent, Settings, Task, TaskView as Seen, Used } from "../../lib/engine-types";
import { statusOf, whyStopped } from "../../lib/tasks";
import { clean } from "../../lib/text";
import { dollars, microusd } from "../settings/values";
import { ActivityView, empty, next, type Activity } from "./activity";
import { ApprovalPanel, decider, needsNotice } from "./approval-panel";

type Limits = Omit<ContinueTask, "task_id">;

/** Why the task stopped, with a button or a link for each thing to do about it. */
export function Stopped({
  task,
  provider,
  busy,
  onContinue,
  onCancel,
}: {
  task: Task;
  provider: string;
  busy: boolean;
  onContinue: (limits: Limits) => void;
  onCancel: () => void;
}) {
  const [model, setModel] = useState("");
  const [tokens, setTokens] = useState(String((task.token_limit ?? 0) * 2));
  const [cost, setCost] = useState(task.cost_limit_microusd ? dollars(task.cost_limit_microusd * 2) : "");
  const why = whyStopped(task, clean(provider));
  if (!why) return null;
  const button = (label: string, onClick: () => void, disabled = false) => (
    <Button key={label} type="button" variant="outline" disabled={busy || disabled} onClick={onClick}>
      {label}
    </Button>
  );
  const link = (label: string, href: string) => (
    <Button key={label} asChild variant="outline">
      <Link href={href}>{label}</Link>
    </Button>
  );

  const action = (label: string) => {
    switch (label) {
      case "Continue":
        return button(label, () => onContinue({}));
      case "Choose another model":
        return (
          <span key={label} className="flex items-center gap-2">
            <Input aria-label="Another model" className="w-48" value={model} onChange={(event) => setModel(event.target.value)} />
            {button(label, () => onContinue({ model: model.trim() }), !model.trim())}
          </span>
        );
      case "Raise limit and continue":
        return (
          <span key={label} className="flex flex-wrap items-end gap-2">
            <Label>
              Tokens
              <Input inputMode="numeric" className="mt-1 w-32" value={tokens} onChange={(event) => setTokens(event.target.value)} />
            </Label>
            <Label>
              US$
              <Input inputMode="decimal" className="mt-1 w-28" value={cost} onChange={(event) => setCost(event.target.value)} />
            </Label>
            {button(
              label,
              () => onContinue({ token_limit: Number(tokens), cost_limit_microusd: microusd(cost) ?? undefined }),
              !Number.isSafeInteger(Number(tokens)) || Number(tokens) <= 0 || microusd(cost) === undefined,
            )}
          </span>
        );
      case "Cancel task":
        return button(label, onCancel);
      case "Replace key":
      case "Create diagnostics file":
        return link(label, "/settings/");
      case "Edit command":
        return link(label, `/project/?id=${encodeURIComponent(task.project_id)}`);
      default: {
        const to = { "See output": "#activity", "See checks": "#checks", "Ask for more": "#ask" }[label];
        return (
          <Button key={label} asChild variant="outline">
            <a href={to}>{label}</a>
          </Button>
        );
      }
    }
  };

  return (
    <section className="space-y-2 rounded-lg border bg-card p-4">
      <p>{why.text}</p>
      <div className="flex flex-wrap items-end gap-2">{why.actions.map(action)}</div>
    </section>
  );
}

const spent = ({ tokens, cost_microusd }: Used) => {
  const money =
    cost_microusd === null ? "Price unknown" : cost_microusd > 0 && cost_microusd < 10_000 ? "under $0.01" : `$${dollars(cost_microusd)}`;
  return `${tokens >= 1000 ? `${Math.round(tokens / 1000)}k` : tokens} tokens · ${money}`;
};

export function TaskView({ id }: { id: string }) {
  const [seen, setSeen] = useState<Seen>();
  const [activity, setActivity] = useState<Activity>(empty);
  const [project, setProject] = useState("");
  const [provider, setProvider] = useState("The provider");
  const [settings, setSettings] = useState<Settings>();
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  const [asking, setAsking] = useState<Decision>();
  const [cancelling, setCancelling] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  const [decide] = useState(decider);
  const read = useRef({ running: false, again: false });

  // Read again after events, but never twice at once: a replay sends hundreds.
  const reload = useCallback(async () => {
    if (read.current.running) return void (read.current.again = true);
    read.current.running = true;
    try {
      do {
        read.current.again = false;
        setSeen(await call("get_task", { task_id: id }));
      } while (read.current.again);
    } catch (error) {
      if (!(error instanceof EngineError)) throw error;
      setProblem(error.message);
    } finally {
      read.current.running = false;
    }
  }, [id]);

  useEffect(() => {
    void Promise.resolve().then(reload);
    let queue: FollowEvent[] = [];
    let frame: ReturnType<typeof setTimeout> | undefined;
    const stop = follow(id, 0, (event) => {
      if (event.kind === "reload") {
        queue = [];
        setActivity(empty);
        setSeen(event.data);
        return;
      }
      queue.push(event);
      // One render for all that arrived, not one for each.
      frame ??= setTimeout(() => {
        const batch = queue;
        queue = [];
        frame = undefined;
        setActivity((all) => batch.reduce(next, all));
        if (batch.some((e) => "seq" in e && e.kind !== "agent_text")) void reload();
      }, 16);
    });
    const clock = setInterval(() => setNow(Date.now()), 5000);
    return () => {
      clearTimeout(frame);
      clearInterval(clock);
      stop();
    };
  }, [id, reload]);

  const projectId = seen?.task.project_id;
  const providerId = seen?.task.provider_id;
  useEffect(() => {
    void call("list_projects").then((all) => setProject(all.find((p) => p.id === projectId)?.name ?? ""), () => {});
    void call("list_providers").then((all) => setProvider(all.find((p) => p.id === providerId)?.name ?? "The provider"), () => {});
    void call("get_settings").then(setSettings, () => {});
  }, [projectId, providerId]);

  async function act(work: () => Promise<unknown>) {
    setBusy(true);
    setProblem("");
    try {
      await work();
    } catch (error) {
      if (!(error instanceof EngineError)) throw error;
      setProblem(error.message);
    }
    await reload();
    setBusy(false);
  }

  const send = (decision: Decision) =>
    act(async () => {
      const sent = await decide(seen!.approval!.id, decision);
      if (sent?.problem) setProblem(sent.problem);
    });

  const choose = (decision: Decision) => {
    if (settings && needsNotice(decision, settings.command_notice_seen)) return setAsking(decision);
    void send(decision);
  };

  const accept = async () => {
    const decision = asking!;
    setAsking(undefined);
    await act(async () => setSettings(await call("save_settings", { settings: { ...settings!, command_notice_seen: true } })));
    await send(decision);
  };

  if (!seen) return <p role={problem ? "alert" : "status"}>{problem || "Loading…"}</p>;
  const { task, approval, used } = seen;
  const view = statusOf(task);
  const over = ["completed", "failed", "cancelled"].includes(task.state);

  return (
    <div className="mx-auto max-w-4xl space-y-4">
      <Link href={`/?project=${encodeURIComponent(task.project_id)}`} className="inline-flex min-h-11 items-center text-sm underline">
        Back to tasks
      </Link>
      <div className="flex flex-wrap items-center gap-3">
        <h1 className="mr-auto min-w-0 text-2xl font-semibold break-words">{clean(task.title)}</h1>
        <StatusBadge {...view} />
        <span className="text-sm tabular-nums text-muted-foreground">{spent(used)}</span>
        {!over && !task.cancel_requested_at && (
          <Button type="button" variant="outline" disabled={busy} onClick={() => setCancelling(true)}>
            Cancel…
          </Button>
        )}
      </div>
      <p aria-live="polite" className="sr-only">
        {view.label}
      </p>
      <p className="max-h-32 overflow-auto text-sm break-words whitespace-pre-wrap">{clean(task.prompt)}</p>
      {problem && (
        <p role="alert" className="text-sm text-danger">
          {problem}
        </p>
      )}
      <Stopped
        key={`${task.state}-${task.token_limit}`}
        task={task}
        provider={provider}
        busy={busy}
        onContinue={(limits) => void act(() => call("continue_task", { task_id: id, ...limits }))}
        onCancel={() => setCancelling(true)}
      />
      <ActivityView activity={activity} />
      <ApprovalPanel approval={approval} project={project} now={now} busy={busy} onDecide={choose} />

      <Dialog open={!!asking} onClose={() => setAsking(undefined)} title="Allow commands on your computer?">
        <p className="mt-2 text-sm">
          An allowed command runs on your computer with your rights. It can read, change and delete your files and use the network. It is not
          shut in a box. Allow only what you understand.
        </p>
        <div className="mt-6 flex justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setAsking(undefined)}>
            Go back
          </Button>
          <Button type="button" onClick={() => void accept()}>
            I understand, allow
          </Button>
        </div>
      </Dialog>
      <Dialog open={cancelling} onClose={() => setCancelling(false)} title="Cancel this task?">
        <p className="mt-2 text-sm">The work stops. A cancelled task cannot be continued. What it changed so far is kept for you to look at.</p>
        <div className="mt-6 flex justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setCancelling(false)}>
            Keep it
          </Button>
          <Button
            type="button"
            variant="destructive"
            onClick={() => {
              setCancelling(false);
              void act(() => call("cancel_task", { task_id: id }));
            }}
          >
            Cancel task
          </Button>
        </div>
      </Dialog>
    </div>
  );
}
