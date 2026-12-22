export function year(date) {
  return date.getUTCFullYear();
}

export function isLeap(y) {
  return (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0;
}
