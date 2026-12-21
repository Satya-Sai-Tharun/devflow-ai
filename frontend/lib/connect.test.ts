import { describe, expect, it } from "vitest";
import { callbackUrl, readRequest } from "./connect";

const hex = "a".repeat(64);
const query = (over: Record<string, string> = {}) => `?${new URLSearchParams({ port: "50123", challenge: hex, state: hex, ...over })}`;

describe("readRequest", () => {
  it("reads a request made by the app", () => {
    expect(readRequest(query())).toEqual({ port: 50123, challenge: hex, state: hex });
  });

  it.each([
    "",
    query({ port: "80" }),
    query({ port: "70000" }),
    query({ port: "50123@evil.example" }),
    query({ port: "5e4" }),
    query({ challenge: "abc" }),
    query({ state: "x&code=1" }),
  ])("refuses %s", (bad) => {
    expect(readRequest(bad)).toBeNull();
  });
});

describe("callbackUrl", () => {
  it("can only point at this computer", () => {
    const url = new URL(callbackUrl({ port: 50123, challenge: hex, state: hex }, "c0de"));
    expect(url.origin).toBe("http://127.0.0.1:50123");
    expect(url.pathname).toBe("/callback");
    expect(Object.fromEntries(url.searchParams)).toEqual({ code: "c0de", state: hex });
  });
});
