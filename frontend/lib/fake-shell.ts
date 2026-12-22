// A shell for tests: it answers commands from `handlers` and keeps what was asked.
import type { Shell } from "./engine";

export type FakeFollow = { input: unknown; send: (event: unknown) => void };

export function fakeShell(handlers: Record<string, (input: unknown) => unknown>) {
  const asked: [string, unknown][] = [];
  const follows: FakeFollow[] = [];
  const shell: Shell = {
    async invoke(name, input, channel) {
      asked.push([name, input]);
      if (name === "follow_task" && channel) {
        follows.push({ input, send: channel });
        return follows.length;
      }
      return handlers[name]?.(input) ?? null;
    },
  };
  return { shell, asked, follows };
}
