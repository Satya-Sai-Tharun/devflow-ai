"use client";

import { useState } from "react";
import { AppSignIn, useInApp } from "../../components/app-sign-in";
import { ErrorNote, Spinner } from "../../components/shared";
import { api, ApiFailure, asFailure } from "../../lib/api";
import { safeNext } from "../../lib/next-path";
import { Button } from "../../components/ui/button";
import { Input } from "../../components/ui/input";
import { Label } from "../../components/ui/label";

const next = () => window.location.assign(safeNext(new URLSearchParams(window.location.search).get("next")));

export default function SignIn() {
  const app = useInApp();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiFailure>();

  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    setBusy(true);
    setError(undefined);
    try {
      await api("/api/v1/session", { method: "POST", body: { username: form.get("username"), password: form.get("password") } });
      // A full load on purpose: nothing held in memory survives a change of session.
      next();
    } catch (caught) {
      const failure = asFailure(caught);
      // One message for every 401: it never says which half was wrong.
      const say = (message: string) => new ApiFailure(failure.status, failure.code, message);
      if (failure.status === 401) setError(say("Username or password is wrong."));
      else setError(failure.code === "network" && !navigator.onLine ? say("You're offline.") : failure);
      setBusy(false);
    }
  }

  if (app) {
    return (
      <div className="mx-auto mt-16 w-full max-w-sm space-y-4">
        <p className="font-semibold">DevFlow AI</p>
        <h1 className="text-2xl font-semibold">Sign in to your workspace</h1>
        <AppSignIn onDone={next} />
      </div>
    );
  }

  return (
    <form method="post" onSubmit={submit} className="mx-auto mt-16 w-full max-w-sm space-y-4">
      <p className="font-semibold">DevFlow AI</p>
      <h1 className="text-2xl font-semibold">Sign in to your workspace</h1>
      {error ? <ErrorNote error={error} /> : null}
      <Label>
        Username
        <Input name="username" autoComplete="username" autoCapitalize="none" required disabled={busy} className="mt-1" />
      </Label>
      <Label>
        Password
        <Input name="password" type="password" autoComplete="current-password" required disabled={busy} className="mt-1" />
      </Label>
      <Button type="submit" disabled={busy} className="w-full">
        {busy ? <Spinner /> : null}
        Sign in
      </Button>
    </form>
  );
}
