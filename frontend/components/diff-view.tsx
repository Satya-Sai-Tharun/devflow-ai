"use client";

// One file of a change, with a sign and line numbers on each line.
import { useState } from "react";
import { parseDiff } from "../lib/diff";
import type { FileDiff } from "../lib/engine-types";
import { clean } from "../lib/text";
import { Button } from "./ui/button";

export const MORE = 2000;
const WIDE = 2000;

const KINDS = { changed: "Changed", added: "Added", removed: "Removed", renamed: "Renamed" };
const COLOURS = { "+": "bg-success-soft", "-": "bg-danger-soft", " ": "", "@": "bg-muted text-muted-foreground" };

const short = (text: string) =>
  text.length > WIDE ? `${clean(text.slice(0, WIDE))} … (${text.length - WIDE} more characters)` : clean(text);

export function DiffView({ file }: { file: FileDiff }) {
  const [shown, setShown] = useState(MORE);
  const { kind, from, binary, lines } = parseDiff(file.text);
  return (
    <div className="min-w-0 space-y-2">
      <p className="text-sm font-medium break-all">
        {KINDS[kind]}
        {from ? ` from ${clean(from)}` : ""}: <span className="font-mono">{clean(file.path)}</span>
      </p>
      {binary && <p className="text-sm text-muted-foreground">This is a binary file, so its content is not shown.</p>}
      {file.truncated && (
        <p className="text-sm text-warning">The diff is too large to show all of it. Open the file in your editor to see the rest.</p>
      )}
      <div tabIndex={0} aria-label={`Diff of ${clean(file.path)}`} className="overflow-auto rounded-md border font-mono text-[13px]">
        {lines.slice(0, shown).map((line, i) => (
          <div key={i} className={`flex gap-2 px-2 ${COLOURS[line.sign]}`}>
            <span className="w-10 shrink-0 text-right text-muted-foreground select-none">{line.old}</span>
            <span className="w-10 shrink-0 text-right text-muted-foreground select-none">{line.new}</span>
            <span className="w-2 shrink-0">{line.sign === "@" ? "" : line.sign}</span>
            <span className="break-all whitespace-pre-wrap">{short(line.text)}</span>
          </div>
        ))}
      </div>
      {lines.length > shown && (
        <Button type="button" variant="outline" onClick={() => setShown(shown + MORE)}>
          Show more
        </Button>
      )}
    </div>
  );
}
