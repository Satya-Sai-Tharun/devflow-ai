"use client";

import { useState } from "react";
import { Button } from "./ui/button";
import { Dialog as DialogRoot, DialogContent, DialogTitle } from "./ui/dialog";
import { Skeleton as Bar } from "./ui/skeleton";

export function SkeletonRows({ rows }: { rows: number }) {
  return (
    <div role="status" aria-label="Loading" className="space-y-2">
      {Array.from({ length: rows }, (_, row) => (
        <Bar key={row} />
      ))}
    </div>
  );
}

/** `navigator.clipboard` exists only on HTTPS and localhost; the old command works everywhere. */
async function copyText(value: string, beside: HTMLElement) {
  if (navigator.clipboard) return navigator.clipboard.writeText(value);
  const area = document.createElement("textarea");
  area.value = value;
  // Inside the same parent: everything outside an open dialog is inert.
  beside.after(area);
  area.select();
  const done = document.execCommand("copy");
  area.remove();
  beside.focus();
  if (!done) throw new Error("copy refused");
}

function CopyButton({ value, label = "Copy", onCopied }: { value: string; label?: string; onCopied?: () => void }) {
  const [copied, setCopied] = useState<boolean>();
  return (
    <Button
      variant="ghost"
      onClick={(event) =>
        copyText(value, event.currentTarget).then(
          () => {
            setCopied(true);
            onCopied?.();
          },
          () => setCopied(false),
        )
      }
    >
      {copied === undefined ? label : copied ? "Copied" : "Copy failed: select the text"}
    </Button>
  );
}
export { CopyButton };

/** A modal dialog: it traps focus, returns it on close, and Esc asks the owner to close. */
export function Dialog({ open, onClose, title, children }: { open: boolean; onClose: () => void; title: string; children: React.ReactNode }) {
  return (
    <DialogRoot open={open} onOpenChange={(next) => (next ? undefined : onClose())}>
      {/* A click beside the dialog must not throw away what is in it. */}
      <DialogContent aria-describedby={undefined} onInteractOutside={(event) => event.preventDefault()}>
        <DialogTitle className="text-lg font-semibold">{title}</DialogTitle>
        {children}
      </DialogContent>
    </DialogRoot>
  );
}
