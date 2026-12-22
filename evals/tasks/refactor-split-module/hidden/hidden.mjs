import test from 'node:test';
import assert from 'node:assert/strict';
import * as utils from './utils.mjs';
import * as dates from './dates.mjs';
import { readFileSync } from 'node:fs';

test('hidden', () => {
  assert.equal(dates.isLeap(2000), true);
  assert.equal(utils.isLeap, dates.isLeap);
  assert.equal(utils.year, dates.year);
  assert.equal(utils.clamp(-1, 0, 5), 0);
  assert.doesNotMatch(readFileSync('utils.mjs', 'utf8'), /getUTCFullYear/);
});
