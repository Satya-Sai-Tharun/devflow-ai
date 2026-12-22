// One task in the list.
import Link from "next/link";
import { changeLabel, statusOf, type TaskRow } from "../lib/tasks";
import { clean } from "../lib/text";
import { shortTime } from "../lib/time";
import { StatusBadge } from "./status-badge";

const FINISHED = ["completed", "failed", "cancelled"];

/** `continued`: a follow-up goes on from this task, so its change is not the one to apply. */
export function TaskLine({ task, continued }: { task: TaskRow; continued?: boolean }) {
  const change = !continued && FINISHED.includes(task.state) && task.change?.files_changed ? task.change : null;
  return (
    <Link
      href={`/task/?id=${encodeURIComponent(task.id)}`}
      className={`flex min-h-14 flex-col gap-1 border-l-3 px-4 py-2 hover:bg-accent md:flex-row md:items-center md:gap-4 ${
        task.state === "needs_approval" ? "border-attention" : "border-transparent"
      }`}
    >
      <span className="md:w-36">
        <StatusBadge {...statusOf(task)} />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block truncate text-sm">{clean(task.title)}</span>
        {change && (
          <span className="block text-xs tabular-nums text-muted-foreground">
            {`+${change.insertions} −${change.deletions} · ${change.files_changed} ${change.files_changed === 1 ? "file" : "files"} · ${changeLabel(change.status)}`}
          </span>
        )}
      </span>
      <span className="text-xs tabular-nums text-muted-foreground">{shortTime(new Date(task.updated_at).toISOString())}</span>
    </Link>
  );
}
