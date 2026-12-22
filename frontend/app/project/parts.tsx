import { Button } from "../../components/ui/button";
import type { EngineError } from "../../lib/engine";
import type { CommandRule } from "../../lib/engine-types";

/** The commands the user chose to always allow. */
export function Rules({ rules, onRemove }: { rules: CommandRule[]; onRemove: (id: string) => void }) {
  if (rules.length === 0) return <p className="text-muted-foreground">None. DevFlow asks before it runs any other command.</p>;
  return (
    <ul className="space-y-2">
      {rules.map((rule) => (
        <li key={rule.id} className="flex items-center gap-2">
          <code className="min-w-0 flex-1 rounded-sm bg-muted p-2 font-mono break-all whitespace-pre-wrap">{rule.command}</code>
          <Button variant="outline" aria-label={`Stop always allowing ${rule.command}`} onClick={() => onRemove(rule.id)}>
            Remove
          </Button>
        </li>
      ))}
    </ul>
  );
}

export function RemoveText({ name }: { name: string }) {
  return (
    <p className="my-3">
      {name} and its tasks are removed from DevFlow. Your folder is not changed.
    </p>
  );
}

export function MovedFolder({ error, onChoose }: { error: EngineError; onChoose: () => void }) {
  return (
    <div role="alert" className="space-y-2 rounded-md border border-destructive p-3">
      <p>{error.message} It may have been moved or renamed.</p>
      <Button variant="outline" onClick={onChoose}>
        Choose the folder again
      </Button>
    </div>
  );
}
