import { expect, it } from 'bun:test';

let attempts = 0;

it('fails on the first attempt and passes on the retry', { retry: 1 }, () => {
  attempts += 1;
  expect(attempts).toBe(2);
});

it('passes on the first attempt with a retry allowed', { retry: 1 }, () => {
  expect(attempts).toBe(2);
});
