import { StatusBadge } from "../../components/status-badge";
import type { Change } from "../../lib/follow";
import { statusOf } from "../../lib/old-tasks";
import { clean } from "../../lib/text";
import { shortTime } from "../../lib/time";

/** `principal_…` is a person; the ID itself says nothing to a reader. */
const who = (actor = "") => (actor.startsWith("principal_") ? "a user" : clean(actor));

export function Timeline({ changes, ended }: { changes: Change[]; ended: boolean }) {
  if (!changes.length) {
    return <p className="text-sm text-muted-foreground">{ended ? "History is no longer available." : "No history yet."}</p>;
  }
  return (
    <ol aria-label="Timeline" className="space-y-2">
      {changes.map((change) => (
        <li key={change.seq} className="flex flex-wrap items-center gap-3 text-sm">
          <time dateTime={change.occurred_at} className="tabular-nums text-muted-foreground">
            {shortTime(change.occurred_at)}
          </time>
          <StatusBadge {...statusOf({ status: change.to_status })} />
          <span className="text-muted-foreground">{who(change.actor)}</span>
        </li>
      ))}
    </ol>
  );
}
