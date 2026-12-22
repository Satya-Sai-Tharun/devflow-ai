import test from 'node:test';
import assert from 'node:assert/strict';
import { format } from './registry.mjs';

test('hidden', () => {
  assert.equal(format('upper', 'a'), 'upper:a');
});
