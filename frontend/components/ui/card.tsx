import { Slot } from "radix-ui";
import { cn } from "../../lib/utils";

export function Card({ className, asChild = false, ...props }: React.ComponentProps<"div"> & { asChild?: boolean }) {
  const Comp = asChild ? Slot.Root : "div";
  return <Comp data-slot="card" className={cn("rounded-lg border bg-card p-4", className)} {...props} />;
}
