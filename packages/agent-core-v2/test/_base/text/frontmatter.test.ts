import { describe, expect, it } from 'bun:test';

import { FrontmatterError, parseFrontmatter } from '#/_base/text/frontmatter';

describe('parseFrontmatter', () => {
  it('parses yaml frontmatter and body', () => {
    const { data, body } = parseFrontmatter('---\nname: foo\n---\nbody text');
    expect(data).toEqual({ name: 'foo' });
    expect(body).toBe('body text');
  });

  it('returns null data when there is no frontmatter', () => {
    const { data, body } = parseFrontmatter('just body');
    expect(data).toBeNull();
    expect(body).toBe('just body');
  });

  it('throws when the closing fence is missing', () => {
    expect(() => parseFrontmatter('---\nname: foo')).toThrow(FrontmatterError);
  });

  it('parses frontmatter without Bun.YAML', () => {
    const original = Bun.YAML;
    Reflect.set(Bun, 'YAML', undefined);
    try {
      const { data, body } = parseFrontmatter('---\nname: foo\n---\nbody text');
      expect(data).toEqual({ name: 'foo' });
      expect(body).toBe('body text');
    } finally {
      Reflect.set(Bun, 'YAML', original);
    }
  });
});
