"use client";

// The commands DevFlow may run without asking, for the user to read and change
// before they are saved.
import { useState } from "react";
import { sentTo } from "../app/welcome/steps";
import type { Check, Provider } from "../lib/engine-types";
import { Button } from "./ui/button";
import { Input } from "./ui/input";
import { Label } from "./ui/label";

const CHECK_SECONDS = 600;

/** The list with the entry at `at` one place earlier or later. */
export function move<T>(list: T[], at: number, by: -1 | 1): T[] {
  const to = at + by;
  if (to < 0 || to >= list.length) return list;
  const next = [...list];
  [next[at], next[to]] = [next[to], next[at]];
  return next;
}

export function CommandsForm({
  setup: suggested,
  checks: found,
  provider,
  onSave,
  saveLabel = "Add project",
}: {
  setup: string | null;
  checks: Check[];
  provider: Pick<Provider, "name" | "base_url">;
  onSave: (setup: string | null, checks: Check[]) => void;
  saveLabel?: string;
}) {
  const [setup, setSetup] = useState(suggested ?? "");
  const [checks, setChecks] = useState(found);
  const edit = (at: number, change: Partial<Check>) =>
    setChecks(checks.map((check, n) => (n === at ? { ...check, ...change } : check)));

  return (
    <form
      className="max-w-prose space-y-4"
      onSubmit={(event) => {
        event.preventDefault();
        const filled = checks.filter((check) => check.command.trim());
        onSave(setup.trim() || null, filled.map((check, n) => ({ ...check, name: check.name.trim() || `check ${n + 1}` })));
      }}
    >
      <div>
        <Label htmlFor="setup">Setup command, run once in each task&apos;s copy</Label>
        <Input id="setup" className="font-mono" value={setup} onChange={(event) => setSetup(event.target.value)} />
      </div>
      <fieldset className="space-y-2">
        <legend className="font-medium">Checks that prove a change works</legend>
        {checks.map((check, n) => (
          <div key={n} className="flex flex-wrap gap-2">
            <Input aria-label={`Name of check ${n + 1}`} className="w-32" value={check.name} onChange={(event) => edit(n, { name: event.target.value })} />
            <Input
              aria-label={`Command of check ${n + 1}`}
              className="min-w-0 flex-1 font-mono"
              value={check.command}
              onChange={(event) => edit(n, { command: event.target.value })}
            />
            <Button variant="ghost" aria-label={`Move check ${n + 1} up`} disabled={n === 0} onClick={() => setChecks(move(checks, n, -1))}>
              ↑
            </Button>
            <Button variant="ghost" aria-label={`Move check ${n + 1} down`} disabled={n === checks.length - 1} onClick={() => setChecks(move(checks, n, 1))}>
              ↓
            </Button>
            <Button variant="ghost" onClick={() => setChecks(checks.filter((_, other) => other !== n))}>
              Remove
            </Button>
          </div>
        ))}
        <Button variant="outline" onClick={() => setChecks([...checks, { name: "", command: "", timeout_s: CHECK_SECONDS }])}>
          Add a check
        </Button>
      </fieldset>
      <p>
        DevFlow runs these commands on your computer without asking again. {sentTo(provider)}
      </p>
      <Button type="submit">{saveLabel}</Button>
    </form>
  );
}
