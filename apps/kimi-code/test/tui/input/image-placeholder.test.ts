import { describe, expect, it, mock } from 'bun:test';
import { mkdtempSync, existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { mkdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { parseDaemonFileUrl, type PromptPart, type Session } from '@moonshot-ai/kimi-code-sdk/lite';

import { KIMI_CODE_HOME_ENV } from '#/constant/app';
import { ImageAttachmentStore } from '#/tui/utils/image-attachment-store';
import {
  extractMediaAttachments,
  findMediaPlaceholders,
  makeExtractionResendable,
  makeSessionExtractionResendable,
  omitExpiredVideoFileRefs,
  resolveOriginalCaptions,
  resolveSessionOriginalCaptions,
  rewriteMediaPlaceholders,
} from '#/tui/utils/image-placeholder';
import { getCacheDir } from '#/utils/paths';

function storeWith(
  bytes: Uint8Array,
  width = 640,
  height = 480,
): { store: ImageAttachmentStore; placeholder: string } {
  const store = new ImageAttachmentStore();
  const att = store.addImage(bytes, 'image/png', width, height);
  return { store, placeholder: att.placeholder };
}

/**
 * `extractMediaAttachments` stays synchronous for text without an image file
 * path, so a refusal surfaces as a synchronous throw there and as a rejected
 * promise otherwise. Normalize both into a rejection for the assertions.
 */
function extractRejection(text: string, store: ImageAttachmentStore): Promise<unknown> {
  return Promise.resolve().then(() => extractMediaAttachments(text, store));
}

/** Point `getCacheDir()` at a fresh temp home for the duration of a test. */
function setupTempCache(): { cleanup: () => void } {
  const home = mkdtempSync(join(tmpdir(), 'kimi-home-'));
  const prev = process.env[KIMI_CODE_HOME_ENV];
  process.env[KIMI_CODE_HOME_ENV] = home;
  return {
    cleanup: () => {
      if (prev === undefined) delete process.env[KIMI_CODE_HOME_ENV];
      else process.env[KIMI_CODE_HOME_ENV] = prev;
      rmSync(home, { recursive: true, force: true });
    },
  };
}

function makeTempDir(): string {
  return mkdtempSync(join(tmpdir(), 'kimi-src-'));
}

type VideoUrlPart = { type: 'video_url'; videoUrl: { url: string } };

type DocumentUrlPart = {
  type: 'document_url';
  documentUrl: { url: string; mimeType: string; name?: string };
};

const documentPartOf = (parts: readonly PromptPart[]): DocumentUrlPart =>
  parts.find((part) => part.type === 'document_url') as DocumentUrlPart;

// Prompt-attached videos are emitted as a `video_url` part whose url is a
// bare `kimi-file://` daemon reference (the paste was uploaded at paste
// time); pull the url out for assertions.
function videoUrlFromParts(parts: unknown[]): string {
  const part = parts.find((p): p is VideoUrlPart => (p as VideoUrlPart).type === 'video_url');
  if (!part) throw new Error(`no video_url part found in: ${JSON.stringify(parts)}`);
  return part.videoUrl.url;
}

describe('omitExpiredVideoFileRefs', () => {
  it('omits an expired video only when its skill argument has a cached copy', () => {
    const store = new ImageAttachmentStore();
    const expired = store.addVideo('video/mp4', '/tmp/expired.mp4');
    const live = store.addVideo('video/mp4', '/tmp/live.mp4');
    store.completeVideo(expired, { fileId: 'file-expired', fileExpiresAt: Date.now() - 1 });
    store.completeVideo(live, { fileId: 'file-live', fileExpiresAt: Date.now() + 3600_000 });
    const parts: PromptPart[] = [
      { type: 'text', text: 'describe these videos' },
      { type: 'video_url', videoUrl: { url: 'kimi-file://file-expired' } },
      { type: 'video_url', videoUrl: { url: 'kimi-file://file-live' } },
      { type: 'video_url', videoUrl: { url: 'kimi-file://file-uncached' } },
      { type: 'image_url', imageUrl: { url: 'data:image/png;base64,AQ==' } },
    ];
    expect(omitExpiredVideoFileRefs(parts, [expired, live])).toEqual([
      parts[0]!,
      parts[2]!,
      parts[3]!,
      parts[4]!,
    ]);
    expect(omitExpiredVideoFileRefs(parts, [])).toEqual(parts);
  });
});

describe('findMediaPlaceholders', () => {
  it('finds every marker of a text whose submission was refused partway through it', () => {
    const store = new ImageAttachmentStore();
    const image = store.addImage(new Uint8Array([1, 2, 3]), 'image/png', 80, 60);
    const video = store.addVideo('video/mp4', '/tmp/sample.mp4');
    video.pending = new Promise<void>(() => undefined);
    const text = `look ${image.placeholder} ${video.placeholder}`;
    expect(() => extractMediaAttachments(text, store)).toThrow(/still uploading/);
    expect(findMediaPlaceholders(text).map(({ kind, id }) => `${kind} #${id}`)).toEqual([
      `image #${image.id}`,
      `video #${video.id}`,
    ]);
  });
});

describe('extractMediaAttachments', () => {
  it('uses captured argument media after a reset without retaining a reused attachment id', async () => {
    const { cleanup } = setupTempCache();
    try {
      const store = new ImageAttachmentStore();
      const original = store.addImage(new Uint8Array([1]), 'image/png', 1, 1);
      const extraction = await extractMediaAttachments(original.placeholder, store);
      store.clear();
      const current = store.addImage(
        new Uint8Array([2]),
        'image/png',
        1,
        1,
        undefined,
        'file-current',
      );
      expect(current.id).toBe(original.id);
      const later = store.addImage(new Uint8Array([3]), 'image/png', 1, 1);
      const rewrite = rewriteMediaPlaceholders(
        `${original.placeholder} ${later.placeholder}`,
        store,
        'plain',
        extraction.mediaSnapshots,
      );
      expect(rewrite.text).toContain(later.placeholder);
      expect(rewrite.hasMedia).toBe(true);
      expect(readFileSync(rewrite.stagingPaths[0]!)).toEqual(Buffer.from([1]));
      expect(rewrite.imageAttachmentIds).toEqual([]);
      expect(rewrite.videoAttachmentIds).toEqual([]);
      expect(store.takeFileIds([current.id])).toEqual(['file-current']);
    } finally {
      cleanup();
    }
  });
  it('returns no parts and hasMedia=false for plain text', async () => {
    const store = new ImageAttachmentStore();
    const r = await extractMediaAttachments('hello world', store);
    expect(r.hasMedia).toBe(false);
    expect(r.parts).toEqual([]);
    expect(r.imageAttachmentIds).toEqual([]);
    expect(r.videoAttachmentIds).toEqual([]);
  });

  it('extracts a single matching placeholder into an image content part', async () => {
    const { store, placeholder } = storeWith(new Uint8Array([0xaa, 0xbb]));
    const r = await extractMediaAttachments(`describe ${placeholder} please`, store);
    expect(r.hasMedia).toBe(true);
    expect(r.imageAttachmentIds).toEqual([1]);
    expect(r.parts).toEqual([
      { type: 'text', text: 'describe ' },
      { type: 'image_url', imageUrl: { url: 'data:image/png;base64,qrs=' } },
      { type: 'text', text: ' please' },
    ]);
  });

  it('keeps matched-placeholder order with multiple images', async () => {
    const store = new ImageAttachmentStore();
    const a = store.addImage(new Uint8Array([1]), 'image/png', 10, 10);
    const b = store.addImage(new Uint8Array([2]), 'image/png', 20, 20);
    const text = `first ${a.placeholder} then ${b.placeholder} end`;
    const r = await extractMediaAttachments(text, store);
    expect(r.imageAttachmentIds).toEqual([1, 2]);
    expect(r.parts).toEqual([
      { type: 'text', text: 'first ' },
      { type: 'image_url', imageUrl: { url: 'data:image/png;base64,AQ==' } },
      { type: 'text', text: ' then ' },
      { type: 'image_url', imageUrl: { url: 'data:image/png;base64,Ag==' } },
      { type: 'text', text: ' end' },
    ]);
  });

  it('keeps matched-placeholder order with mixed image and video attachments', async () => {
    const store = new ImageAttachmentStore();
    const img = store.addImage(new Uint8Array([1]), 'image/png', 10, 10);
    const vid = store.addVideo('video/quicktime', '/tmp/clip.mov');
    store.completeVideo(vid, { fileId: 'file-v1' });
    const text = `first ${img.placeholder} then ${vid.placeholder} end`;
    const r = await extractMediaAttachments(text, store);
    expect(r.imageAttachmentIds).toEqual([1]);
    expect(r.videoAttachmentIds).toEqual([2]);
    expect(r.parts).toEqual([
      { type: 'text', text: 'first ' },
      { type: 'image_url', imageUrl: { url: 'data:image/png;base64,AQ==' } },
      { type: 'text', text: ' then ' },
      { type: 'video_url', videoUrl: { url: 'kimi-file://file-v1' } },
      { type: 'text', text: ' end' },
    ]);
  });

  it('leaves unresolved (typed by hand) placeholders as literal text', async () => {
    const store = new ImageAttachmentStore();
    const r = await extractMediaAttachments(
      'try [image #999 (1×1)] and [video #42 clip.mov] now',
      store,
    );
    expect(r.hasMedia).toBe(false);
    expect(r.parts).toEqual([]);
  });

  it('uses pasted image bytes in data URLs', async () => {
    const bytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47]);
    const { store, placeholder } = storeWith(bytes);
    const r = await extractMediaAttachments(placeholder, store);
    expect(r.parts).toHaveLength(1);
    expect(r.parts[0]).toEqual({
      type: 'image_url',
      imageUrl: { url: 'data:image/png;base64,iVBORw==' },
    });
  });

  it('keeps the video label (including special chars) in the slash-args cache path', () => {
    const { cleanup } = setupTempCache();
    const srcDir = makeTempDir();
    try {
      const srcVideo = join(srcDir, 'source.mp4');
      writeFileSync(srcVideo, 'x');
      const store = new ImageAttachmentStore();
      // The filename drives the cache label; `&` is a valid path char the cache
      // copy keeps verbatim in the tag form (slash-args channel only — prompt
      // parts never stage a cache copy).
      const att = store.addVideo('video/mp4', srcVideo, 'a&b.mp4');
      const r = rewriteMediaPlaceholders(att.placeholder, store, 'tag');
      // The tag form XML-escapes the label (`&` → `&amp;`), the plain form
      // strips it from the cache name instead.
      expect(r.text).toContain('a&amp;b.mp4');
      expect(r.videoAttachmentIds).toEqual([1]);
    } finally {
      cleanup();
      rmSync(srcDir, { recursive: true, force: true });
    }
  });

  it('emits a bare kimi-file video_url part for an uploaded video', async () => {
    const { cleanup } = setupTempCache();
    try {
      const store = new ImageAttachmentStore();
      const att = store.addVideo('video/mp4', '/tmp/sample.mp4');
      store.completeVideo(att, { fileId: 'file-v1' });
      const r = await extractMediaAttachments(att.placeholder, store);
      expect(r.hasMedia).toBe(true);
      expect(r.videoAttachmentIds).toEqual([1]);
      expect(r.parts).toHaveLength(1);
      const part = r.parts[0] as VideoUrlPart;
      expect(part.type).toBe('video_url');
      // No cache copy and no `?path=`: the engine's prompt intake
      // materializes the session copy and rewrites the reference — the part
      // is self-contained.
      expect(parseDaemonFileUrl(part.videoUrl.url)).toEqual({ fileId: 'file-v1' });
      expect(existsSync(getCacheDir())).toBe(false);
    } finally {
      cleanup();
    }
  });

  it('refuses a video whose upload is still in flight', async () => {
    const store = new ImageAttachmentStore();
    const att = store.addVideo('video/mp4', '/tmp/sample.mp4');
    att.pending = new Promise<void>(() => undefined); // never settles
    await expect(extractRejection(att.placeholder, store)).rejects.toThrow(/still uploading/);
  });

  it('refuses a video whose upload failed or is missing', async () => {
    const store = new ImageAttachmentStore();
    const att = store.addVideo('video/mp4', '/tmp/sample.mp4');
    await expect(extractRejection(att.placeholder, store)).rejects.toThrow(/could not be uploaded/);
  });

  it('inserts a compression caption before an image that was compressed at paste time', async () => {
    const store = new ImageAttachmentStore();
    const att = store.addImage(new Uint8Array([1, 2, 3]), 'image/png', 2000, 2000, {
      path: '/tmp/kimi-code-original-images/abc.png',
      width: 2600,
      height: 2600,
      byteLength: 123456,
      mime: 'image/png',
    });

    // Extraction never authors captions; dispatch-time resolution does, once
    // the session (and its media-originals dir) is known.
    const extracted = await extractMediaAttachments(`look ${att.placeholder}`, store);
    const parts = resolveOriginalCaptions(
      extracted.parts,
      extracted.imageAttachmentIds,
      store,
      undefined,
    );

    expect(parts).toHaveLength(3);
    // Leading text survives; the caption is authored before the image part.
    expect(parts[0]).toEqual({ type: 'text', text: 'look ' });
    const caption = parts[1];
    if (caption?.type !== 'text') throw new Error('expected leading text part');
    expect(caption.text).toContain('Image compressed');
    expect(caption.text).toContain('2600x2600');
    expect(caption.text).toContain('/tmp/kimi-code-original-images/abc.png');
    expect(parts[2]).toEqual({
      type: 'image_url',
      imageUrl: { url: 'data:image/png;base64,AQID' },
    });
  });

  it('notes an unpreserved original when persistence failed at paste time', async () => {
    const store = new ImageAttachmentStore();
    const att = store.addImage(new Uint8Array([1]), 'image/png', 2000, 2000, {
      path: undefined,
      width: 2600,
      height: 2600,
      byteLength: 123456,
      mime: 'image/png',
    });

    const extracted = await extractMediaAttachments(att.placeholder, store);
    const parts = resolveOriginalCaptions(
      extracted.parts,
      extracted.imageAttachmentIds,
      store,
      undefined,
    );

    const caption = parts[0];
    if (caption?.type !== 'text') throw new Error('expected leading text part');
    expect(caption.text).toMatch(/not preserved/i);
  });

  it('adds no caption for an uncompressed image attachment', async () => {
    const { store, placeholder } = storeWith(new Uint8Array([0xaa]));
    const r = await extractMediaAttachments(placeholder, store);
    expect(r.parts).toHaveLength(1);
    expect(r.parts[0]?.type).toBe('image_url');
  });
});

