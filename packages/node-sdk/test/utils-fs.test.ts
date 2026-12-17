import { atomicWrite as coreAtomicWrite, syncDir as coreSyncDir } from '@moonshot-ai/core/utils/fs';
import { describe, expect, it } from 'bun:test';

import { atomicWrite, syncDir } from '#/utils/fs';

describe('sdk fs utilities', () => {
  it('reuses the core atomic write and sync helpers', () => {
    expect(atomicWrite).toBe(coreAtomicWrite);
    expect(syncDir).toBe(coreSyncDir);
  });
});
