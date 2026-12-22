// A unified diff of one file, as Git writes it.

export type Line =
  | { sign: "@"; old: null; new: null; text: string }
  | { sign: "+" | "-" | " "; old: number | null; new: number | null; text: string };

export type Parsed = { kind: "changed" | "added" | "removed" | "renamed"; from: string | null; binary: boolean; lines: Line[] };

export function parseDiff(diff: string): Parsed {
  const parsed: Parsed = { kind: "changed", from: null, binary: false, lines: [] };
  let before = 0;
  let after = 0;
  let inside = false;
  for (const row of diff.replace(/\n$/, "").split("\n")) {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(row);
    if (hunk) {
      inside = true;
      before = Number(hunk[1]);
      after = Number(hunk[2]);
      parsed.lines.push({ sign: "@", old: null, new: null, text: row });
    } else if (row.startsWith("diff --git ")) {
      inside = false;
    } else if (!inside) {
      // Headers are read only outside a hunk: a removed line can look like one.
      if (row.startsWith("new file mode")) parsed.kind = "added";
      else if (row.startsWith("deleted file mode")) parsed.kind = "removed";
      else if (row.startsWith("rename from ")) [parsed.kind, parsed.from] = ["renamed", row.slice(12)];
      else if (row.startsWith("Binary files ")) parsed.binary = true;
    } else if (row.startsWith("+")) {
      parsed.lines.push({ sign: "+", old: null, new: after++, text: row.slice(1) });
    } else if (row.startsWith("-")) {
      parsed.lines.push({ sign: "-", old: before++, new: null, text: row.slice(1) });
    } else if (row.startsWith(" ")) {
      parsed.lines.push({ sign: " ", old: before++, new: after++, text: row.slice(1) });
    }
  }
  return parsed;
}

const PROOF = [
  /(^|\/)(tests?|__tests__|spec)\//,
  /\.(test|spec)\.[^/]+$/,
  /_(test|spec)\.[^/]+$/,
  /(^|\/)test_[^/]*\.py$/,
  /(^|\/)(package\.json|Cargo\.toml|pyproject\.toml|pytest\.ini|tox\.ini|Makefile|go\.mod|conftest\.py)$/,
  /(^|\/)((vitest|jest|playwright|eslint)\.config\.[^/]+|tsconfig[^/]*\.json)$/,
  /^\.github\/workflows\//,
];

/** A test or the settings of a check: changing one can make checks pass that should not (T11). */
export const changesTests = (path: string) => PROOF.some((pattern) => pattern.test(path));
