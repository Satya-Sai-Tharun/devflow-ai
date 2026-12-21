import { cn } from "../../lib/utils";

export function Skeleton({ className, ...props }: React.ComponentProps<"div">) {
  return <div data-slot="skeleton" className={cn("h-11 rounded-md bg-muted motion-safe:animate-pulse", className)} {...props} />;
}
