import test from 'node:test';
import assert from 'node:assert/strict';
import { clamp } from './utils.mjs';

test('hidden', () => {
  assert.equal(clamp(9, 0, 5), 5);
});
