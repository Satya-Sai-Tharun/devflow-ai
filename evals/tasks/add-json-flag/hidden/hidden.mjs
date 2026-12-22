import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';

test('hidden', () => {
  const run = (...args) => execFileSync('node', ['list.mjs', ...args], { encoding: 'utf8' });
  assert.deepEqual(JSON.parse(run('--json')), ['apple', 'pear', 'plum']);
  assert.equal(run().replaceAll('\r', ''), 'apple\npear\nplum\n');
  assert.match(readFileSync('README.md', 'utf8'), /--json/);
});
