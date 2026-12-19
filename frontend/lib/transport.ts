/** The one place that differs between the website and the desktop app. In the app the shell holds
 *  the token and makes every request, so the page asks it instead of the network. */
type Shell = {
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
  Channel: new <T>() => { onmessage: (message: T) => void };
};

const shell = () => (typeof window === "undefined" ? undefined : (window as { __TAURI__?: { core: Shell } }).__TAURI__?.core);

export const inApp = () => shell() !== undefined;

/** A command of the app. Only call it when `inApp()`. */
export const command = <T = void>(name: string, args?: Record<string, unknown>) => shell()!.invoke<T>(name, args);

type Outgoing = { method: string; headers: Record<string, string>; body?: string };

export async function send(path: string, init: Outgoing): Promise<Response> {
  if (!inApp()) return fetch(path, init);
  const answer = await command<{ status: number; body: unknown; retry_after: string | null }>("api", {
    method: init.method,
    path,
    body: init.body === undefined ? null : JSON.parse(init.body),
    key: init.headers["idempotency-key"] ?? null,
  });
  const empty = answer.status === 204 || answer.status === 304;
  return new Response(empty ? null : JSON.stringify(answer.body), {
    status: answer.status,
    headers: answer.retry_after ? { "retry-after": answer.retry_after } : {},
  });
}

type Message = { kind: "open" | "event" | "error"; event: string; id: string; data: string };
let follows = 0;

/** As much of `EventSource` as following a task uses. It never reconnects by itself. */
export function openStream(path: string) {
  if (!inApp()) return new EventSource(path);
  const core = shell()!;
  const listeners = new Map<string, (event: MessageEvent) => void>();
  const channel = new core.Channel<Message>();
  // Time, so that a reloaded page never reuses the number of an earlier follow.
  const id = (Date.now() + ++follows) % 2 ** 32;
  let closed = false;
  const source = {
    onopen: undefined as undefined | (() => void),
    onerror: undefined as undefined | (() => void),
    addEventListener: (name: string, listener: (event: MessageEvent) => void) => void listeners.set(name, listener),
    close() {
      if (closed) return;
      closed = true;
      void core.invoke("unfollow", { id });
    },
  };
  channel.onmessage = ({ kind, event, id: lastEventId, data }) => {
    if (closed) return;
    if (kind === "open") source.onopen?.();
    else if (kind === "error") source.onerror?.();
    else listeners.get(event)?.({ data, lastEventId } as MessageEvent);
  };
  void core.invoke("follow", { id, path, channel }).catch(() => source.onerror?.());
  return source;
}
