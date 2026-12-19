"use client";

import { useSyncExternalStore } from "react";

type Choice = "system" | "light" | "dark";
declare global {
  interface Window {
    devflowTheme?: { get(): Choice; set(choice: Choice): void };
  }
}

const CHANGED = "devflow-theme";
const subscribe = (notify: () => void) => {
  window.addEventListener(CHANGED, notify);
  return () => window.removeEventListener(CHANGED, notify);
};

export function Appearance() {
  const choice = useSyncExternalStore(
    subscribe,
    () => window.devflowTheme?.get() ?? "system",
    () => "system" as Choice,
  );

  return (
    <fieldset className="mt-6">
      <legend className="text-lg font-semibold">Appearance</legend>
      {(["system", "light", "dark"] as const).map((value) => (
        <label key={value} className="flex min-h-11 items-center gap-2 text-sm capitalize">
          <input
            type="radio"
            name="theme"
            className="size-4 accent-primary"
            checked={choice === value}
            onChange={() => {
              window.devflowTheme?.set(value);
              window.dispatchEvent(new Event(CHANGED));
            }}
          />
          {value}
        </label>
      ))}
    </fieldset>
  );
}
