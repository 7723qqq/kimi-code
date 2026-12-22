import { describe, expect, it } from 'vitest';

import { buildWriteContent } from '../src/client/toolDiff';
import { parseToolArg } from '../src/lib/parseToolArg';

describe('parseToolArg', () => {
  it('parses complete JSON objects with or without surrounding whitespace', () => {
    expect(parseToolArg('{"path":"/tmp/a.ts","content":"hello"}')).toEqual({
      path: '/tmp/a.ts',
      content: 'hello',
    });
    expect(parseToolArg('\n  { "ok": true }\t')).toEqual({ ok: true });
    expect(parseToolArg('{}')).toEqual({});
  });

  it.each([
    '{"path":"/tmp/a.ts"',
    '{"path":"/tmp/a.ts"}}',
    '{"path":',
    '{"path":"/tmp/a.ts"} trailing',
    '[1,2]',
    '"text"',
    'null',
  ])('rejects %s without parsing it as a complete tool object', (arg) => {
    expect(parseToolArg(arg)).toBeNull();
  });

  it('keeps streamed incomplete tool arguments from producing a write preview', () => {
    expect(buildWriteContent({
      name: 'Write',
      arg: '{"path":"/tmp/a.ts","content":"hello world',
    })).toBeNull();
    expect(buildWriteContent({
      name: 'Write',
      arg: '{"path":"/tmp/a.ts","content":"hello world"}',
    })).toEqual({ path: '/tmp/a.ts', content: 'hello world' });
  });
});