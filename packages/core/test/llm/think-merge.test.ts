import { describe, expect, it } from 'bun:test';

import { createMessageAccumulator, mergeInPlace } from '#/llm/message';

describe('think part merging', () => {
  it('keeps redacted thinking separate from adjacent unsigned thinking in stream order', () => {
    const accumulator = createMessageAccumulator();
    accumulator.push({ type: 'think', think: 'before', blockIndex: 0 });
    accumulator.push({ type: 'think', think: '', encrypted: 'blob-1', redacted: true, blockIndex: 1 });
    accumulator.push({ type: 'think', think: 'after', blockIndex: 2 });
    const message = accumulator.finish();
    expect(message.content).toEqual([
      { type: 'think', think: 'before', blockIndex: 0 },
      { type: 'think', think: '', encrypted: 'blob-1', redacted: true, blockIndex: 1 },
      { type: 'think', think: 'after', blockIndex: 2 },
    ]);
  });

  it('refuses in-place merges across redacted flag boundaries', () => {
    const plain = { type: 'think' as const, think: 'ordinary' };
    expect(mergeInPlace(plain, { type: 'think', think: '', encrypted: 'blob', redacted: true })).toBe(false);
    expect(plain).toEqual({ type: 'think', think: 'ordinary' });
  });
});
