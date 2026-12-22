// What is typed in the settings, and what it becomes.
import type { Provider } from "../../lib/engine-types";

/** `null` for nothing typed, `undefined` for what is not a sum. */
export function microusd(text: string): number | null | undefined {
  if (!text.trim()) return null;
  const value = Number(text);
  return value > 0 && value < 1_000_000 ? Math.round(value * 1_000_000) : undefined;
}

export const dollars = (value: number) => (value / 1_000_000).toFixed(2);

const origin = (url: string) => (URL.canParse(url) ? new URL(url).origin : url);

/** A key is stored for one server, so another server needs it typed again. */
export function keyNeeded(provider: Pick<Provider, "base_url" | "needs_key">, url: string, key: string): boolean {
  return provider.needs_key && !key && origin(url) !== origin(provider.base_url);
}
