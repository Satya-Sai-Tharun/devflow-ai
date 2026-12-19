"use client";

import { LoaderCircle } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import type { ApiFailure } from "../lib/api";
import { clean } from "../lib/text";

const base =
  "inline-flex min-h-11 items-center justify-center gap-2 rounded-md px-4 text-sm font-medium disabled:cursor-not-allowed disabled:opacity-60";

export const button = {
  primary: `${base} bg-primary text-primary-foreground`,
  secondary: `${base} border border-input bg-card hover:bg-accent`,
  ghost: `${base} hover:bg-accent`,
  danger: `${base} bg-destructive text-destructive-foreground`,
  dangerOutline: `${base} border border-destructive text-destructive hover:bg-danger-soft`,
};

export const field = "w-full rounded-sm border border-input bg-card px-3 text-base";
export const card = "rounded-lg border bg-card p-4";
/** On phones the main action is fixed above the bottom navigation (Design-system.md § 2.3). */
export const actionBar =
  "max-md:fixed max-md:inset-x-0 max-md:m-0 max-md:bottom-[calc(3.8125rem+env(safe-area-inset-bottom))] max-md:z-10 max-md:border-t max-md:bg-card max-md:p-3";

export function Spinner() {
  return <LoaderCircle aria-hidden="true" className="size-4 motion-safe:animate-spin" />;
}

export function Skeleton({ rows }: { rows: number }) {
  return (
    <div role="status" aria-label="Loading" className="space-y-2">
      {Array.from({ length: rows }, (_, row) => (
        <div key={row} className="h-11 rounded-md bg-muted motion-safe:animate-pulse" />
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
    <button
      type="button"
      className={button.ghost}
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
    </button>
  );
}
export { CopyButton };

/** An error next to its cause, with the request ID so it can be reported. Takes focus when shown. */
export function ErrorNote({ error, title, onRetry }: { error: ApiFailure; title?: string; onRetry?: () => void }) {
  const note = useRef<HTMLDivElement>(null);
  useEffect(() => note.current?.focus(), [error]);
  return (
    <div ref={note} role="alert" tabIndex={-1} className="rounded-md border border-destructive bg-danger-soft p-3 text-sm">
      {title ? <p className="font-semibold">{title}</p> : null}
      <p className="break-words">{clean(error.message)}</p>
      {error.requestId ? (
        <p className="flex flex-wrap items-center gap-2 font-mono text-[13px]">
          Request {clean(error.requestId)}
          <CopyButton value={error.requestId} />
        </p>
      ) : null}
      {onRetry ? (
        <button type="button" className={`${button.secondary} mt-2`} onClick={onRetry}>
          Try again
        </button>
      ) : null}
    </div>
  );
}

/** A native modal dialog: it traps focus, closes on Esc and returns focus by itself. */
export function Dialog({ open, onClose, title, children }: { open: boolean; onClose: () => void; title: string; children: React.ReactNode }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const heading = useId();
  const wanted = useRef(open);
  useEffect(() => {
    wanted.current = open;
    if (open && !dialog.current?.open) dialog.current?.showModal();
    if (!open && dialog.current?.open) dialog.current.close();
  }, [open]);
  return (
    <dialog
      ref={dialog}
      aria-labelledby={heading}
      onClose={(event) => {
        // A browser may close on a repeated Esc despite onCancel; stay open while the owner says so.
        const element = event.currentTarget;
        onClose();
        setTimeout(() => wanted.current && !element.open && element.isConnected && element.showModal());
      }}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      className="m-auto w-[min(32rem,calc(100%-2rem))] rounded-xl border bg-popover p-6 text-popover-foreground shadow-lg backdrop:bg-overlay"
    >
      {open ? (
        <>
          <h2 id={heading} className="text-lg font-semibold">
            {title}
          </h2>
          {children}
        </>
      ) : null}
    </dialog>
  );
}
