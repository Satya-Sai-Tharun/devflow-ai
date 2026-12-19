import { expect, test } from "vitest";
import { expiry } from "./expiry";

const now = Date.parse("2026-01-01T00:00:00Z");
const at = (seconds: number) => new Date(now + seconds * 1000).toISOString();

test("says how long is left, warns under an hour and stops at zero", () => {
  expect(expiry(at(23 * 3600 + 100), now)).toEqual({ text: "in 23 h", soon: false, urgent: false, over: false });
  expect(expiry(at(42 * 60), now)).toEqual({ text: "in 42 min", soon: true, urgent: false, over: false });
  expect(expiry(at(70), now)).toEqual({ text: "in 2 min", soon: true, urgent: true, over: false });
  expect(expiry(at(0), now)).toMatchObject({ over: true, text: "now" });
});
