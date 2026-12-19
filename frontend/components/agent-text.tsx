import { Quote } from "lucide-react";
import { clean } from "../lib/text";

/** Model-written text: always plain, always marked as the agent's. */
export function AgentText({ children }: { children: string }) {
  return (
    <figure className="rounded-md border border-dashed bg-muted p-3">
      <figcaption className="flex items-center gap-2 text-xs font-medium text-muted-foreground">
        <Quote aria-hidden="true" className="size-3.5" />
        Written by the agent, not verified
      </figcaption>
      <div tabIndex={0} className="mt-2 max-h-[40vh] max-w-prose overflow-auto break-words whitespace-pre-wrap">
        {clean(children)}
      </div>
    </figure>
  );
}
