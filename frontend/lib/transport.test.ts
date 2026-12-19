import { afterEach, describe, expect, it, vi } from "vitest";
import { inApp, openStream, send } from "./transport";

type Listener = (message: unknown) => void;

function app(invoke: (command: string, args: Record<string, unknown>) => Promise<unknown>) {
  class Channel {
    onmessage: Listener = () => {};
  }
  vi.stubGlobal("window", { __TAURI__: { core: { invoke: vi.fn(invoke), Channel } } });
}

afterEach(() => vi.unstubAllGlobals());

describe("in the browser", () => {
  it("is fetch", async () => {
    const fetch = vi.fn(async () => new Response("{}"));
    vi.stubGlobal("fetch", fetch);
    expect(inApp()).toBe(false);
    await send("/api/v1/tasks", { method: "GET", headers: {} });
    expect(fetch).toHaveBeenCalledWith("/api/v1/tasks", { method: "GET", headers: {} });
  });
});

describe("in the app", () => {
  it("asks the shell, and passes only the idempotency key", async () => {
    const asked: unknown[] = [];
    app(async (command, args) => {
      asked.push([command, args]);
      return { status: 429, body: { error: { code: "busy" } }, retry_after: "7" };
    });
    const response = await send("/api/v1/tasks", { method: "POST", headers: { "content-type": "application/json", "idempotency-key": "k" }, body: '{"prompt":"p"}' });
    expect(asked).toEqual([["api", { method: "POST", path: "/api/v1/tasks", body: { prompt: "p" }, key: "k" }]]);
    expect([response.status, response.headers.get("retry-after"), await response.json()]).toEqual([429, "7", { error: { code: "busy" } }]);
  });

  it("makes an empty answer of a 204", async () => {
    app(async () => ({ status: 204, body: null, retry_after: null }));
    expect((await send("/api/v1/tokens/t", { method: "DELETE", headers: {} })).status).toBe(204);
  });

  it("turns the shell's messages into an event source", async () => {
    let channel: { onmessage: Listener } | undefined;
    const commands: string[] = [];
    app(async (command, args) => {
      commands.push(command);
      channel ??= args.channel as { onmessage: Listener };
    });
    const source = openStream("/api/v1/tasks/task_1/events");
    const seen: unknown[] = [];
    source.onopen = () => seen.push("open");
    source.onerror = () => seen.push("error");
    source.addEventListener("task.completed", (event) => seen.push([event.data, event.lastEventId]));
    channel!.onmessage({ kind: "open", event: "", id: "", data: "" });
    channel!.onmessage({ kind: "event", event: "task.completed", id: "4", data: "{}" });
    channel!.onmessage({ kind: "error", event: "", id: "", data: "" });
    source.close();
    channel!.onmessage({ kind: "event", event: "task.completed", id: "5", data: "{}" });
    expect(seen).toEqual(["open", ["{}", "4"], "error"]);
    expect(commands).toEqual(["follow", "unfollow"]);
  });
});
