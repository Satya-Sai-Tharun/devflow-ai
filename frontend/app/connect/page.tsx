"use client";

import { useEffect, useState } from "react";
import { ErrorNote, Spinner } from "../../components/shared";
import { api, ApiFailure, asFailure } from "../../lib/api";
import { callbackUrl, readRequest, type Request } from "../../lib/connect";
import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";

/** The desktop app opens this page. Nothing is issued until the person presses Allow. */
export default function Connect() {
  const [request, setRequest] = useState<Request | null>();
  const [state, setState] = useState<"asking" | "busy" | "allowed" | "cancelled">("asking");
  const [error, setError] = useState<ApiFailure>();

  useEffect(() => {
    // The address is only there in the browser, after the static page has loaded.
    // eslint-disable-next-line react-hooks/set-state-in-effect
    setRequest(readRequest(window.location.search));
    // Someone not signed in goes to sign-in now, and comes back with the same address.
    api("/api/v1/tokens").catch((caught) => setError(asFailure(caught)));
  }, []);

  async function allow(asked: Request) {
    setState("busy");
    setError(undefined);
    try {
      const { code } = await api<{ code: string }>("/api/v1/native/codes", { method: "POST", body: { code_challenge: asked.challenge } });
      setState("allowed");
      window.location.assign(callbackUrl(asked, code));
    } catch (caught) {
      setError(asFailure(caught));
      setState("asking");
    }
  }

  if (request === undefined) return null;
  return (
    <div className="mx-auto mt-16 w-full max-w-md space-y-4">
      <h1 className="text-2xl font-semibold">Connect the desktop app</h1>
      {error ? <ErrorNote error={error} /> : null}
      {request === null ? (
        <p>This link is not complete. Start sign-in again from the app.</p>
      ) : state === "allowed" ? (
        <p role="status">Sent to the app. You can close this tab.</p>
      ) : state === "cancelled" ? (
        <p role="status">Nothing was shared. You can close this tab.</p>
      ) : (
        <Card className="space-y-3">
          <p>The DevFlow app on this computer asks to act as you for 30 days: read your tasks, start them and decide approvals.</p>
          <p className="text-sm text-muted-foreground">Allow only if you just started sign-in in the app.</p>
          <div className="flex gap-2">
            <Button type="button" disabled={state === "busy"} onClick={() => allow(request)}>
              {state === "busy" ? <Spinner /> : null}
              Allow
            </Button>
            <Button type="button" variant="outline" disabled={state === "busy"} onClick={() => setState("cancelled")}>
              Cancel
            </Button>
          </div>
        </Card>
      )}
    </div>
  );
}
