"use client";

import { LoaderCircle } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { ApiFailure } from "../lib/api";
import { clean } from "../lib/text";
import { Alert } from "./ui/alert";
import { Button } from "./ui/button";
import { Dialog as DialogRoot, DialogContent, DialogTitle } from "./ui/dialog";
import { Skeleton as Bar } from "./ui/skeleton";

/** On phones the main action is fixed above the bottom navigation (Design-system.md § 2.3). */
export const actionBar =
  "max-md:fixed max-md:inset-x-0 max-md:m-0 max-md:bottom-[calc(3.8125rem+env(safe-area-inset-bottom))] max-md:z-10 max-md:border-t max-md:bg-card max-md:p-3";

export function Spinner() {
  return <LoaderCircle aria-hidden="true" className="size-4 motion-safe:animate-spin" />;
}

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

/** An error next to its cause, with the request ID so it can be reported. Takes focus when shown. */
export function ErrorNote({ error, title, onRetry }: { error: ApiFailure; title?: string; onRetry?: () => void }) {
  const note = useRef<HTMLDivElement>(null);
  useEffect(() => note.current?.focus(), [error]);
  return (
    <Alert ref={note} tabIndex={-1}>
      {title ? <p className="font-semibold">{title}</p> : null}
      <p className="break-words">{clean(error.message)}</p>
      {error.requestId ? (
        <p className="flex flex-wrap items-center gap-2 font-mono text-[13px]">
          Request {clean(error.requestId)}
          <CopyButton value={error.requestId} />
        </p>
      ) : null}
      {onRetry ? (
        <Button variant="outline" className="mt-2" onClick={onRetry}>
          Try again
        </Button>
      ) : null}
    </Alert>
  );
}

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
