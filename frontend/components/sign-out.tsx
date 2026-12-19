"use client";

import { LogOut } from "lucide-react";
import { api } from "../lib/api";
import { button } from "./ui";

export function SignOut({ className = button.secondary }: { className?: string }) {
  async function signOut() {
    // A failed request still leaves: the full page load drops everything held in memory.
    await api("/api/v1/session", { method: "DELETE" }).catch(() => {});
    // A full load on purpose: nothing held in memory survives a change of session.
    // eslint-disable-next-line @next/next/no-location-assign-relative-destination
    window.location.assign("/sign-in/");
  }
  return (
    <button type="button" className={className} onClick={signOut}>
      <LogOut aria-hidden="true" className="size-4" />
      Sign out
    </button>
  );
}
