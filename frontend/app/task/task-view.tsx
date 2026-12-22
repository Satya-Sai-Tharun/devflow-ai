"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useCallback, useEffect, useRef, useState } from "react";
import { AgentText } from "../../components/agent-text";
import { StatusBadge } from "../../components/status-badge";
import { actionBar, CopyButton, Dialog, ErrorNote, SkeletonRows, Spinner } from "../../components/shared";
import { api, ApiFailure, asFailure } from "../../lib/api";
import { openStream } from "../../lib/transport";
import { follow, type Change, type Connection } from "../../lib/follow";
import { reasonText } from "../../lib/reasons";
import { isTerminal, statusOf, type Task } from "../../lib/old-tasks";
import { clean } from "../../lib/text";
import { fullTime, shortTime } from "../../lib/time";
import { ApprovalPanel } from "./approval-panel";
import { ConnectionNote } from "./connection";
import { Timeline } from "./timeline";
import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "../../components/ui/collapsible";
import { ChevronRight } from "lucide-react";

// The title appears only once the task has loaded, after navigation has already moved focus.
const takeFocus = (title: HTMLHeadingElement | null) => {
  const held = document.activeElement;
  if (held === document.body || held?.tagName === "MAIN") title?.focus();
};

export function TaskView({ id, missing }: { id: string; missing: React.ReactNode }) {
  const router = useRouter();
  const url = `/api/v1/tasks/${id}`;
  const [task, setTask] = useState<Task>();
  const [changes, setChanges] = useState<Change[]>([]);
  const [connection, setConnection] = useState<Connection>("reconnecting");
  const [seenAt, setSeenAt] = useState<string>();
  const [loadError, setLoadError] = useState<ApiFailure>();
  const [actionError, setActionError] = useState<ApiFailure>();
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const stream = useRef<ReturnType<typeof follow>>(undefined);
  const retryKey = useRef<string>(undefined);
  const [decided, setDecided] = useState<string>();
  const expired = useCallback(() => {
    setDecided("This request expired. The task failed with reason approval expired.");
    void stream.current?.refresh();
  }, []);
  const heading = useRef<HTMLHeadingElement>(null);
  const acted = useRef(false);

  // An action often removes or disables the button that had focus.
  useEffect(() => {
    if (busy || !acted.current) return;
    acted.current = false;
    if (document.activeElement === document.body) heading.current?.focus();
  }, [busy]);

  useEffect(() => {
    const followed = follow(id, {
      fetchTask: () => api<Task>(url),
      open: openStream,
      onTask: (next) => {
        setTask(next);
        setSeenAt(new Date().toISOString());
        setLoadError(undefined);
      },
      onChange: (change) => setChanges((all) => (all.some((seen) => seen.seq === change.seq) ? all : [...all, change])),
      onConnection: setConnection,
      onError: (error) => setLoadError(asFailure(error)),
    });
    stream.current = followed;
    window.addEventListener("online", followed.reconnect);
    // An open stream can take minutes to notice; the browser knows now.
    const offline = () => setConnection("offline");
    window.addEventListener("offline", offline);
    return () => {
      window.removeEventListener("offline", offline);
      window.removeEventListener("online", followed.reconnect);
      followed.stop();
    };
  }, [id, url]);

  const title = useCallback((element: HTMLHeadingElement | null) => {
    heading.current = element;
    takeFocus(element);
  }, []);

  async function act(run: () => Promise<unknown>) {
    setBusy(true);
    acted.current = true;
    setActionError(undefined);
    setDecided(undefined);
    try {
      await run();
    } catch (error) {
      setActionError(asFailure(error));
    }
    // Success or not, the server's state is what to show next.
    await stream.current?.refresh();
    setBusy(false);
  }

  const cancel = () => {
    setConfirming(false);
    void act(() => api(`${url}/cancel`, { method: "POST", body: {} }));
  };

  const decide = (approvalId: string, decision: "approve" | "reject", reason: string) =>
    void act(async () => {
      try {
        await api(`${url}/approval`, { method: "POST", body: { approval_id: approvalId, decision, reason: reason || undefined } });
      } catch (error) {
        const failure = asFailure(error);
        if (failure.code !== "conflict_approval_not_pending" && failure.code !== "conflict_task_terminal") throw failure;
        throw new ApiFailure(failure.status, failure.code, "This request expired or changed. Review the current state.", failure.requestId);
      }
      setDecided(`${decision === "approve" ? "Approved" : "Rejected"} by you at ${shortTime(new Date().toISOString())}.`);
    });

  const retry = () =>
    void act(async () => {
      retryKey.current ??= crypto.randomUUID();
      const next = await api<{ task_id: string }>(`${url}/retry`, {
        method: "POST",
        body: {},
        headers: { "idempotency-key": retryKey.current },
      });
      router.push(`/task/?id=${next.task_id}`);
    });

  if (loadError?.status === 404) return missing;
  if (!task) {
    return loadError ? <ErrorNote error={loadError} title="Couldn't load the task." onRetry={() => stream.current?.reconnect()} /> : <SkeletonRows rows={4} />;
  }

  const view = statusOf(task);
  const cancelling = view.label === "Cancelling";
  const cancellable = !isTerminal(task.status) && !cancelling;
  // The decision has its own bar, and two would cover each other.
  const barred = task.status === "failed" || (cancellable && !task.pending_approval);

  return (
    <div className="mx-auto max-w-5xl space-y-4">
      <Link href="/" className="inline-flex min-h-11 items-center text-sm underline">
        Back to tasks
      </Link>
      <div data-testid="task-header" className="flex flex-wrap items-center gap-3">
        <h1 ref={title} tabIndex={-1} className="sr-only">
          Task
        </h1>
        <StatusBadge {...view} />
        {task.result?.truncated ? <StatusBadge label="Truncated" tone="warning" icon="warning" /> : null}
        <span className="min-w-0 truncate font-mono text-[13px]">{task.task_id.slice(0, 13)}…</span>
        <CopyButton value={task.task_id} label="Copy ID" />
        <span className="ml-auto">
          <ConnectionNote state={connection} seenAt={seenAt} onReconnect={() => stream.current?.reconnect()} />
        </span>
      </div>
      <p aria-live="polite" className="sr-only">
        Task {view.label}
      </p>

      {task.retry_of ? (
        <p className="text-sm">
          Retry of{" "}
          <Link href={`/task/?id=${task.retry_of}`} className="font-mono underline">
            {task.retry_of.slice(0, 13)}…
          </Link>
        </p>
      ) : null}
      {task.prompt ? (
        <section>
          <h2 className="text-lg font-semibold">Prompt</h2>
          <p data-testid="prompt" tabIndex={0} className="max-h-48 max-w-prose overflow-auto break-words whitespace-pre-wrap">
            {clean(task.prompt)}
          </p>
        </section>
      ) : null}
      {task.check ? (
        <Section title="Check">
          <pre data-testid="check" tabIndex={0} className="max-h-48 overflow-auto font-mono text-sm break-words whitespace-pre-wrap">
            {clean(task.check)}
          </pre>
          {task.check_output ? (
            <>
              <h3 className="mt-3 text-sm font-medium">What it printed</h3>
              <pre data-testid="check-output" tabIndex={0} className="max-h-48 overflow-auto font-mono text-sm break-words whitespace-pre-wrap">
                {clean(task.check_output)}
              </pre>
            </>
          ) : null}
        </Section>
      ) : null}

      {actionError ? <ErrorNote error={actionError} /> : null}
      {decided && !task.pending_approval ? (
        <p role="status" className="text-sm font-medium">
          {decided}
        </p>
      ) : null}
      {task.pending_approval ? (
        <ApprovalPanel
          key={task.pending_approval.approval_id}
          gate={task.pending_approval}
          busy={busy}
          onDecide={(decision, reason) => decide(task.pending_approval!.approval_id, decision, reason)}
          onExpired={expired}
        />
      ) : null}
      <StatePanel task={task} cancelling={cancelling} />

      <div data-action-bar={barred || undefined} className={`flex flex-wrap gap-2 ${barred ? actionBar : ""}`}>
        {task.status === "failed" ? (
          <Button type="button" disabled={busy} onClick={retry}>
            {busy ? <Spinner /> : null}
            Retry as new task
          </Button>
        ) : null}
        {cancellable ? (
          <Button type="button" variant="destructive-outline" disabled={busy} onClick={() => setConfirming(true)}>
            Cancel task
          </Button>
        ) : null}
      </div>

      <Section title="Timeline">
        <Timeline changes={changes} ended={isTerminal(task.status)} />
      </Section>
      <Section title="Details">
        <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
          <dt className="text-muted-foreground">Created</dt>
          <dd>{fullTime(task.created_at)}</dd>
          <dt className="text-muted-foreground">Started</dt>
          <dd>{task.started_at ? fullTime(task.started_at) : "Not yet"}</dd>
          <dt className="text-muted-foreground">Finished</dt>
          <dd>{task.finished_at ? fullTime(task.finished_at) : "Not yet"}</dd>
          <dt className="text-muted-foreground">Attempt</dt>
          <dd className="tabular-nums">{task.attempt}</dd>
        </dl>
      </Section>

      <Dialog open={confirming} onClose={() => setConfirming(false)} title="Cancel this task?">
        <p className="mt-2 text-sm">The agent stops at its next checkpoint. A cancelled task can’t be resumed.</p>
        <div className="mt-6 flex justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setConfirming(false)}>
            Keep running
          </Button>
          <Button type="button" variant="destructive" onClick={cancel}>
            Cancel task
          </Button>
        </div>
      </Dialog>
    </div>
  );
}

