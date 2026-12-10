import { ISessionIndex, ISessionIndexMirror } from '@moonshot-ai/agent-core-v2/app/sessionIndex/sessionIndex';
import { drainSessionIndexMirror } from '@moonshot-ai/agent-core-v2/app/sessionIndex/sessionIndexMirrorService';
import { drainSessionMetadataWrites } from '@moonshot-ai/agent-core-v2/session/sessionMetadata/sessionMetadataService';
import { expect } from 'bun:test';

import type { RunningServer } from '../../src/start';
import { waitForAssertion } from './waitFor';

interface SessionIndexFlights {
  readonly primaryRefreshTail?: Promise<void>;
  readonly prepareFlight?: Promise<unknown>;
  readonly projectFlight?: Promise<void>;
  readonly reconcileFlight?: Promise<unknown>;
}

export async function settleSessionIndexReadModel(server: RunningServer): Promise<void> {
  const { accessor } = server.core;
  const index = accessor.get(ISessionIndex) as unknown as SessionIndexFlights;
  const mirror = accessor.get(ISessionIndexMirror);
  await waitForAssertion(
    async () => {
      await index.primaryRefreshTail;
      await Promise.all([index.prepareFlight, index.projectFlight, index.reconcileFlight]);
      await drainSessionMetadataWrites();
      await mirror.drain();
      await drainSessionIndexMirror();
      expect(index.projectFlight).toBeUndefined();
      expect(index.reconcileFlight).toBeUndefined();
      expect(mirror.pending()).toHaveLength(0);
    },
    { timeout: 10_000 },
  );
}
