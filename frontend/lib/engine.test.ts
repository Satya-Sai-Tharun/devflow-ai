import { afterEach, describe, expect, it, vi } from "vitest";
import { call, EngineError, follow, useShell, type Followed } from "./engine";
import { fakeShell } from "./fake-shell";

const stored = (seq: number) => ({
  seq,
  at: 0,
  actor: "agent" as const,
  kind: "agent_text" as const,
  data: { text: `line ${seq}` },
});
const delta = (text: string) => ({ kind: "text_delta" as const, data: { text } });

afterEach(() => vi.useRealTimers());

describe("call", () => {
  it("throws the engine's code", async () => {
    useShell(
      fakeShell({
        get_task: () => {
          throw { code: "not_found", message: "No such task.", detail: null };
        },
      }).shell,
    );
    const error = await call("get_task", { task_id: "no" }).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(EngineError);
    expect((error as EngineError).code).toBe("not_found");
  });
});

describe("follow", () => {
  it("a_missing_number_reloads_the_task", async () => {
    const view = { task: { id: "t" } };
    const fake = fakeShell({ get_task: () => view });
    useShell(fake.shell);
    const seen: Followed[] = [];

    const stop = follow("t", 0, (event) => seen.push(event));
    await vi.waitFor(() => expect(fake.follows).toHaveLength(1));
    fake.follows[0].send(stored(1));
    fake.follows[0].send(stored(3));
    await vi.waitFor(() => expect(fake.follows).toHaveLength(2));

    // The first follow is ended, and the task is followed again from the start.
    expect(fake.asked.map(([name]) => name)).toEqual([
      "follow_task",
      "unfollow_task",
      "get_task",
      "follow_task",
    ]);
    expect(fake.follows[1].input).toEqual({ task_id: "t", after_seq: 0 });
    expect(seen).toEqual([stored(1), { kind: "reload", data: view }]);
    stop();
  });

  it("text_pieces_are_joined_per_frame", async () => {
    vi.useFakeTimers();
    const fake = fakeShell({});
    useShell(fake.shell);
    const seen: Followed[] = [];

    const stop = follow("t", 0, (event) => seen.push(event));
    await vi.advanceTimersByTimeAsync(0);
    for (const piece of ["a", "b", "c"]) fake.follows[0].send(delta(piece));
    expect(seen).toEqual([]);
    await vi.advanceTimersByTimeAsync(20);
    expect(seen).toEqual([delta("abc")]);

    // A stored event comes after the pieces that came before it.
    fake.follows[0].send(delta("d"));
    fake.follows[0].send(stored(1));
    expect(seen).toEqual([delta("abc"), delta("d"), stored(1)]);
    stop();
    await vi.advanceTimersByTimeAsync(0);
    expect(fake.asked.at(-1)?.[0]).toBe("unfollow_task");
  });
});
