import { expect, test } from 'bun:test';

import { nextListOrder, orderEntries, parseListOrder } from './list-order';

// Server order is by name; dates are deliberately not in that order, and one
// pair ties so stability is observable.
const entries = [
  { name: 'a', modified_at: '2026-03-01T08:00:00Z' },
  { name: 'b' },
  { name: 'c', modified_at: '2025-05-05T00:00:00Z' },
  { name: 'd', modified_at: '2026-12-01T00:00:00Z' },
  { name: 'e', modified_at: '2025-05-05T00:00:00Z' },
];
const names = (list: { name: string }[]) => list.map((entry) => entry.name);

test('name order is the server order, untouched', () => {
  expect(names(orderEntries(entries, 'name'))).toEqual(['a', 'b', 'c', 'd', 'e']);
});

test('newest first, undated last, ties in server order', () => {
  expect(names(orderEntries(entries, 'date-desc'))).toEqual(['d', 'a', 'c', 'e', 'b']);
});

test('oldest first still puts undated last', () => {
  expect(names(orderEntries(entries, 'date-asc'))).toEqual(['c', 'e', 'a', 'd', 'b']);
});

test('ordering does not mutate the response it was given', () => {
  orderEntries(entries, 'date-desc');
  expect(names(entries)).toEqual(['a', 'b', 'c', 'd', 'e']);
});

test('the toggle cycles name → newest → oldest → name', () => {
  expect(nextListOrder('name')).toBe('date-desc');
  expect(nextListOrder('date-desc')).toBe('date-asc');
  expect(nextListOrder('date-asc')).toBe('name');
});

test('an unknown stored order falls back to name', () => {
  expect(parseListOrder(null)).toBe('name');
  expect(parseListOrder('date-desc')).toBe('date-desc');
  expect(parseListOrder('by-size')).toBe('name');
});
