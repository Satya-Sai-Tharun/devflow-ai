export { year, isLeap } from './dates.mjs';

export function clamp(n, low, high) {
  return Math.min(high, Math.max(low, n));
}
