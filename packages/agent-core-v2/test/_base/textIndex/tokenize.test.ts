import { describe, expect, it } from 'bun:test';

import { MAX_TERM_BYTES, normalizeLiteral, tokenize } from '#/_base/textIndex/tokenize';

describe('tokenize', () => {
  it('lowercases and folds NFKC latin/digits', () => {
    expect(tokenize('Ｐｎｐｍ 123')).toEqual(['pnpm', '123']);
    expect(normalizeLiteral('Ｈｅｌｌｏ')).toBe('hello');
  });

  it('emits CJK unigrams and bigrams', () => {
    expect(tokenize('记忆存储')).toEqual(['记', '记忆', '忆', '忆存', '存', '存储', '储']);
  });

  it('drops pathological overlong latin tokens', () => {
    const huge = 'a'.repeat(MAX_TERM_BYTES + 1);
    expect(tokenize(`${huge} ok`)).toEqual(['ok']);
  });
});
