import test from 'node:test';
import assert from 'node:assert/strict';
import { total } from './cart.mjs';

test('hidden', () => {
  assert.equal(total([]), 0);
  assert.equal(total([{ price: 5, quantity: 3 }, { price: 2, quantity: 2 }]), 19);
  assert.equal(total([{ price: 5, quantity: 0 }]), 0);
});
