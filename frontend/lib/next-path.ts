/** Where to go after signing in: a path on this site, or home. */
export function safeNext(value: string | null): string {
  // A browser drops tabs and newlines from URLs, which would turn "/\t/host" into "//host".
  const local = value && /^\/(?![/\\])/.test(value) && !/[\u0000-\u001f]/.test(value);
  return local ? value : "/";
}
