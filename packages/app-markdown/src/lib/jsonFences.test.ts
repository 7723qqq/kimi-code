import { describe, expect, it } from 'vitest';

import { fenceBareJsonBlocks } from './jsonFences';

const report = [
  'Here is my report.',
  '',
  '{',
  '  "verdict": "reject",',
  '  "summary": "`session_rating.rs:118-130` ok",',
  '  "findings": [',
  '    { "id": "F4", "quote": "a \\"b\\" c" }',
  '  ]',
  '}',
  '',
].join('\n');

describe('fenceBareJsonBlocks', () => {
  it('wraps a bare multi-line JSON block after prose in a json fence', () => {
    expect(fenceBareJsonBlocks(report)).toBe(
      [
        'Here is my report.',
        '',
        '```json',
        '{',
        '  "verdict": "reject",',
        '  "summary": "`session_rating.rs:118-130` ok",',
        '  "findings": [',
        '    { "id": "F4", "quote": "a \\"b\\" c" }',
        '  ]',
        '}',
        '```',
        '',
      ].join('\n'),
    );
  });

  it('wraps a bare top-level array and keeps surrounding prose', () => {
    const input = 'Before\n\n[\n  1,\n  2\n]\n\nAfter';
    expect(fenceBareJsonBlocks(input)).toBe('Before\n\n```json\n[\n  1,\n  2\n]\n```\n\nAfter');
  });

  it('leaves fenced code blocks, inline JSON and invalid JSON untouched', () => {
    const fenced = '```json\n{\n  "a": 1\n}\n```';
    expect(fenceBareJsonBlocks(fenced)).toBe(fenced);
    expect(fenceBareJsonBlocks('The value {"a": 1} stays inline.')).toBe(
      'The value {"a": 1} stays inline.',
    );
    expect(fenceBareJsonBlocks('Not json:\n{\n  a: 1\n}\n')).toBe('Not json:\n{\n  a: 1\n}\n');
    expect(fenceBareJsonBlocks('{ "a": 1 } trailing prose\n')).toBe('{ "a": 1 } trailing prose\n');
  });

  it('does not fence JSON inside an unclosed or tilde fence', () => {
    const unclosed = '```\n{\n  "a": 1\n}\n';
    expect(fenceBareJsonBlocks(unclosed)).toBe(unclosed);
    const tilde = '~~~\n{\n  "a": 1\n}\n~~~';
    expect(fenceBareJsonBlocks(tilde)).toBe(tilde);
  });

  it('uses a longer fence when the JSON contains backtick runs', () => {
    const input = '{\n  "text": "```code```"\n}\n';
    const expected = '````json\n{\n  "text": "```code```"\n}\n````\n';
    expect(fenceBareJsonBlocks(input)).toBe(expected);
  });

  it('handles CRLF input and multiple bare JSON blocks', () => {
    const input = 'A\r\n{\r\n  "a": 1\r\n}\r\nB\r\n[\r\n  2\r\n]\r\n';
    expect(fenceBareJsonBlocks(input)).toBe(
      'A\r\n```json\n{\r\n  "a": 1\r\n}\n```\r\nB\r\n```json\n[\r\n  2\r\n]\n```\r\n',
    );
  });

  it('leaves markdown link definitions and links alone', () => {
    const input = '[ref]: https://example.test\n[text](https://example.test)';
    expect(fenceBareJsonBlocks(input)).toBe(input);
  });

  it('fences an unfinished JSON block while it is still streaming', () => {
    const partial = 'Here is my report.\n\n{\n  "verdict": "rej';
    expect(fenceBareJsonBlocks(partial)).toBe(
      'Here is my report.\n\n```json\n{\n  "verdict": "rej\n```',
    );
    const partialWithNewline = '[\n  {"id": "F1",\n';
    expect(fenceBareJsonBlocks(partialWithNewline)).toBe('```json\n[\n  {"id": "F1",\n```\n');
  });

  it('does not fence unfinished braces that do not look like JSON', () => {
    expect(fenceBareJsonBlocks('{\n  some: value\n')).toBe('{\n  some: value\n');
    expect(fenceBareJsonBlocks('{\n  foo bar\n')).toBe('{\n  foo bar\n');
    expect(fenceBareJsonBlocks('{\n')).toBe('{\n');
    expect(fenceBareJsonBlocks('{\n  "a": 1\n\nSome unrelated paragraph\n')).toBe(
      '{\n  "a": 1\n\nSome unrelated paragraph\n',
    );
  });

  it('unfences a completed block that turns out not to be valid JSON', () => {
    const invalid = '{\n  "a": 1,\n}\n';
    expect(fenceBareJsonBlocks(invalid)).toBe(invalid);
  });

  it('fences a standalone single-line JSON value', () => {
    expect(fenceBareJsonBlocks('Result:\n{"ok":true,"note":"a_b"}\n')).toBe(
      'Result:\n```json\n{"ok":true,"note":"a_b"}\n```\n',
    );
    expect(fenceBareJsonBlocks('[1, 2, 3]')).toBe('```json\n[1, 2, 3]\n```');
  });
});
