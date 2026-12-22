// node --test tools/licenses.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { allowed } from "./licenses.mjs";

test("a_choice_needs_one_licence_that_fits", () => {
  assert.ok(allowed("MIT OR GPL-3.0-only"));
  assert.ok(allowed("GPL-3.0-only/MIT"));
  assert.ok(allowed("Apache-2.0 WITH LLVM-exception"));
});

test("a_combination_needs_every_licence_to_fit", () => {
  assert.ok(allowed("(MIT OR Apache-2.0) AND Unicode-3.0"));
  assert.ok(!allowed("MIT AND GPL-3.0-only"));
  assert.ok(!allowed("(GPL-2.0-only OR LGPL-3.0-or-later) AND MIT"));
});

test("what_is_not_known_does_not_fit", () => {
  for (const text of ["", "SEE LICENSE IN file", "GPL-3.0-only", "AGPL-3.0", "MIT OR", "(MIT", undefined]) {
    assert.ok(!allowed(text), String(text));
  }
});
