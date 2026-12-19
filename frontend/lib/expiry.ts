export function expiry(at: string, now: number) {
  const seconds = Math.floor((Date.parse(at) - now) / 1000);
  const minutes = Math.ceil(seconds / 60);
  const over = seconds <= 0;
  const text = over ? "now" : minutes < 60 ? `in ${minutes} min` : `in ${Math.floor(minutes / 60)} h`;
  return { text, soon: minutes < 60, urgent: minutes < 5, over };
}
