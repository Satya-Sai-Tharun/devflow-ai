/** The page's half of the desktop sign-in: only the port of the way back can be chosen. */
export type Request = { port: number; challenge: string; state: string };

const HEX = /^[0-9a-f]{64}$/;

export function readRequest(search: string): Request | null {
  const query = new URLSearchParams(search);
  const [port, challenge, state] = ["port", "challenge", "state"].map((name) => query.get(name) ?? "");
  const number = /^\d{4,5}$/.test(port) ? Number(port) : 0;
  return number >= 1024 && number <= 65535 && HEX.test(challenge) && HEX.test(state) ? { port: number, challenge, state } : null;
}

export const callbackUrl = ({ port, state }: Request, code: string) =>
  `http://127.0.0.1:${port}/callback?${new URLSearchParams({ code, state })}`;
