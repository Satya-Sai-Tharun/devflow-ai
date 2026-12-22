import test from 'node:test';
import assert from 'node:assert/strict';
import { total } from './cart.mjs';

test('hidden', () => {
  assert.equal(total([{ price: 5, quantity: 1 }]), 5);
});
