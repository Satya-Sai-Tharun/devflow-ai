"use client";

import { LogOut } from "lucide-react";
import { useState } from "react";
import { api, ApiFailure, asFailure } from "../lib/api";
import { command, inApp } from "../lib/transport";
import { ErrorNote } from "./shared";
import { Button } from "./ui/button";

export function SignOut({ variant = "outline", className }: { variant?: "outline" | "ghost"; className?: string }) {
  const [error, setError] = useState<ApiFailure>();

  async function signOut() {
    setError(undefined);
    try {
      // The app revokes its own token; the website ends its session.
      if (inApp()) await command("sign_out");
      else await api("/api/v1/session", { method: "DELETE" });
    } catch (caught) {
      const failure = typeof caught === "string" ? new ApiFailure(0, "sign_out", caught) : asFailure(caught);
      // 401 means the session is already gone. Anything else leaves it alive, so say so.
      if (failure.status !== 401) return setError(failure);
    }
    // A full load on purpose: nothing held in memory survives a change of session.
    // eslint-disable-next-line @next/next/no-location-assign-relative-destination
    window.location.assign("/sign-in/");
  }
  return (
    <>
      {error ? <ErrorNote error={error} title="Sign-out failed. You are still signed in." /> : null}
      <Button variant={variant} className={className} onClick={signOut}>
        <LogOut aria-hidden="true" className="size-4" />
        Sign out
      </Button>
    </>
  );
}
