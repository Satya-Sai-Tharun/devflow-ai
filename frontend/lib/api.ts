/** The one way the app talks to the API: on its own origin with the session cookie, or in the
 *  desktop app through the shell. */
import { send } from "./transport";

export class ApiFailure extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    readonly requestId?: string,
    readonly retryAfter?: number,
    readonly currentState?: string,
  ) {
    super(message);
  }
}

type Options = { method?: string; body?: unknown; headers?: Record<string, string>; redirectOn401?: boolean };

export async function api<T = undefined>(path: string, { method = "GET", body, headers = {}, redirectOn401 = true }: Options = {}): Promise<T> {
  let response: Response;
  try {
    response = await send(path, {
      method,
      headers: body === undefined ? headers : { "content-type": "application/json", ...headers },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ApiFailure(0, "network", "Can't reach the server. Check your connection.");
  }
  if (response.status === 204) return undefined as T;

  const data = await response.json().catch(() => undefined);
  if (response.ok && data !== undefined) return data as T;

  if (response.status === 401 && path !== "/api/v1/session" && redirectOn401) {
    const here = window.location.pathname + window.location.search;
    // A full load on purpose: nothing held in memory survives the end of a session.
    // eslint-disable-next-line @next/next/no-location-assign-relative-destination
    window.location.assign(`/sign-in/?next=${encodeURIComponent(here)}`);
  }
  const error = data?.error;
  throw new ApiFailure(
    response.status,
    error?.code ?? "unexpected",
    error?.message ?? `The server answered with HTTP ${response.status}.`,
    error?.request_id,
    Number(response.headers.get("retry-after")) || undefined,
    error?.meta?.current_state,
  );
}

export const asFailure = (error: unknown): ApiFailure =>
  error instanceof ApiFailure ? error : new ApiFailure(0, "unexpected", "Something went wrong.");
