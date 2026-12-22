export function grade(score) {
  if (score < 0 || score > 100) throw new RangeError('out of range');
  if (score >= 90) return 'A';
  if (score >= 75) return 'B';
  if (score >= 50) return 'C';
  return 'F';
}
