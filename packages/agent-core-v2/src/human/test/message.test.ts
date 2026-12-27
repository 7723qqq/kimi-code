import { describe, expect, it } from 'bun:test';

import { fromCoreMessage, fromCorePart, mergeInPlace, toCoreMessage, toCorePart } from '../message';

describe('core message conversion', () => {
  it('preserves MIME parameters on media data URLs', () => {
    const url = 'data:video/mp4;codecs=avc1;base64,AQID';
    const core = toCorePart({ type: 'video_url', videoUrl: { url } });
    const legacy = fromCorePart(core);
    if (legacy.type !== 'video_url') throw new Error('expected a video part');
    expect(legacy.videoUrl.url).toBe(url);
  });

  it('preserves media metadata across core and legacy conversion', () => {
    const part = {
      type: 'video_url' as const,
      videoUrl: { url: 'ms://file-1', id: 'file-1' },
      media: { durationSeconds: 300, width: 320, height: 240 },
    };
    expect(toCorePart(part)).toEqual(part);
    expect(fromCorePart(part)).toEqual(part);
  });

  it('round-trips passthrough fields on content parts and tool calls separately from extras', () => {
    const key = 'https://relay.example.com/v1#gemini-3-pro';
    const message = {
      role: 'assistant' as const,
      content: [{
        type: 'text' as const,
        text: '',
        passthrough: { [key]: { extra_content: { google: { thought_signature: 'sig-part' } } } },
      }],
      toolCalls: [{
        type: 'function' as const,
        id: 'call_1',
        name: 'weather',
        arguments: '{}',
        extras: { thought_signature_b64: 'legacy-extras' },
        passthrough: { [key]: { extra_content: { google: { thought_signature: 'sig-tool' } } } },
      }],
    };

    expect(toCoreMessage(message)).toEqual(message);
    expect(fromCoreMessage(message)).toEqual(message);
  });

  it('round-trips redacted thinking and refuses to merge it with ordinary thinking', () => {
    const redacted = { type: 'think' as const, think: '', encrypted: 'blob-1', redacted: true as const };
    expect(toCorePart(redacted)).toEqual(redacted);
    expect(fromCorePart(redacted)).toEqual(redacted);
    const target = { ...redacted };
    expect(mergeInPlace(target, { type: 'think', think: '', encrypted: 'blob-2' })).toBe(false);
    expect(target).toEqual(redacted);
    const plain = { type: 'think' as const, think: 'ordinary' };
    expect(mergeInPlace(plain, redacted)).toBe(false);
    expect(plain).toEqual({ type: 'think', think: 'ordinary' });
  });
});
