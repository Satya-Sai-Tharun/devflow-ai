import { Radio, RefreshCw, WifiOff } from "lucide-react";
import { button } from "../../components/ui";
import type { Connection } from "../../lib/follow";
import { shortTime } from "../../lib/time";

/** The state of the stream, never of the task. */
export function ConnectionNote({ state, seenAt, onReconnect }: { state: Connection; seenAt?: string; onReconnect: () => void }) {
  if (state === "ended") return null;
  if (state === "live") {
    return (
      <span className="inline-flex items-center gap-1 text-xs font-medium text-success">
        <Radio aria-hidden="true" className="size-4" /> Live
      </span>
    );
  }
  if (state === "reconnecting") {
    return (
      <span className="inline-flex items-center gap-1 text-xs font-medium text-warning">
        <RefreshCw aria-hidden="true" className="size-4" /> Reconnecting…
      </span>
    );
  }
  return (
    <span className="inline-flex flex-wrap items-center gap-2 text-xs font-medium text-neutral">
      <WifiOff aria-hidden="true" className="size-4" />
      <span role="alert">Offline. Showing the state from {seenAt ? shortTime(seenAt) : "earlier"}.</span>
      <button type="button" className={button.secondary} onClick={onReconnect}>
        Reconnect
      </button>
    </span>
  );
}
