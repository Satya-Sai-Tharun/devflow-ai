"use client";

import { Dialog as DialogPrimitive } from "radix-ui";
import { useRef } from "react";
import { cn } from "../../lib/utils";

export const Dialog = DialogPrimitive.Root;
export const DialogTitle = DialogPrimitive.Title;

/**
 * The backdrop is a plain element, not `DialogPrimitive.Overlay`: that one locks scrolling by
 * adding a `<style>` element, which `style-src 'self'` blocks. `globals.css` locks it instead.
 */
export function DialogContent({ className, ...props }: React.ComponentProps<typeof DialogPrimitive.Content>) {
  // Radix returns focus to a `DialogPrimitive.Trigger`; these dialogs open from state, so the
  // element that had focus is remembered here.
  const opener = useRef<Element>(null);
  return (
    <DialogPrimitive.Portal>
      <div data-slot="dialog-overlay" aria-hidden="true" className="fixed inset-0 z-40 bg-overlay" />
      <DialogPrimitive.Content
        data-slot="dialog-content"
        className={cn(
          "fixed top-1/2 left-1/2 z-50 max-h-[calc(100dvh-2rem)] w-[min(32rem,calc(100%-2rem))] -translate-x-1/2 -translate-y-1/2 overflow-auto rounded-xl border bg-popover p-6 text-popover-foreground shadow-lg",
          className,
        )}
        onOpenAutoFocus={() => {
          opener.current = document.activeElement;
        }}
        onCloseAutoFocus={(event) => {
          event.preventDefault();
          (opener.current as HTMLElement | null)?.focus();
        }}
        {...props}
      />
    </DialogPrimitive.Portal>
  );
}
