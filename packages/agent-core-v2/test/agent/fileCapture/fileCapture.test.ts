import { describe, expect, it } from 'bun:test';

import { AgentFileCaptureService } from '#/agent/fileCapture/fileCaptureService';
import type { CapturedFileResult } from '#/agent/fileCapture/fileCapture';

function bytesResult(text: string): CapturedFileResult {
  return {
    kind: 'bytes',
    bytes: new TextEncoder().encode(text),
    sha256: `sha:${text}`,
  };
}

function countingRead(counter: { reads: number }, result: CapturedFileResult) {
  return (): Promise<CapturedFileResult> => {
    counter.reads += 1;
    return Promise.resolve(result);
  };
}

function sequenceRead(results: readonly CapturedFileResult[]) {
  const counter = { reads: 0 };
  const read = (): Promise<CapturedFileResult> => {
    const result = results[counter.reads] as CapturedFileResult;
    counter.reads += 1;
    return Promise.resolve(result);
  };
  return { read, counter };
}

function versionedRead(counter: { reads: number }) {
  return (): Promise<CapturedFileResult> => {
    counter.reads += 1;
    return Promise.resolve(bytesResult(`v${counter.reads}`));
  };
}

function countingReadFor(counts: Map<string, number>) {
  return (callId: string) =>
    (): Promise<CapturedFileResult> => {
      counts.set(callId, (counts.get(callId) ?? 0) + 1);
      return Promise.resolve(bytesResult(callId));
    };
}

describe('AgentFileCaptureService', () => {
  it('passes through without caching when callId is undefined', async () => {
    const service = new AgentFileCaptureService();
    const counter = { reads: 0 };
    const read = countingRead(counter, bytesResult('data'));
    await service.capturePreImage(undefined, '/a.txt', 100, read);
    await service.capturePreImage(undefined, '/a.txt', 100, read);
    expect(counter.reads).toBe(2);
    service.dispose();
  });

  it('serves the cached pre-image for the same call and path', async () => {
    const service = new AgentFileCaptureService();
    const counter = { reads: 0 };
    const read = countingRead(counter, bytesResult('data'));
    const first = await service.capturePreImage('call-1', '/a.txt', 100, read);
    const second = await service.capturePreImage('call-1', '/a.txt', 100, read);
    expect(counter.reads).toBe(1);
    expect(second).toBe(first);
    service.dispose();
  });

  it('shrinks a cached capture to oversize against a smaller budget without re-reading', async () => {
    const service = new AgentFileCaptureService();
    const counter = { reads: 0 };
    const read = countingRead(counter, bytesResult('1234567890'));
    await service.capturePreImage('call-1', '/a.txt', 100, read);
    const shrunk = await service.capturePreImage('call-1', '/a.txt', 4, read);
    expect(counter.reads).toBe(1);
    expect(shrunk).toEqual({ kind: 'oversize', size: 10, mtimeMs: undefined });
    service.dispose();
  });

  it('re-reads when a cached oversize no longer exceeds the budget', async () => {
    const service = new AgentFileCaptureService();
    const { read, counter } = sequenceRead([
      { kind: 'oversize', size: 50 },
      bytesResult('small'),
    ]);
    const first = await service.capturePreImage('call-1', '/a.txt', 10, read);
    expect(first.kind).toBe('oversize');
    const stillOversize = await service.capturePreImage('call-1', '/a.txt', 40, read);
    expect(counter.reads).toBe(1);
    expect(stillOversize.kind).toBe('oversize');
    const retried = await service.capturePreImage('call-1', '/a.txt', 100, read);
    expect(counter.reads).toBe(2);
    expect(retried.kind).toBe('bytes');
    service.dispose();
  });

  it('caches missing results', async () => {
    const service = new AgentFileCaptureService();
    const counter = { reads: 0 };
    const read = countingRead(counter, { kind: 'missing' });
    await service.capturePreImage('call-1', '/gone.txt', 100, read);
    const second = await service.capturePreImage('call-1', '/gone.txt', 1, read);
    expect(counter.reads).toBe(1);
    expect(second.kind).toBe('missing');
    service.dispose();
  });

  it('does not cache unreadable results', async () => {
    const service = new AgentFileCaptureService();
    const { read, counter } = sequenceRead([{ kind: 'unreadable' }, bytesResult('recovered')]);
    const first = await service.capturePreImage('call-1', '/a.txt', 100, read);
    expect(first.kind).toBe('unreadable');
    const second = await service.capturePreImage('call-1', '/a.txt', 100, read);
    expect(counter.reads).toBe(2);
    expect(second.kind).toBe('bytes');
    service.dispose();
  });

  it('normalizes backslash paths to the same cache key', async () => {
    const service = new AgentFileCaptureService();
    const counter = { reads: 0 };
    const read = countingRead(counter, bytesResult('data'));
    await service.capturePreImage('call-1', 'C:\\dir\\a.txt', 100, read);
    await service.capturePreImage('call-1', 'C:/dir/a.txt', 100, read);
    expect(counter.reads).toBe(1);
    service.dispose();
  });

  it('keeps pre and post images in separate phases and clears pre on post capture', async () => {
    const service = new AgentFileCaptureService();
    const counter = { reads: 0 };
    const read = versionedRead(counter);
    const pre = await service.capturePreImage('call-1', '/a.txt', 100, read);
    const post = await service.capturePostImage('call-1', '/a.txt', 100, read);
    expect(pre).toMatchObject({ sha256: 'sha:v1' });
    expect(post).toMatchObject({ sha256: 'sha:v2' });
    const preAgain = await service.capturePreImage('call-1', '/a.txt', 100, read);
    expect(counter.reads).toBe(3);
    expect(preAgain).toMatchObject({ sha256: 'sha:v3' });
    service.dispose();
  });

  it('clearCall drops both phases for the call', async () => {
    const service = new AgentFileCaptureService();
    const counter = { reads: 0 };
    const read = countingRead(counter, bytesResult('data'));
    await service.capturePreImage('call-1', '/a.txt', 100, read);
    await service.capturePostImage('call-1', '/a.txt', 100, read);
    service.clearCall('call-1');
    await service.capturePreImage('call-1', '/a.txt', 100, read);
    await service.capturePostImage('call-1', '/a.txt', 100, read);
    expect(counter.reads).toBe(4);
    service.dispose();
  });

  it('evicts the oldest calls beyond the cached-call ceiling', async () => {
    const service = new AgentFileCaptureService();
    const counts = new Map<string, number>();
    const readFor = countingReadFor(counts);
    for (let index = 0; index < 65; index += 1) {
      await service.capturePreImage(`call-${index}`, '/a.txt', 100, readFor(`call-${index}`));
    }
    await service.capturePreImage('call-64', '/a.txt', 100, readFor('call-64'));
    expect(counts.get('call-64')).toBe(1);
    await service.capturePreImage('call-0', '/a.txt', 100, readFor('call-0'));
    expect(counts.get('call-0')).toBe(2);
    service.dispose();
  });
});
