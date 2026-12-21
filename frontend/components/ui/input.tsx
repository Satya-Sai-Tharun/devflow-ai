import { cn } from "../../lib/utils";

export function Input({ className, ...props }: React.ComponentProps<"input">) {
  return <input data-slot="input" className={cn("h-11 w-full rounded-sm border border-input bg-card px-3 text-base", className)} {...props} />;
}
