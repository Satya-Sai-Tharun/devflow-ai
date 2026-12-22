import test from 'node:test';
import assert from 'node:assert/strict';
import { format } from './registry.mjs';
import * as slug from './formats/slug.mjs';

test('hidden', () => {
  assert.equal(slug.name, 'slug');
  assert.equal(format('slug', 'Hello  Big World'), 'hello-big-world');
  assert.equal(format('tilde', 'a'), 'tilde:a');
});
