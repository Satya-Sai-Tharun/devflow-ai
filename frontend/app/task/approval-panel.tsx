"use client";

import { useEffect, useState } from "react";
import { AgentText } from "../../components/agent-text";
import { StatusBadge } from "../../components/status-badge";
import { actionBar } from "../../components/shared";
import { expiry } from "../../lib/expiry";
import { statusOf, type Approval } from "../../lib/old-tasks";
import { clean } from "../../lib/text";
import { fullTime } from "../../lib/time";
import { Button } from "../../components/ui/button";
import { Input } from "../../components/ui/input";
import { Label } from "../../components/ui/label";
import { Card } from "../../components/ui/card";

const REASON_LIMIT = 500;

type Props = {
  gate: Approval;
  busy: boolean;
  onDecide: (decision: "approve" | "reject", reason: string) => void;
  onExpired: () => void;
};

export function ApprovalPanel({ gate, busy, onDecide, onExpired }: Props) {
  const [reason, setReason] = useState("");
  const [now, setNow] = useState(() => Date.now());
  const left = expiry(gate.expires_at, now);
  // Verbatim: the scope is a platform fact and is never paraphrased.
  const scope = clean(typeof gate.scope === "string" ? gate.scope : JSON.stringify(gate.scope));

  useEffect(() => {
    if (left.over) return onExpired();
    const timer = setTimeout(() => setNow(Date.now()), Math.min(15_000, Math.max(1000, Date.parse(gate.expires_at) - now)));
    return () => clearTimeout(timer);
  }, [now, left.over, gate.expires_at, onExpired]);

  const decide = (decision: "approve" | "reject") => onDecide(decision, reason.trim());

  return (
    <Card asChild className="space-y-3 border-attention">
    <section aria-labelledby="decision">
      <div className="flex flex-wrap items-center gap-3">
        <StatusBadge {...statusOf({ status: "needs_approval" })} />
        <h2 id="decision" className="text-lg font-semibold">
          Decision needed
        </h2>
      </div>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
        <dt className="text-muted-foreground">Scope</dt>
        <dd className="font-mono break-all">{scope}</dd>
        <dt className="text-muted-foreground">Expires</dt>
        <dd>
          {fullTime(gate.expires_at)} <span className={left.soon ? "font-medium text-warning" : "text-muted-foreground"}>({left.text})</span>
        </dd>
        <dt className="text-muted-foreground">Requested</dt>
        <dd>{fullTime(gate.requested_at)}</dd>
        <dt className="text-muted-foreground">Gate</dt>
        <dd className="font-mono break-all">{clean(gate.approval_id)}</dd>
      </dl>
      {left.urgent ? (
        <p role="alert" className="text-sm font-medium text-warning">
          {left.over ? "This request expired." : "This request expires in under 5 minutes."}
        </p>
      ) : null}
      <AgentText>{gate.summary}</AgentText>
      {gate.detail ? <AgentText>{gate.detail}</AgentText> : null}
      <Label>
        Reason (optional)
        <Input value={reason} maxLength={REASON_LIMIT} onChange={(event) => setReason(event.target.value)} className="mt-1" />
      </Label>
      <div data-action-bar className={`${actionBar} flex flex-wrap items-center justify-end gap-2`}>
        <p data-testid="decision-scope" className="mr-auto max-h-16 min-w-0 overflow-auto font-mono text-[13px] break-all md:hidden">
          {scope}
        </p>
        <Button type="button" variant="destructive-outline" disabled={busy || left.over} onClick={() => decide("reject")}>
          Reject
        </Button>
        <Button type="button" disabled={busy || left.over} onClick={() => decide("approve")}>
          Approve
        </Button>
      </div>
    </section>
    </Card>
  );
}
