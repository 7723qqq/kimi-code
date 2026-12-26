import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, describe, expect, it } from 'bun:test';

import { McpOAuthStoreAdapter } from '#/features/mcp/app/mcpConfig/oauthStore';
import { JsonAtomicDocumentStore } from '#/persistence/backends/node-fs/atomicDocumentStore';
import { FileStorageService } from '#/persistence/backends/node-fs/fileStorageService';

const homes: string[] = [];

async function createAdapter(): Promise<McpOAuthStoreAdapter> {
  const home = await mkdtemp(join(tmpdir(), 'mcp-oauth-lock-'));
  homes.push(home);
  const storage = new FileStorageService(home);
  return new McpOAuthStoreAdapter(new JsonAtomicDocumentStore(storage), storage);
}

afterEach(async () => {
  for (const home of homes.splice(0)) {
    await rm(home, { recursive: true, force: true });
  }
});

describe('McpOAuthStoreAdapter acquireLock', () => {
  it('serializes lock holders for the same server key', async () => {
    const adapter = await createAdapter();
    const release = await adapter.acquireLock('shared-server');
    let secondAcquired = false;
    const second = (async () => {
      const releaseSecond = await adapter.acquireLock('shared-server');
      secondAcquired = true;
      await releaseSecond();
    })();

    await new Promise((resolve) => setTimeout(resolve, 250));
    expect(secondAcquired).toBe(false);

    await release();
    await second;
    expect(secondAcquired).toBe(true);
  });

  it('allows independent server keys to hold locks concurrently', async () => {
    const adapter = await createAdapter();
    const first = await adapter.acquireLock('server-a');
    const second = await adapter.acquireLock('server-b');

    await first();
    await second();
  });
});
