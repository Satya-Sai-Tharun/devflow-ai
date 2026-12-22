import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';

test('hidden', () => {
  assert.match(execFileSync('node', ['list.mjs'], { encoding: 'utf8' }), /apple/);
});
