import { cn } from "../../lib/utils";

export function Textarea({ className, ...props }: React.ComponentProps<"textarea">) {
  return <textarea data-slot="textarea" className={cn("w-full rounded-sm border border-input bg-card px-3 py-2 text-base", className)} {...props} />;
}
