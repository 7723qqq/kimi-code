// @vitest-environment jsdom
import { afterEach, describe, expect, it } from 'vitest';
import { createComposerEditor } from '../../src/runtime/createEditor';
import type { ComposerEditorApi } from '../../src/runtime/contracts';

const editors: ComposerEditorApi[] = [];

function mountEditor(initialText: string): ComposerEditorApi {
  const host = document.createElement('div');
  document.body.append(host);
  const editor = createComposerEditor(host, {
    initialText,
    onChange: () => {},
    handleKeyDown: () => false,
  });
  editors.push(editor);
  return editor;
}

function posAt(positions: number[], index: number): number {
  const pos = positions[index];
  if (pos === undefined) throw new Error(`missing mention position at ${index}`);
  return pos;
}

afterEach(() => {
  for (const editor of editors.splice(0)) editor.destroy();
  document.body.replaceChildren();
});

describe('composer mention chips', () => {
  it('lists inserted mentions in document order', () => {
    const editor = mountEditor('see ');
    editor.insertMention({ kind: 'file', name: 'a.ts', path: 'src/a.ts' }, { start: 4, end: 4 });

    expect(editor.getMentions()).toEqual([
      { pos: 5, kind: 'file', name: 'a.ts', path: 'src/a.ts' },
    ]);
  });

  it('removes the mention at a position and keeps the others', () => {
    const editor = mountEditor('[a.ts](src/a.ts) and [review](kimi-code://skill/review)');
    const positions = editor.getMentions().map((mention) => mention.pos);

    expect(editor.getMentions().map((mention) => mention.name)).toEqual(['a.ts', 'review']);
    expect(editor.removeMention(posAt(positions, 0))).toBe(true);
    expect(editor.getMentions().map((mention) => mention.name)).toEqual(['review']);
  });

  it('ignores positions that do not hold a mention node', () => {
    const editor = mountEditor('plain text');

    expect(editor.removeMention(1)).toBe(false);
    expect(editor.getMentions()).toEqual([]);
  });
});
