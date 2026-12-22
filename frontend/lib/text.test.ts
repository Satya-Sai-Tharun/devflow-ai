import { expect, test } from "vitest";
import { clean } from "./text";

test("text from the engine loses control and direction characters", () => {
  expect(clean("a\u0007b\u001b[31mc\u202Ed\u2066e\u007f")).toBe("ab[31mcde");
  expect(clean("line one\n\tline two")).toBe("line one\n\tline two");
});
