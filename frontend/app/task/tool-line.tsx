// One tool call. It opens to show what a command printed.
import { clean } from "../../lib/text";

export type Tool = {
  kind: "tool";
  seq: number;
  tool: string;
  description: string;
  /** `null` while it runs. */
  status: string | null;
  duration_ms: number | null;
  output: string;
};

const DID: Record<string, string> = {
  list_files: "Listed",
  read_file: "Read",
  search: "Searched",
  edit_file: "Edited",
  write_file: "Wrote",
  run_command: "Ran",
};

export function ToolLine({ line, open }: { line: Tool; open?: boolean }) {
  // The engine's description starts with the tool's name.
  const what = line.description.startsWith(`${line.tool} `) ? line.description.slice(line.tool.length + 1) : line.description;
  const after = [
    line.status === null ? "running" : line.status === "succeeded" ? null : line.status,
    line.duration_ms !== null && line.duration_ms >= 1000 ? `${Math.round(line.duration_ms / 1000)} s` : null,
  ].filter(Boolean);
  const head = (
    <>
      <span className="text-muted-foreground">{DID[line.tool] ?? clean(line.tool)}</span>{" "}
      <span className="font-mono break-all">{clean(what)}</span>
      {after.length ? <span className="text-muted-foreground"> · {after.join(" · ")}</span> : null}
    </>
  );
  if (!line.output) return <p className="text-sm">{head}</p>;
  return (
    <details open={open} className="text-sm">
      <summary className="min-h-8 cursor-pointer">{head}</summary>
      <pre tabIndex={0} className="max-h-64 overflow-auto rounded-md bg-muted p-2 font-mono text-[13px] break-all whitespace-pre-wrap">
        {clean(line.output)}
      </pre>
    </details>
  );
}
