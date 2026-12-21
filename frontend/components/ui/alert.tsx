import { cn } from "../../lib/utils";

export function Alert({ className, ...props }: React.ComponentProps<"div">) {
  return <div data-slot="alert" role="alert" className={cn("rounded-md border border-destructive bg-danger-soft p-3 text-sm", className)} {...props} />;
}
