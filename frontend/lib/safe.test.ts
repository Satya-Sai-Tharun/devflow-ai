import { expect, test } from "vitest";
import { safeNext } from "./next-path";
import { clean } from "./text";

test("next stays on this site", () => {
  for (const good of ["/", "/new/", "/task/?id=task_1"]) expect(safeNext(good)).toBe(good);
  for (const bad of [null, "", "https://evil.example", "//evil.example", "/\\evil.example", "/\t/evil.example", "/\n/evil", "javascript:alert(1)", "task"])
    expect(safeNext(bad), String(bad)).toBe("/");
});

test("server text loses control and direction characters", () => {
  expect(clean("a\u0007b\u001b[31mc\u202Ed\u2066e\u007f")).toBe("ab[31mcde");
  expect(clean("line one\n\tline two")).toBe("line one\n\tline two");
});