const STAGES: Record<string, string> = {
  planning: "The agent is planning.",
  executing: "The agent is carrying out the plan.",
  verifying: "The agent is checking the result.",
};

const VERDICTS: Record<string, string> = { passed: "Checks passed", not_run: "Completed, not checked" };

function StatePanel({ task, cancelling }: { task: Task; cancelling: boolean }) {
  if (task.status === "completed") {
    if (!task.result) return <Card asChild><p>Result no longer available.</p></Card>;
    return (
      <Card asChild className="space-y-2"><section>
        <h2 className="text-lg font-semibold">Result</h2>
        <p className="text-sm font-medium">{VERDICTS[task.result.verification.status] ?? "Checks failed"}</p>
        {task.result.truncated ? <p className="text-sm text-warning">The result was cut off at the size limit.</p> : null}
        <AgentText>{task.result.summary}</AgentText>
      </section></Card>
    );
  }
  const messages: Record<string, string> = {
    queued: "Waiting for a worker.",
    running: cancelling ? "Stopping at the next checkpoint." : (STAGES[task.progress?.stage ?? ""] ?? "The agent is working."),
    blocked: "Blocked. It can return to Queued.",
    failed: `Failed: ${reasonText(task.terminal_reason)}`,
    cancelled: task.finished_at ? `Cancelled at ${fullTime(task.finished_at)}.` : "Cancelled.",
  };
  return messages[task.status] ? <Card asChild><p>{messages[task.status]}</p></Card> : null;
}

/** A closed section whose heading opens it. */
function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <Card asChild>
      <Collapsible>
        <CollapsibleTrigger className="group flex min-h-11 w-full cursor-pointer items-center gap-2 text-left text-lg font-semibold">
          <ChevronRight aria-hidden="true" className="size-4 group-data-[state=open]:rotate-90" />
          {title}
        </CollapsibleTrigger>
        <CollapsibleContent>{children}</CollapsibleContent>
      </Collapsible>
    </Card>
  );
}