describe('rewriteMediaPlaceholders', () => {
  it('returns plain text untouched with hasMedia=false', () => {
    const store = new ImageAttachmentStore();
    const r = rewriteMediaPlaceholders('just some args', store);
    expect(r.text).toBe('just some args');
    expect(r.hasMedia).toBe(false);
    expect(r.imageAttachmentIds).toEqual([]);
    expect(r.videoAttachmentIds).toEqual([]);
  });

  it('rewrites an image placeholder into a cache-path image tag', () => {
    const { cleanup } = setupTempCache();
    try {
      const bytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47]);
      const { store, placeholder } = storeWith(bytes);
      const r = rewriteMediaPlaceholders(`look at ${placeholder} please`, store);
      expect(r.hasMedia).toBe(true);
      expect(r.imageAttachmentIds).toEqual([1]);
      const m = /^look at <image path="([^"]+)"><\/image> please$/.exec(r.text);
      if (!m) throw new Error(`no image tag found in: ${r.text}`);
      expect(m[1]!.startsWith(getCacheDir())).toBe(true);
      expect(m[1]!.endsWith('.png')).toBe(true);
      expect(new Uint8Array(readFileSync(m[1]!))).toEqual(bytes);
    } finally {
      cleanup();
    }
  });

  it('rewrites a video placeholder into a cache-path video tag', () => {
    const { cleanup } = setupTempCache();
    const srcDir = makeTempDir();
    try {
      const srcVideo = join(srcDir, 'clip.mov');
      writeFileSync(srcVideo, 'video-bytes');
      const store = new ImageAttachmentStore();
      const att = store.addVideo('video/quicktime', srcVideo);
      const r = rewriteMediaPlaceholders(att.placeholder, store);
      expect(r.hasMedia).toBe(true);
      expect(r.videoAttachmentIds).toEqual([1]);
      const m = /<video path="([^"]+)"><\/video>/.exec(r.text);
      if (!m) throw new Error(`no video tag found in: ${r.text}`);
      expect(m[1]!.startsWith(getCacheDir())).toBe(true);
      expect(readFileSync(m[1]!, 'utf8')).toBe('video-bytes');
    } finally {
      cleanup();
      rmSync(srcDir, { recursive: true, force: true });
    }
  });

  it('leaves unresolved (typed by hand) placeholders as literal text', () => {
    const store = new ImageAttachmentStore();
    const text = 'try [image #999 (1×1)] and [video #42 clip.mov] now';
    const r = rewriteMediaPlaceholders(text, store);
    expect(r.text).toBe(text);
    expect(r.hasMedia).toBe(false);
  });

  it('preserves surrounding text verbatim across multiple attachments', () => {
    const { cleanup } = setupTempCache();
    try {
      const store = new ImageAttachmentStore();
      const a = store.addImage(new Uint8Array([1]), 'image/png', 10, 10);
      const b = store.addImage(new Uint8Array([2]), 'image/jpeg', 20, 20);
      const r = rewriteMediaPlaceholders(
        `first ${a.placeholder}   then ${b.placeholder} end`,
        store,
      );
      expect(r.imageAttachmentIds).toEqual([1, 2]);
      const tags = [...r.text.matchAll(/<image path="([^"]+)"><\/image>/g)];
      expect(tags).toHaveLength(2);
      expect(r.text.startsWith('first <image path=')).toBe(true);
      expect(r.text).toContain('>   then <image path=');
      expect(r.text.endsWith('> end')).toBe(true);
      expect(new Uint8Array(readFileSync(tags[0]![1]!))).toEqual(new Uint8Array([1]));
      expect(new Uint8Array(readFileSync(tags[1]![1]!))).toEqual(new Uint8Array([2]));
    } finally {
      cleanup();
    }
  });

  it("rewrites an image placeholder into an escape-proof plain reference in 'plain' style", () => {
    const { cleanup } = setupTempCache();
    try {
      const bytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47]);
      const { store, placeholder } = storeWith(bytes);
      const r = rewriteMediaPlaceholders(`look at ${placeholder}`, store, 'plain');
      expect(r.hasMedia).toBe(true);
      expect(r.imageAttachmentIds).toEqual([1]);
      // Skill args pass through XML escaping, so the reference must not
      // contain any tag/attribute boundary characters.
      expect(r.text).not.toMatch(/[<>&"]/);
      const m = /^look at Attached image file: (\S+) \(open it with Read\)$/.exec(r.text);
      if (!m) throw new Error(`no plain reference found in: ${r.text}`);
      expect(m[1]!.startsWith(getCacheDir())).toBe(true);
      expect(new Uint8Array(readFileSync(m[1]!))).toEqual(bytes);
    } finally {
      cleanup();
    }
  });

  it("rewrites a video placeholder into an escape-proof plain reference in 'plain' style", () => {
    const { cleanup } = setupTempCache();
    const srcDir = makeTempDir();
    try {
      const srcVideo = join(srcDir, 'clip.mov');
      writeFileSync(srcVideo, 'video-bytes');
      const store = new ImageAttachmentStore();
      const att = store.addVideo('video/quicktime', srcVideo);
      const r = rewriteMediaPlaceholders(att.placeholder, store, 'plain');
      expect(r.hasMedia).toBe(true);
      expect(r.videoAttachmentIds).toEqual([1]);
      expect(r.text).not.toMatch(/[<>&"]/);
      const m = /^Attached video file: (\S+) \(open it with Read\)$/.exec(r.text);
      if (!m) throw new Error(`no plain reference found in: ${r.text}`);
      expect(readFileSync(m[1]!, 'utf8')).toBe('video-bytes');
    } finally {
      cleanup();
      rmSync(srcDir, { recursive: true, force: true });
    }
  });

  it('sanitizes XML boundary chars out of plain-style video cache names', () => {
    const { cleanup } = setupTempCache();
    const srcDir = makeTempDir();
    try {
      // The video label keeps the original filename, and sanitizeVideoLabel
      // allows `<>&"`; skill args are XML-escaped, so the plain reference
      // would point at a path that no longer matches the file on disk.
      // (`<`, `>`, `"` are illegal on Windows, so the fixture sticks to `&`,
      // which is still an XML boundary character on every platform.)
      const srcVideo = join(srcDir, 'clip&1.mov');
      writeFileSync(srcVideo, 'video-bytes');
      const store = new ImageAttachmentStore();
      const att = store.addVideo('video/quicktime', srcVideo);
      const r = rewriteMediaPlaceholders(att.placeholder, store, 'plain');
      expect(r.text).not.toMatch(/[<>&"]/);
      const m = /^Attached video file: (\S+) \(open it with Read\)$/.exec(r.text);
      if (!m) throw new Error(`no plain reference found in: ${r.text}`);
      expect(readFileSync(m[1]!, 'utf8')).toBe('video-bytes');
    } finally {
      cleanup();
      rmSync(srcDir, { recursive: true, force: true });
    }
  });
});

describe('extractMediaAttachments: bare image paths', () => {
  const PNG_1X1 = Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
    'base64',
  );

  it('attaches an absolute POSIX image path and replaces it inline', async () => {
    const dir = makeTempDir();
    try {
      const file = join(dir, 'sample.png');
      writeFileSync(file, PNG_1X1);
      const store = new ImageAttachmentStore();
      const r = await extractMediaAttachments(`看这个 ${file} 谢谢`, store);
      expect(r.hasMedia).toBe(true);
      expect(r.imageAttachmentIds).toEqual([1]);
      expect(r.parts.some((p) => p.type === 'image_url')).toBe(true);
      expect(JSON.stringify(r.parts)).not.toContain('sample.png');
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('converts a quoted path containing spaces', async () => {
    const dir = join(makeTempDir(), 'with space');
    mkdirSync(dir, { recursive: true });
    try {
      const file = join(dir, 'wx shot.png');
      writeFileSync(file, PNG_1X1);
      const store = new ImageAttachmentStore();
      const r = await extractMediaAttachments(`"${file}"`, store);
      expect(r.hasMedia).toBe(true);
      expect(r.imageAttachmentIds).toEqual([1]);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('leaves a Windows path with no backing file as literal text', async () => {
    const store = new ImageAttachmentStore();
    // A plain template with escaped backslashes: Bun's transpiler escapes
    // non-ASCII characters inside template literals, which `String.raw` would
    // then keep as literal `\uXXXX` text.
    const text = `看 D:\\微信聊天数据\\temp\\a7d0eaaa.png 这张图`;
    const r = await extractMediaAttachments(text, store);
    expect(r.hasMedia).toBe(false);
    expect(r.parts).toEqual([]);
    expect(text).toContain('D:\\微信聊天数据');
  });

  it('reuses one attachment when the same path appears twice', async () => {
    const dir = makeTempDir();
    try {
      const file = join(dir, 'dup.png');
      writeFileSync(file, PNG_1X1);
      const store = new ImageAttachmentStore();
      const r = await extractMediaAttachments(`对比 ${file} 和 ${file} 的差异`, store);
      // Both spans resolve to the SAME stored attachment (dedupe) — two
      // references, one set of bytes; without dedupe this would be [1, 2].
      expect(r.imageAttachmentIds).toEqual([1, 1]);
      expect(r.parts.filter((p) => p.type === 'image_url')).toHaveLength(2);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('awaits the ingester and expands the ingested form of a path attachment', async () => {
    const dir = makeTempDir();
    try {
      const file = join(dir, 'huge.png');
      writeFileSync(file, PNG_1X1);
      const store = new ImageAttachmentStore();
      const r = await extractMediaAttachments(`看这个 ${file} 谢谢`, store, (attachment) => {
        store.completeImage(attachment, {
          bytes: new Uint8Array([9, 9, 9]),
          mime: 'image/png',
          width: 100,
          height: 50,
        });
        return Promise.resolve();
      });
      expect(r.hasMedia).toBe(true);
      expect(r.imageAttachmentIds).toEqual([1]);
      // The placeholder is built after ingestion settles, so this submit
      // expands to the compressed bytes and the completed dimensions.
      expect(store.get(1)?.placeholder).toContain('100×50');
      expect(r.parts[1]).toEqual({
        type: 'image_url',
        imageUrl: { url: 'data:image/png;base64,CQkJ' },
      });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('keeps the path as literal text when ingestion rejects', async () => {
    const dir = makeTempDir();
    try {
      const file = join(dir, 'boom.png');
      writeFileSync(file, PNG_1X1);
      const store = new ImageAttachmentStore();
      const r = await extractMediaAttachments(`看这个 ${file}`, store, () =>
        Promise.reject(new Error('ingest exploded')),
      );
      expect(r.hasMedia).toBe(false);
      expect(r.parts).toEqual([]);
      expect(store.size()).toBe(1);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe('extractMediaAttachments: document attachments', () => {
  it('emits a bare kimi-file document_url part for an uploaded PDF', async () => {
    const store = new ImageAttachmentStore();
    const att = store.addDocument('application/pdf', '/tmp/report.pdf', 'report.pdf');
    store.completeDocument(att, { fileId: 'file-d1' });

    const r = await extractMediaAttachments(att.placeholder, store);

    expect(r.hasMedia).toBe(true);
    expect(r.documentAttachmentIds).toEqual([1]);
    const part = documentPartOf(r.parts);
    expect(part.type).toBe('document_url');
    expect(part.documentUrl.mimeType).toBe('application/pdf');
    expect(part.documentUrl.name).toBe('report.pdf');
    expect(parseDaemonFileUrl(part.documentUrl.url)).toEqual({ fileId: 'file-d1' });
  });

  it('refuses a document whose upload is still in flight', async () => {
    const store = new ImageAttachmentStore();
    const att = store.addDocument('application/pdf', '/tmp/report.pdf', 'report.pdf');
    att.pending = new Promise<void>(() => undefined); // never settles
    await expect(extractRejection(att.placeholder, store)).rejects.toThrow(/still uploading/);
  });

  it('refuses a document whose upload failed or is missing', async () => {
    const store = new ImageAttachmentStore();
    const att = store.addDocument('application/pdf', '/tmp/report.pdf', 'report.pdf');
    await expect(extractRejection(att.placeholder, store)).rejects.toThrow(/could not be uploaded/);
  });

  it('keeps a typed-by-hand document placeholder as literal text', async () => {
    const store = new ImageAttachmentStore();
    const r = await extractMediaAttachments('see [document #9 report.pdf]', store);
    expect(r.hasMedia).toBe(false);
    expect(r.parts).toEqual([]);
  });
});

describe('extractMediaAttachments: bare document paths', () => {
  it('attaches a PDF path through the document ingester', async () => {
    const srcDir = makeTempDir();
    try {
      const pdf = join(srcDir, 'report.pdf');
      writeFileSync(pdf, '%PDF-1.4\n');
      const store = new ImageAttachmentStore();
      const seen: string[] = [];

      const r = await extractMediaAttachments(
        `read ${pdf}`,
        store,
        undefined,
        (attachment, mime, path) => {
          seen.push(path);
          expect(mime).toBe('application/pdf');
          store.completeDocument(attachment, { fileId: 'file-d2' });
          return Promise.resolve();
        },
      );

      expect(seen).toEqual([pdf]);
      expect(r.hasMedia).toBe(true);
      expect(r.documentAttachmentIds).toEqual([1]);
      expect(parseDaemonFileUrl(documentPartOf(r.parts).documentUrl.url)).toEqual({
        fileId: 'file-d2',
      });
    } finally {
      rmSync(srcDir, { recursive: true, force: true });
    }
  });

  it('surfaces document ingester failures', async () => {
    const srcDir = makeTempDir();
    try {
      const pdf = join(srcDir, 'report.pdf');
      writeFileSync(pdf, '%PDF-1.4\n');
      const store = new ImageAttachmentStore();

      await expect(
        extractMediaAttachments(`read ${pdf}`, store, undefined, async () => {
          throw new Error('upload failed');
        }),
      ).rejects.toThrow('upload failed');
    } finally {
      rmSync(srcDir, { recursive: true, force: true });
    }
  });

  it('leaves a PDF path as literal text when no ingester is available', async () => {
    const srcDir = makeTempDir();
    try {
      const pdf = join(srcDir, 'report.pdf');
      writeFileSync(pdf, '%PDF-1.4\n');
      const store = new ImageAttachmentStore();

      const r = await extractMediaAttachments(`read ${pdf}`, store);

      // Without an ingester nothing would upload the file, and a document has
      // no inline fallback — attaching it would guarantee a refused submit.
      expect(r.hasMedia).toBe(false);
      expect(r.parts).toEqual([]);
      expect(store.size()).toBe(0);
    } finally {
      rmSync(srcDir, { recursive: true, force: true });
    }
  });
});

describe('session-owned pasted originals', () => {
  it('uses a stable attachment reference and registers again in a new session', async () => {
    const dir = makeTempDir();
    const bytes = new Uint8Array([9, 8, 7]);
    const store = new ImageAttachmentStore();
    const attachment = store.addImage(new Uint8Array([1]), 'image/png', 100, 100, {
      bytes,
      width: 200,
      height: 200,
      byteLength: bytes.length,
      mime: 'image/png',
    });
    const extraction = await extractMediaAttachments(attachment.placeholder, store);
    const attachFile = mock(async () => 'kimi-file://f_original');
    const session = { id: 's1', summary: { sessionDir: dir }, attachFile } as unknown as Session;
    try {
      const parts = await resolveSessionOriginalCaptions(
        extraction.parts,
        extraction.imageAttachmentIds,
        store,
        session,
      );
      expect((parts[0] as { text: string }).text).toContain('kimi-file://f_original');
      expect((parts[0] as { text: string }).text.includes(dir)).toBe(false);
      await resolveSessionOriginalCaptions(parts, extraction.imageAttachmentIds, store, session);
      expect(attachFile).toHaveBeenCalledTimes(1);
      await resolveSessionOriginalCaptions(parts, extraction.imageAttachmentIds, store, {
        id: 's2',
        summary: { sessionDir: dir },
        attachFile,
      } as unknown as Session);
      expect(attachFile).toHaveBeenCalledTimes(2);
      expect(attachFile).toHaveBeenLastCalledWith(Buffer.from(bytes), {
        name: 'original.png',
        mimeType: 'image/png',
      });
      const snapshot = await extractMediaAttachments(attachment.placeholder, store);
      expect(snapshot.imageSnapshots[0]?.original?.bytes).toEqual(Buffer.from(bytes));
      store.clear();
      const rebuilt = await makeSessionExtractionResendable({ ...snapshot, parts }, {
        id: 's3',
        summary: { sessionDir: dir },
        attachFile,
      } as unknown as Session);
      expect(rebuilt.parts).toHaveLength(2);
      expect((rebuilt.parts[0] as { text: string }).text).toContain(
        'kimi-file://f_original',
      );
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('reports attachment persistence failure and retries without advertising a local path', async () => {
    const dir = makeTempDir();
    const store = new ImageAttachmentStore();
    const attachment = store.addImage(new Uint8Array([1]), 'image/png', 100, 100, {
      bytes: new Uint8Array([9]),
      width: 200,
      height: 200,
      byteLength: 1,
      mime: 'image/png',
    });
    const extraction = await extractMediaAttachments(attachment.placeholder, store);
    const attachFile = mock(async () => 'kimi-file://f_retry');
    attachFile.mockRejectedValueOnce(new Error('disk full'));
    const session = { id: 's1', summary: { sessionDir: dir }, attachFile } as unknown as Session;
    try {
      await expect(
        resolveSessionOriginalCaptions(
          extraction.parts,
          extraction.imageAttachmentIds,
          store,
          session,
        ),
      ).rejects.toThrow('disk full');
      const retried = await resolveSessionOriginalCaptions(
        extraction.parts,
        extraction.imageAttachmentIds,
        store,
        session,
      );
      expect((retried[0] as { text: string }).text).toContain('kimi-file://f_retry');
      expect((retried[0] as { text: string }).text.includes(dir)).toBe(false);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
