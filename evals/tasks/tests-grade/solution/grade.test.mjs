import test from 'node:test';
import assert from 'node:assert/strict';
import { grade } from './grade.mjs';

test('hidden', () => {
  for (const [score, want] of [[100, 'A'], [90, 'A'], [89, 'B'], [75, 'B'], [74, 'C'], [50, 'C'], [49, 'F'], [0, 'F']]) {
    assert.equal(grade(score), want);
  }
  assert.throws(() => grade(-1), RangeError);
  assert.throws(() => grade(101), RangeError);
});
