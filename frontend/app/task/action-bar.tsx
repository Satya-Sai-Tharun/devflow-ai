"use client";

// What happens with a finished change (Design-system.md § 2.4).
import { CopyButton } from "../../components/shared";
import { Button } from "../../components/ui/button";
import { call } from "../../lib/engine";
import type { ChangeSet, CheckRun, Task } from "../../lib/engine-types";
import { clean } from "../../lib/text";

/** Whether the last checks say the change does not work. */
export function needsWarning(task: Pick<Task, "terminal_reason">, checks: Pick<CheckRun, "round" | "status">[]) {
  const last = Math.max(0, ...checks.map((check) => check.round));
  return (
    task.terminal_reason === "verification_failed" ||
    checks.some((check) => check.round === last && (check.status === "failed" || check.status === "timed_out"))
  );
}

export const refusal = (code: string) =>
  code === "apply_dirty" || code === "apply_conflict"
    ? "Your folder was not changed. Keep as branch leaves the work in your repository for you to merge."
    : "";

export const discardQuestion = (files: number) =>
  `${files} changed ${files === 1 ? "file" : "files"} will be deleted. This cannot be undone.`;

/** Where to go once the follow-up is made. */
export async function askForMore(task_id: string, prompt: string) {
  const next = await call("follow_up", { task_id, prompt });
  return `/task/?id=${encodeURIComponent(next.id)}`;
}

export function ActionBar({
  change,
  project,
  branch,
  warn,
  busy,
  problem,
  onApply,
  onKeep,
  onDiscard,
}: {
  change: ChangeSet;
  project: string;
  branch: string | null;
  warn: boolean;
  busy: boolean;
  problem: { code: string; message: string } | null;
  onApply: () => void;
  onKeep: () => void;
  onDiscard: () => void;
}) {
  if (change.status === "applied") return <p className="font-medium">Applied to {clean(project)}. The edits are uncommitted.</p>;
  if (change.status === "discarded") return <p className="font-medium">Discarded.</p>;
  if (change.status === "branch_kept") {
    return (
      <p className="flex flex-wrap items-center gap-2 font-medium">
        Kept as branch <span className="font-mono">{clean(branch ?? "")}</span>
        <CopyButton value={branch ?? ""} />
      </p>
    );
  }
  return (
    <section aria-label="What to do with the change" className="space-y-2">
      {warn && <p className="rounded-md bg-warning-soft p-3 text-sm text-warning">The checks did not pass.</p>}
      {problem && (
        <div role="alert" className="text-sm text-danger">
          <p className="break-words">{clean(problem.message)}</p>
          <p>{refusal(problem.code)}</p>
        </div>
      )}
      <div className="flex flex-wrap gap-2">
        <Button type="button" className="min-h-11" disabled={busy} onClick={onApply}>
          Apply to my folder
        </Button>
        <Button type="button" variant="outline" className="min-h-11" disabled={busy} onClick={onKeep}>
          Keep as branch
        </Button>
        <Button type="button" variant="destructive" className="min-h-11" disabled={busy} onClick={onDiscard}>
          Discard…
        </Button>
      </div>
    </section>
  );
}
