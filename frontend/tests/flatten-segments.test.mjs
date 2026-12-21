import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "vitest";
import { flattenSegments } from "../scripts/flatten-segments.mjs";

test("moves nested segment files to the dotted names the router asks for", () => {
  const out = mkdtempSync(join(tmpdir(), "devflow-out-"));
  mkdirSync(join(out, "new", "__next.new"), { recursive: true });
  writeFileSync(join(out, "new", "__next.new", "__PAGE__.txt"), "page");
  writeFileSync(join(out, "new", "__next._tree.txt"), "tree");
  flattenSegments(out);
  expect(readFileSync(join(out, "new", "__next.new.__PAGE__.txt"), "utf8")).toBe("page");
  expect(existsSync(join(out, "new", "__next.new"))).toBe(false);
  expect(existsSync(join(out, "new", "__next._tree.txt"))).toBe(true);
});
