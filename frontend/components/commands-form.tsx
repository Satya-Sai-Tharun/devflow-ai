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
  image: named = null,
  network: online = false,
  provider,
  onSave,
  saveLabel = "Add project",
}: {
  setup: string | null;
  checks: Check[];
  image?: string | null;
  network?: boolean;
  provider: Pick<Provider, "name" | "base_url">;
  onSave: (setup: string | null, checks: Check[], container: { container_image: string | null; container_network: boolean }) => void;
  saveLabel?: string;
}) {
  const [setup, setSetup] = useState(suggested ?? "");
  const [checks, setChecks] = useState(found);
  const [image, setImage] = useState(named ?? "");
  const [network, setNetwork] = useState(online);
  const edit = (at: number, change: Partial<Check>) =>
    setChecks(checks.map((check, n) => (n === at ? { ...check, ...change } : check)));

  return (
    <form
      className="max-w-prose space-y-4"
      onSubmit={(event) => {
        event.preventDefault();
        const filled = checks.filter((check) => check.command.trim());
        onSave(
          setup.trim() || null,
          filled.map((check, n) => ({ ...check, name: check.name.trim() || `check ${n + 1}` })),
          { container_image: image.trim() || null, container_network: network },
        );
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
      <div>
        <Label htmlFor="image">Container image (optional, needs Docker or Podman)</Label>
        <Input id="image" className="font-mono" placeholder="node:24" value={image} onChange={(event) => setImage(event.target.value)} />
        <p className="text-sm">
          With an image, every command runs in a container that sees only the task&apos;s copy. The setup command has the network.
        </p>
        {image.trim() && (
          <label className="mt-1 flex min-h-11 items-center gap-2">
            <input type="checkbox" checked={network} onChange={(event) => setNetwork(event.target.checked)} />
            Let checks and the agent&apos;s commands use the network
          </label>
        )}
      </div>
      <p>
        DevFlow runs these commands {image.trim() ? "in a container" : "on your computer"} without asking again. {sentTo(provider)}
      </p>
      <Button type="submit">{saveLabel}</Button>
    </form>
  );
}
