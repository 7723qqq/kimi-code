import { describe, expect, it } from 'bun:test';

import { readUtf8Lines, type TextDecodeErrors } from '#/_base/execEnv/decodeText';

function chunked(parts: readonly Uint8Array[]): AsyncIterable<Uint8Array> {
  let index = 0;
  const iterator: AsyncIterator<Uint8Array> = {
    next(): Promise<IteratorResult<Uint8Array>> {
      const part = parts[index];
      index += 1;
      return Promise.resolve(part === undefined ? { done: true, value: undefined } : { done: false, value: part });
    },
  };
  return { [Symbol.asyncIterator]: () => iterator };
}

async function linesOf(
  parts: readonly Uint8Array[],
  errors: TextDecodeErrors = 'strict',
): Promise<string[]> {
  const lines: string[] = [];
  for await (const line of readUtf8Lines(chunked(parts), errors)) lines.push(line);
  return lines;
}

describe('readUtf8Lines', () => {
  it('splits lines across chunks without losing split multibyte characters', async () => {
    const bytes = Buffer.from('a😀b\nc\nd', 'utf8');

    expect(
      await linesOf([
        bytes.subarray(0, 1),
        bytes.subarray(1, 3),
        bytes.subarray(3, 4),
        bytes.subarray(4, 6),
        bytes.subarray(6),
      ]),
    ).toEqual(['a😀b\n', 'c\n', 'd']);
  });

  it('strips a byte order mark only at the start of the stream', async () => {
    const bytes = Buffer.from('\uFEFFfirst\n\uFEFFsecond\n', 'utf8');

    expect(await linesOf([bytes.subarray(0, 1), bytes.subarray(1, 2), bytes.subarray(2)])).toEqual([
      'first\n',
      '\uFEFFsecond\n',
    ]);
  });

  it('handles empty input, trailing newlines, and CRLF terminators', async () => {
    expect(await linesOf([])).toEqual([]);
    expect(await linesOf([Buffer.from('a\r\nb\r\n')])).toEqual(['a\r\n', 'b\r\n']);
    expect(await linesOf([Buffer.from('a\n\n')])).toEqual(['a\n', '\n']);
  });

  it('applies strict, replace, and ignore decoding to invalid UTF-8', async () => {
    const invalid = Buffer.from([0x61, 0xff, 0x0a]);

    await expect(linesOf([invalid], 'strict')).rejects.toThrow();
    expect(await linesOf([invalid], 'replace')).toEqual(['a\uFFFD\n']);
    expect(await linesOf([invalid], 'ignore')).toEqual(['a\n']);
  });
});
