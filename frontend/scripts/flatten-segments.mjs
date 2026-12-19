// On Windows, Next 16 writes `__next.new/__PAGE__.txt` where its router asks for
// `__next.new.__PAGE__.txt`, so every prefetch is a 404. A Linux build needs no change.
import { readdirSync, renameSync, rmSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { pathToFileURL } from "node:url";

export function flattenSegments(out) {
  for (const entry of readdirSync(out, { recursive: true, withFileTypes: true })) {
    if (!entry.isDirectory() || !entry.name.startsWith("__next.")) continue;
    const folder = join(entry.parentPath, entry.name);
    for (const file of readdirSync(folder, { recursive: true, withFileTypes: true })) {
      if (!file.isFile()) continue;
      const from = join(file.parentPath, file.name);
      renameSync(from, join(entry.parentPath, `${entry.name}.${relative(folder, from).split(sep).join(".")}`));
    }
    rmSync(folder, { recursive: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) flattenSegments(process.argv[2]);
