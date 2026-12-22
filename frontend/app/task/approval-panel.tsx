"use client";

// The question a task asks before it runs a command (Design-system.md § 2.5).
import { useState } from "react";
import { CommandText } from "../../components/command-text";
import { Button } from "../../components/ui/button";
import { call, EngineError } from "../../lib/engine";
import type { Approval, Decision } from "../../lib/engine-types";
import { clean } from "../../lib/text";

/** Sends one decision at a time. `null` while the first is on its way. */
export function decider() {
  let busy = false;
  return async (approval_id: string, decision: Decision): Promise<{ problem: string | null } | null> => {
    if (busy) return null;
    busy = true;
    try {
      await call("decide_approval", { approval_id, decision });
      return { problem: null };
    } catch (error) {
      if (!(error instanceof EngineError)) throw error;
      return { problem: error.message };
    } finally {
      busy = false;
    }
  };
}

/** Before the first command ever is allowed, what that means is explained. */
export const needsNotice = (decision: Decision, seen: boolean) => !seen && decision.startsWith("allow");

/** What an allowed command can do, said before the first one is allowed. */
export function Notice({ image, network }: { image: string | null; network: boolean }) {
  return (
    <p className="mt-2 text-sm">
      {image === null
        ? "An allowed command runs on your computer with your rights. It can read, change and delete your files and use the network. It is not shut in a box."
        : `An allowed command runs in a container. It can change any file in the task’s copy and cannot read your other files. It ${
            network ? "can" : "cannot"
          } use the network. A flaw in Docker or Podman could let it out.`}{" "}
      Allow only what you understand.
    </p>
  );
}

/** The heading, never a button: a key pressed by habit must not allow anything. */
export const focusHeading = (heading: HTMLElement | null) => heading?.focus();

export function ApprovalPanel({
  approval,
  project,
  image = null,
  now,
  busy,
  onDecide,
}: {
  approval: Approval | null;
  project: string;
  /** The container image its commands run in, if any. */
  image?: string | null;
  now: number;
  busy: boolean;
  onDecide: (decision: Decision) => void;
}) {
  // Kept, so that the focus is moved once and not at every tick.
  const [focus] = useState(() => focusHeading);
  if (!approval) return null;
  const expired = now >= approval.expires_at;
  const choice = (decision: Decision, label: string, variant?: "outline" | "destructive") => (
    <Button type="button" variant={variant} className="min-h-11" disabled={busy || expired} onClick={() => onDecide(decision)}>
      {label}
    </Button>
  );

  return (
    <section key={approval.id} aria-labelledby="question" className="space-y-3 rounded-lg border-2 border-attention bg-card p-4">
      <h2 id="question" ref={focus} tabIndex={-1} className="text-lg font-semibold">
        DevFlow wants to run a command
      </h2>
      <CommandText command={approval.detail} />
      <p className="text-sm">
        In: the task’s copy of {clean(project)}
        <br />
        {image === null ? "It runs on your computer with your rights." : `It runs in a container of ${clean(image)}, which sees only the task’s copy.`}
      </p>
      {expired && (
        <p role="alert" className="text-sm font-medium text-warning">
          This request expired.
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        {choice("allow_once", "Allow once")}
        {choice("allow_always", `Always allow in ${clean(project)}`, "outline")}
        {choice("decline", "Decline", "outline")}
        {choice("stop", "Stop", "destructive")}
      </div>
    </section>
  );
}
