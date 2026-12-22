import { Ban, Circle, CircleCheck, CircleDot, CircleX, Clock, LoaderCircle, OctagonPause, ShieldAlert, TriangleAlert } from "lucide-react";
import type { Icon, Tone } from "../lib/tasks";
import { clean } from "../lib/text";

const ICONS: Record<Icon, typeof Clock> = {
  clock: Clock,
  circle: Circle,
  dot: CircleDot,
  shield: ShieldAlert,
  check: CircleCheck,
  cross: CircleX,
  ban: Ban,
  pause: OctagonPause,
  loader: LoaderCircle,
  warning: TriangleAlert,
};

const TONES: Record<Tone, string> = {
  success: "bg-success-soft text-success",
  warning: "bg-warning-soft text-warning",
  danger: "bg-danger-soft text-danger",
  info: "bg-info-soft text-info",
  attention: "bg-attention-soft text-attention",
  neutral: "bg-neutral-soft text-neutral",
};

/** The only place a state gets a colour; the label carries the meaning. */
export function StatusBadge({ label, tone, icon }: { label: string; tone: Tone; icon: Icon }) {
  const Mark = ICONS[icon];
  return (
    <span className={`inline-flex items-center gap-1 rounded-sm px-2 py-1 text-xs font-medium whitespace-nowrap ${TONES[tone]}`}>
      <Mark aria-hidden="true" className="size-3.5" />
      {clean(label)}
    </span>
  );
}
