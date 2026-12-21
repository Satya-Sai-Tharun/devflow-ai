"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { CopyButton, Dialog, ErrorNote, SkeletonRows, Spinner } from "../../components/shared";
import { api, ApiFailure, asFailure } from "../../lib/api";
import type { components } from "../../lib/api-types";
import { clean } from "../../lib/text";
import { fullTime } from "../../lib/time";
import { Button } from "../../components/ui/button";
import { Input } from "../../components/ui/input";
import { Label } from "../../components/ui/label";
import { Card } from "../../components/ui/card";
import { RadioGroup, RadioGroupItem } from "../../components/ui/radio-group";

type Token = components["schemas"]["Token"];

const URL = "/api/v1/tokens";

const explain = (error: unknown) => {
  const failure = asFailure(error);
  return failure.status === 403 ? new ApiFailure(403, failure.code, "Manage tokens from the web app.", failure.requestId) : failure;
};

export function Tokens() {
  const [tokens, setTokens] = useState<Token[]>();
  const [loadError, setLoadError] = useState<ApiFailure>();
  const [error, setError] = useState<ApiFailure>();
  const [busy, setBusy] = useState(false);
  const [creating, setCreating] = useState(false);
  const [secret, setSecret] = useState<string>();
  const [copied, setCopied] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const [revoking, setRevoking] = useState<Token>();
  const [now, setNow] = useState(0);
  const heading = useRef<HTMLHeadingElement>(null);
  const revoked = useRef(false);

  // Revoking removes the button the dialog would give focus back to.
  useEffect(() => {
    if (!revoked.current || revoking) return;
    revoked.current = false;
    heading.current?.focus();
  }, [tokens, revoking]);

  const load = useCallback(async () => {
    try {
      const { items } = await api<{ items: Token[] }>(URL);
      setTokens(items);
      setNow(Date.now());
      setLoadError(undefined);
    } catch (failure) {
      setLoadError(explain(failure));
    }
  }, []);
  // eslint-disable-next-line react-hooks/set-state-in-effect -- state is set after the request answers
  useEffect(() => void load(), [load]);

  const run = async (work: () => Promise<void>) => {
    setBusy(true);
    setError(undefined);
    try {
      await work();
    } catch (failure) {
      setError(explain(failure));
    } finally {
      setBusy(false);
    }
  };

  const create = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    void run(async () => {
      const created = await api<{ token: string }>(URL, {
        method: "POST",
        body: { name: form.get("name"), scope: form.get("scope"), expires_in_days: Number(form.get("days")) },
      });
      setSecret(created.token);
      await load();
    });
  };

  // The secret lives only in this state and is dropped here.
  const forget = () => {
    setCreating(false);
    setSecret(undefined);
    setCopied(false);
    setLeaving(false);
    setError(undefined);
  };
  const close = () => (secret && !copied ? setLeaving(true) : forget());

  const revoke = (token: Token) =>
    void run(async () => {
      await api(`${URL}/${token.token_id}`, { method: "DELETE" });
      await load();
      revoked.current = true;
      setRevoking(undefined);
    });

  return (
    <section aria-labelledby="tokens" className="mt-8">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="tokens" ref={heading} tabIndex={-1} className="text-lg font-semibold">
          Access tokens
        </h2>
        <Button type="button" variant="outline" onClick={() => setCreating(true)}>
          Create token
        </Button>
      </div>

      {loadError ? (
        <ErrorNote error={loadError} title="Could not load tokens" onRetry={() => void load()} />
      ) : !tokens ? (
        <div className="mt-3">
          <SkeletonRows rows={3} />
        </div>
      ) : tokens.length === 0 ? (
        <p className="mt-3 text-sm text-muted-foreground">No tokens. Create one to use the CLI.</p>
      ) : (
        <ul className="mt-3 space-y-2">
          {tokens.map((token) => {
            const ended = token.revoked_at ? "Revoked" : Date.parse(token.expires_at) <= now ? "Expired" : undefined;
            return (
              <Card asChild key={token.token_id} className={`flex flex-wrap items-center justify-between gap-2 ${ended ? "text-muted-foreground" : ""}`}>
              <li>
                <div className="min-w-0">
                  <p className="font-medium break-words">{clean(token.name)}</p>
                  <p className="text-sm text-muted-foreground">
                    {token.scope === "write" ? "Write" : "Read"} · Created {fullTime(token.created_at)} · Expires {fullTime(token.expires_at)} ·{" "}
                    {token.last_used_at ? `Last used ${fullTime(token.last_used_at)}` : "Never used"}
                  </p>
                </div>
                {ended ? (
                  <span className="text-sm font-medium">{ended}</span>
                ) : (
                  <Button type="button" variant="destructive-outline" onClick={() => setRevoking(token)}>
                    Revoke
                  </Button>
                )}
              </li>
              </Card>
            );
          })}
        </ul>
      )}

      <Dialog open={creating} onClose={close} title={secret ? "Your new token" : "Create token"}>
        {secret ? (
          <div className="mt-3 space-y-3">
            <p className="text-sm font-medium">Copy it now. You won&apos;t see it again.</p>
            <p data-testid="secret" className="rounded-md bg-muted p-3 font-mono text-[13px] break-all">
              {secret}
            </p>
            {leaving ? <p role="alert" className="text-sm font-medium text-warning">You have not copied the token.</p> : null}
            <div className="flex flex-wrap justify-end gap-2">
              <CopyButton value={secret} onCopied={() => setCopied(true)} />
              <Button type="button" variant={leaving ? "destructive-outline" : "default"} onClick={leaving ? forget : close}>
                {leaving ? "Close without copying" : "Done"}
              </Button>
            </div>
          </div>
        ) : (
          <form onSubmit={create} className="mt-3 space-y-3">
            {error ? <ErrorNote error={error} /> : null}
            <Label>
              Name
              <Input name="name" required maxLength={100} className="mt-1" />
            </Label>
            <fieldset>
              <legend className="text-sm font-medium">Scope</legend>
              <RadioGroup name="scope" defaultValue="read" aria-label="Scope" className="flex gap-4">
                {(["read", "write"] as const).map((scope) => (
                  <Label key={scope} className="flex min-h-11 items-center gap-2 font-normal capitalize">
                    <RadioGroupItem value={scope} />
                    {scope}
                  </Label>
                ))}
              </RadioGroup>
            </fieldset>
            <Label>
              Expires in (days)
              <Input name="days" type="number" required min={1} max={90} defaultValue={30} className="mt-1" />
            </Label>
            <div className="flex justify-end gap-2">
              <Button type="button" variant="outline" onClick={forget}>
                Cancel
              </Button>
              <Button type="submit" disabled={busy}>
                {busy ? <Spinner /> : null}
                Create
              </Button>
            </div>
          </form>
        )}
      </Dialog>

      <Dialog
        open={revoking !== undefined}
        onClose={() => {
          setRevoking(undefined);
          setError(undefined);
        }}
        title="Revoke this token?"
      >
        {revoking ? (
          <div className="mt-3 space-y-3">
            {error ? <ErrorNote error={error} /> : null}
            <p className="text-sm break-words">
              Anything using “{clean(revoking.name)}” stops working at once.
            </p>
            <div className="flex justify-end gap-2">
              <Button type="button" variant="outline" onClick={() => setRevoking(undefined)}>
                Keep it
              </Button>
              <Button type="button" variant="destructive" disabled={busy} onClick={() => revoke(revoking)}>
                Revoke token
              </Button>
            </div>
          </div>
        ) : null}
      </Dialog>
    </section>
  );
}
