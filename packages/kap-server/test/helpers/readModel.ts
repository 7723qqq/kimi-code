import {
  drainSessionIndexMirror,
  drainSessionMetadataWrites,
  ISessionIndex,
  ISessionIndexMirror,
  PERSISTENCE_MINIDB_READMODEL_ENV,
} from '@moonshot-ai/agent-core-v2';
import { expect } from 'bun:test';

import type { RunningServer } from '../../src/start';
import { waitForAssertion } from './waitFor';

export const PRODUCT_DEFAULT_READ_MODEL: Readonly<Record<string, undefined>> = {
  [PERSISTENCE_MINIDB_READMODEL_ENV]: undefined,
};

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
