// Every check of every round, with what it printed.
import type { CheckRun } from "../../lib/engine-types";
import { clean } from "../../lib/text";

const WORDS: Record<string, string> = {
  passed: "✓ Passed",
  failed: "✕ Failed",
  timed_out: "✕ Took too long",
  running: "Running",
  not_run: "Not run",
};

export function Checks({ checks }: { checks: CheckRun[] }) {
  if (!checks.length) return <p className="text-muted-foreground">No check has run.</p>;
  const rounds = [...new Set(checks.map((check) => check.round))];
  return (
    <div className="space-y-3">
      {rounds.map((round) => (
        <section key={round}>
          <h2 className="text-lg font-semibold">Round {round}</h2>
          {checks
            .filter((check) => check.round === round)
            .map((check) => (
              <details key={check.id} className="text-sm">
                <summary className="min-h-8 cursor-pointer">
                  {WORDS[check.status] ?? clean(check.status)} · {clean(check.name)} · <span className="font-mono">{clean(check.command)}</span>
                </summary>
                <pre tabIndex={0} className="max-h-64 overflow-auto rounded-md bg-muted p-2 font-mono text-[13px] break-all whitespace-pre-wrap">
                  {clean(check.output ?? "")}
                </pre>
              </details>
            ))}
        </section>
      ))}
    </div>
  );
}
