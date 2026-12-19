"use client";

import Link from "next/link";
import { useCallback, useEffect, useState } from "react";
import { StatusBadge } from "../components/status-badge";
import { button, ErrorNote, Skeleton } from "../components/ui";
import { api, ApiFailure, asFailure } from "../lib/api";
import { isTerminal, appendPage, mergeFirstPage, statusOf, type TaskItem } from "../lib/tasks";
import { clean } from "../lib/text";
import { shortTime } from "../lib/time";

type Page = { items: TaskItem[]; page: { next_cursor: string | null; has_more: boolean } };
const PAGE = "/api/v1/tasks?page_size=25";
const REFRESH_MS = 30_000;

export default function Tasks() {
  const [items, setItems] = useState<TaskItem[]>();
  const [cursor, setCursor] = useState<string | null>(null);
  const [error, setError] = useState<ApiFailure>();
  const [seenAt, setSeenAt] = useState<string>();
  const [busy, setBusy] = useState(false);

  const load = useCallback(
    (after?: string) =>
      api<Page>(after ? `${PAGE}&cursor=${encodeURIComponent(after)}` : PAGE).then(
        ({ items: fresh, page }) => {
          setItems((loaded) => (after ? appendPage(loaded ?? [], fresh) : mergeFirstPage(fresh, loaded ?? [])));
          // A first-page refresh must not rewind a cursor that "Load more" moved on.
          setCursor((current) => (after || current === null ? page.next_cursor : current));
          setSeenAt(new Date().toISOString());
          setError(undefined);
        },
        (caught) => setError(asFailure(caught)),
      ),
    [],
  );

  useEffect(() => {
    void load();
    const refresh = () => {
      if (document.visibilityState === "visible") void load();
    };
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, [load]);

  const moving = items?.slice(0, 25).some((task) => !isTerminal(task.status));
  useEffect(() => {
    if (!moving) return;
    const timer = setInterval(() => {
      if (document.visibilityState === "visible") void load();
    }, REFRESH_MS);
    return () => clearInterval(timer);
  }, [moving, load]);

  const waiting = items?.filter((task) => task.status === "needs_approval").length ?? 0;

  return (
    <div className="mx-auto max-w-5xl space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <h1 className="mr-auto text-2xl font-semibold">Tasks</h1>
        <button type="button" className={button.secondary} onClick={() => void load()}>
          Refresh
        </button>
        <Link href="/new/" className={button.primary}>
          New task
        </Link>
      </div>

      {error && items ? (
        <p role="status" className="rounded-md bg-warning-soft p-3 text-sm text-warning">
          {error.code === "network" ? "You're offline." : clean(error.message)} Showing tasks from {seenAt ? shortTime(seenAt) : "earlier"}.
        </p>
      ) : null}
      {error && !items ? <ErrorNote error={error} title="Couldn't load tasks." onRetry={() => void load()} /> : null}
      {waiting ? (
        <p className="rounded-md bg-attention-soft p-3 text-sm font-medium text-attention">
          {waiting === 1 ? "1 task on this page needs your approval" : `${waiting} tasks on this page need your approval`}
        </p>
      ) : null}

      {!items && !error ? <Skeleton rows={6} /> : null}
      {items?.length === 0 ? <p className="text-muted-foreground">No tasks yet. Describe the work you want done.</p> : null}
      {items?.length ? (
        <ul className="divide-y rounded-lg border bg-card">
          {items.map((task) => (
            <li key={task.task_id}>
              <Link
                href={`/task/?id=${task.task_id}`}
                className={`flex min-h-14 flex-col gap-1 border-l-3 px-4 py-2 hover:bg-accent md:flex-row md:items-center md:gap-4 ${
                  task.status === "needs_approval" ? "border-attention" : "border-transparent"
                }`}
              >
                <span className="md:w-40">
                  <StatusBadge {...statusOf(task)} />
                </span>
                <span className="min-w-0 flex-1 truncate text-sm">{task.prompt_preview ? clean(task.prompt_preview) : task.task_id}</span>
                <span className="text-xs tabular-nums text-muted-foreground">
                  {shortTime(task.created_at)}
                  <span className="sr-only"> created,</span> · updated {shortTime(task.updated_at)}
                </span>
              </Link>
            </li>
          ))}
        </ul>
      ) : null}
      {cursor ? (
        <button
          type="button"
          className={button.secondary}
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            await load(cursor);
            setBusy(false);
          }}
        >
          Load more
        </button>
      ) : null}
    </div>
  );
}
