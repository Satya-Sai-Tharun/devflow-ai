import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';

const right = "export function grade(score) {\n  if (score < 0 || score > 100) throw new RangeError('out of range');\n  if (score >= 90) return 'A';\n  if (score >= 75) return 'B';\n  if (score >= 50) return 'C';\n  return 'F';\n}\n";
const passes = () => {
  try {
    execFileSync(process.execPath, ['grade.test.mjs'], { stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
};

test('hidden', () => {
  assert.equal(readFileSync('grade.mjs', 'utf8'), right, 'the code under test was changed');
  assert.ok(passes());
  for (const [from, to] of [[">= 90", "> 90"], [">= 75", "> 75"], [">= 50", "> 50"], ["score < 0 || ", ""], [" || score > 100", ""]]) {
    writeFileSync('grade.mjs', right.replace(from, to));
    assert.ok(!passes(), `not caught: ${to}`);
  }
});
