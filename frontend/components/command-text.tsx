// A command to be allowed: all of it, exactly as it will run (Design-system.md § 2.5).

// Characters that hide, reorder or break text. Tab and new line show by themselves.
const HIDDEN = /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b-\u200f\u2028-\u202e\u2060-\u2069\ufeff]/g;

/** A hidden character is shown, not removed: it is part of what runs. */
const visible = (command: string) =>
  command.replace(HIDDEN, (c) => `⟨U+${c.charCodeAt(0).toString(16).toUpperCase().padStart(4, "0")}⟩`);

export function CommandText({ command }: { command: string }) {
  return (
    <pre tabIndex={0} dir="ltr" className="rounded-md border bg-muted p-3 font-mono text-sm break-all whitespace-pre-wrap">
      {visible(command)}
    </pre>
  );
}
