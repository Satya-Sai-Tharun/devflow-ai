"use client";

import { useEffect, useState, useSyncExternalStore } from "react";
import { command, inApp } from "../lib/transport";
import { Spinner } from "./shared";
import { Button } from "./ui/button";
import { Input } from "./ui/input";
import { Label } from "./ui/label";

/** False while the page is being exported, so the app's screens appear after loading. */
export const useInApp = () => useSyncExternalStore(() => () => {}, inApp, () => false);

/** Sign-in through the browser: the app never sees a password. */
export function AppSignIn({ onDone }: { onDone: () => void }) {
  const [server, setServer] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();

  useEffect(() => {
    void command<string | null>("server").then((saved) => setServer((typed) => typed || (saved ?? "http://127.0.0.1:8000")));
  }, []);

  // Not a form: it also appears inside the new-task form.
  async function signIn() {
    setBusy(true);
    setError(undefined);
    try {
      await command("sign_in", { server });
      onDone();
    } catch (refused) {
      // The shell answers with a sentence meant for the person.
      setError(String(refused));
      setBusy(false);
    }
  }

  return (
    <div className="space-y-4">
      {error ? (
        <p role="alert" className="rounded-md border border-destructive bg-danger-soft p-3 text-sm">
          {error}
        </p>
      ) : null}
      <Label>
        Server address
        <Input
          value={server}
          onChange={(event) => setServer(event.target.value)}
          onKeyDown={(event) => {
            if (event.key !== "Enter") return;
            event.preventDefault();
            void signIn();
          }}
          disabled={busy} autoCapitalize="none" className="mt-1" />
      </Label>
      <Button type="button" onClick={signIn} disabled={busy || !server} className="w-full">
        {busy ? <Spinner /> : null}
        {busy ? "Waiting for your browser" : "Sign in with your browser"}
      </Button>
    </div>
  );
}
