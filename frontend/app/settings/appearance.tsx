"use client";

import { useSyncExternalStore } from "react";
import { Label } from "../../components/ui/label";
import { RadioGroup, RadioGroupItem } from "../../components/ui/radio-group";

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

  // Radix writes style attributes into server-rendered markup, which the Content Security Policy
  // blocks. Rendered in the browser only, the same styles go through the CSSOM, which it allows.
  const mounted = useSyncExternalStore(
    subscribe,
    () => true,
    () => false,
  );

  return (
    <fieldset className="mt-6">
      <legend className="text-lg font-semibold">Appearance</legend>
      {mounted ? <RadioGroup
        aria-label="Appearance"
        value={choice}
        onValueChange={(value) => {
          window.devflowTheme?.set(value as Choice);
          window.dispatchEvent(new Event(CHANGED));
        }}
      >
        {(["system", "light", "dark"] as const).map((value) => (
          <Label key={value} className="flex min-h-11 items-center gap-2 font-normal capitalize">
            <RadioGroupItem value={value} />
            {value}
          </Label>
        ))}
      </RadioGroup> : <div className="min-h-33" />}
    </fieldset>
  );
}
