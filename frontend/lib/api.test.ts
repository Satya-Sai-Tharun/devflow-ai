import { afterEach, expect, test, vi } from "vitest";
import { api, ApiFailure } from "./api";

const assign = vi.fn();
function answer(status: number, body: string, headers: Record<string, string> = {}) {
  vi.stubGlobal("window", { location: { pathname: "/task/", search: "?id=a", assign } });
  const fetch = vi.fn(async () => new Response(status === 204 ? null : body, { status, headers }));
  vi.stubGlobal("fetch", fetch);
  return fetch;
}
afterEach(() => {
  vi.unstubAllGlobals();
  assign.mockClear();
});

const failure = (call: Promise<unknown>) => call.then(() => expect.fail("resolved"), (error: ApiFailure) => error);

test("sends JSON and returns the body", async () => {
  const fetch = answer(200, '{"a":1}');
  expect(await api("/api/v1/x", { method: "POST", body: { b: 2 }, headers: { "idempotency-key": "k" } })).toEqual({ a: 1 });
  expect(fetch).toHaveBeenCalledWith("/api/v1/x", {
    method: "POST",
    headers: { "content-type": "application/json", "idempotency-key": "k" },
    body: '{"b":2}',
  });
});

test("reads the error envelope and Retry-After", async () => {
  const meta = { current_state: "failed" };
  answer(429, JSON.stringify({ error: { code: "rate_limited", message: "Slow.", request_id: "r1", meta } }), { "retry-after": "60" });
  const error = await failure(api("/api/v1/x"));
  expect([error.status, error.code, error.message, error.requestId, error.retryAfter, error.currentState]).toEqual([429, "rate_limited", "Slow.", "r1", 60, "failed"]);
});

test("a body that is not the envelope, and no network, are readable errors", async () => {
  answer(502, "<html>Bad gateway</html>");
  expect((await failure(api("/api/v1/x"))).message).toBe("The server answered with HTTP 502.");
  answer(200, "<html>");
  expect((await failure(api("/api/v1/x"))).code).toBe("unexpected");
  vi.stubGlobal("fetch", vi.fn(async () => Promise.reject(new TypeError("down"))));
  expect((await failure(api("/api/v1/x"))).code).toBe("network");
});

test("a 401 goes to sign-in and comes back here, except on sign-in itself", async () => {
  answer(401, "{}");
  await failure(api("/api/v1/x"));
  expect(assign).toHaveBeenCalledWith("/sign-in/?next=%2Ftask%2F%3Fid%3Da");
  assign.mockClear();
  answer(401, "{}");
  await failure(api("/api/v1/session", { method: "POST", body: {} }));
  expect(assign).not.toHaveBeenCalled();
});

test("204 has no body", async () => {
  answer(204, "");
  expect(await api("/api/v1/session", { method: "DELETE" })).toBeUndefined();
});
