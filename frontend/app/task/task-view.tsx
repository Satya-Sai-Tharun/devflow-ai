"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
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
import { ActionBar, askForMore, discardQuestion, needsWarning } from "./action-bar";
import { ActivityView, empty, next, type Activity } from "./activity";
import { ApprovalPanel, decider, needsNotice, Notice } from "./approval-panel";
import { Changes, diffVersion, followUpOf } from "./changes";
import { Checks } from "./checks";
import { Textarea } from "../../components/ui/textarea";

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

const TABS = ["activity", "changes", "checks"] as const;
type Tab = (typeof TABS)[number];

export function TaskView({ id }: { id: string }) {
  const router = useRouter();
  const [tab, setTab] = useState<Tab>("activity");
  const [files, setFiles] = useState<number>();
  const [next_task, setNextTask] = useState<string>();
  const [refused, setRefused] = useState<{ code: string; message: string } | null>(null);
  const [discarding, setDiscarding] = useState(false);
  const [applying, setApplying] = useState(false);
  const [more, setMore] = useState("");
  const [seen, setSeen] = useState<Seen>();
  const [activity, setActivity] = useState<Activity>(empty);
  const [project, setProject] = useState("");
  const [seenContained, setSeenContained] = useState(false);
  const [box, setBox] = useState<{ image: string | null; network: boolean }>({ image: null, network: false });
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
    void call("list_projects").then((all) => {
      const found = all.find((p) => p.id === projectId);
      setProject(found?.name ?? "");
      setBox({ image: found?.container_image ?? null, network: found?.container_network ?? false });
    }, () => {});
    void call("list_providers").then((all) => setProvider(all.find((p) => p.id === providerId)?.name ?? "The provider"), () => {});
    void call("get_settings").then(setSettings, () => {});
  }, [projectId, providerId]);

  const state = seen?.task.state;
  useEffect(() => {
    if (!projectId) return;
    // A follow-up takes the work over, so the change here is no longer the one to decide.
    void call("list_tasks", { project_id: projectId }).then((all) => setNextTask(followUpOf(all, id)), () => {});
  }, [id, projectId, state]);

  useEffect(() => {
    // Links such as "See checks" and Ctrl or ⌘ with 1, 2 or 3 switch the tab.
    const go = () => {
      const wanted = TABS.find((name) => window.location.hash === `#${name}`);
      if (wanted) setTab(wanted);
    };
    const keys = (event: KeyboardEvent) => {
      const wanted = TABS[Number(event.key) - 1];
      if (wanted && (event.ctrlKey || event.metaKey)) {
        event.preventDefault();
        setTab(wanted);
      }
    };
    window.addEventListener("hashchange", go);
    window.addEventListener("keydown", keys);
    return () => {
      window.removeEventListener("hashchange", go);
      window.removeEventListener("keydown", keys);
    };
  }, []);

  /** Apply, keep or discard. A refusal is shown beside the buttons. */
  const decideChange = (command: "apply_changes" | "keep_branch" | "discard_changes") => {
    setRefused(null);
    void act(async () => {
      try {
        await call(command, { task_id: id });
      } catch (error) {
        if (!(error instanceof EngineError)) throw error;
        setRefused(error);
      }
    });
  };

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

  // Said once for a container and once for the computer: only the second is saved,
  // so that agreeing to a contained command never skips the other warning.
  const choose = (decision: Decision) => {
    const seenNotice = box.image === null ? settings?.command_notice_seen : seenContained;
    if (settings && needsNotice(decision, !!seenNotice)) return setAsking(decision);
    void send(decision);
  };

  const accept = async () => {
    const decision = asking!;
    setAsking(undefined);
    if (box.image !== null) setSeenContained(true);
    else await act(async () => setSettings(await call("save_settings", { settings: { ...settings!, command_notice_seen: true } })));
    await send(decision);
  };

  if (!seen) return <p role={problem ? "alert" : "status"}>{problem || "Loading…"}</p>;
  const { task, approval, used, change, checks } = seen;
  const warn = needsWarning(task, checks);
  const count = change?.files_changed ?? files;
  const version = diffVersion(activity, change?.status);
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
      <div role="tablist" aria-label="Task" className="flex gap-1 border-b">
        {TABS.map((name) => (
          <button
            key={name}
            type="button"
            role="tab"
            aria-selected={tab === name}
            className={`min-h-11 border-b-2 px-3 text-sm font-medium capitalize ${tab === name ? "border-brand-strong" : "border-transparent"}`}
            onClick={() => setTab(name)}
          >
            {name}
            {name === "changes" && count ? ` ${count}` : ""}
            {name === "checks" && checks.length ? ` ${checks.length}` : ""}
          </button>
        ))}
      </div>
      {/* Kept while hidden, so that the scroll position stays. */}
      <div role="tabpanel" hidden={tab !== "activity"}>
        <ActivityView activity={activity} />
      </div>
      {tab === "changes" && (
        <div role="tabpanel" id="changes">
          {change?.status === "discarded" || change?.status === "branch_kept" ? (
            <p className="text-muted-foreground">The copy of this task was removed.</p>
          ) : (
            <Changes taskId={id} version={version} onCount={setFiles} />
          )}
        </div>
      )}
      {tab === "checks" && (
        <div role="tabpanel" id="checks">
          <Checks checks={checks} />
        </div>
      )}
      <ApprovalPanel approval={approval} project={project} image={box.image} now={now} busy={busy} onDecide={choose} />
      {next_task ? (
        <p className="text-sm">
          A follow-up continues this task:{" "}
          <Link href={`/task/?id=${encodeURIComponent(next_task)}`} className="underline">
            open it
          </Link>
        </p>
      ) : (
        <>
          {change && over && (
            <ActionBar
              change={change}
              project={project}
              branch={task.branch}
              warn={warn}
              busy={busy}
              problem={refused}
              onApply={() => (warn ? setApplying(true) : decideChange("apply_changes"))}
              onKeep={() => decideChange("keep_branch")}
              onDiscard={() => setDiscarding(true)}
            />
          )}
          {over && change?.status !== "discarded" && change?.status !== "branch_kept" && (
            <form
              id="ask"
              className="space-y-2"
              onSubmit={(event) => {
                event.preventDefault();
                void act(async () => router.push(await askForMore(id, more)));
              }}
            >
              <Label htmlFor="more">Ask for more</Label>
              <Textarea id="more" rows={2} value={more} onChange={(event) => setMore(event.target.value)} />
              <Button type="submit" variant="outline" disabled={busy || !more.trim()}>
                Send
              </Button>
            </form>
          )}
        </>
      )}
      <Dialog open={applying} onClose={() => setApplying(false)} title="Apply although the checks did not pass?">
        <p className="mt-2 text-sm">The change will be written into your folder as uncommitted edits. It may not work.</p>
        <div className="mt-6 flex justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setApplying(false)}>
            Go back
          </Button>
          <Button
            type="button"
            onClick={() => {
              setApplying(false);
              decideChange("apply_changes");
            }}
          >
            Apply anyway
          </Button>
        </div>
      </Dialog>
      <Dialog open={discarding} onClose={() => setDiscarding(false)} title="Discard this change?">
        <p className="mt-2 text-sm">{discardQuestion(change?.files_changed ?? 0)}</p>
        <div className="mt-6 flex justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setDiscarding(false)}>
            Keep it
          </Button>
          <Button
            type="button"
            variant="destructive"
            onClick={() => {
              setDiscarding(false);
              decideChange("discard_changes");
            }}
          >
            Discard
          </Button>
        </div>
      </Dialog>

      <Dialog open={!!asking} onClose={() => setAsking(undefined)} title={box.image === null ? "Allow commands on your computer?" : "Allow commands in a container?"}>
        <Notice image={box.image} network={box.network} />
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
