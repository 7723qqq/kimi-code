import { afterAll, afterEach } from 'bun:test';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { isolateProcessEnv } from '@moonshot-ai/testkit/fixtures';

import {
  drainQueryStoreDisposals,
  drainSessionIndexMirror,
  IModelCatalog,
} from '@moonshot-ai/agent-core-v2';

import { startServer } from '../src/start';
import { fakeModelCatalog } from './helpers/fakeModelCatalog';
import { fixedTokenAuth } from './helpers/fixedAuth';
import { TEST_HOST_IDENTITY } from './helpers/hostIdentity';
import { setSharedServer } from './helpers/sharedServer';
import { PRODUCT_DEFAULT_READ_MODEL } from './helpers/readModel';

export const SHARED_SERVER_TOKEN = 'test-token';

const restoreProcessEnv = isolateProcessEnv({
  keep: Object.keys(process.env).filter((key) => key.startsWith('KIMI_TEST_')),
  set: {
    ...PRODUCT_DEFAULT_READ_MODEL,
    KIMI_CODE_EDGE_LLM_MODE: 'off',
    KIMI_CODE_EDGE_LLM_ENABLED: 'false',
  },
});

const sharedHome = await mkdtemp(join(tmpdir(), 'kimi-kap-server-shared-home-'));

const sharedServerHandle = await startServer({
  hostIdentity: TEST_HOST_IDENTITY,
  host: '127.0.0.1',
  port: 0,
  homeDir: sharedHome,
  logLevel: 'silent',
  authTokenService: fixedTokenAuth(SHARED_SERVER_TOKEN),
  seeds: [[IModelCatalog, fakeModelCatalog()]],
});

setSharedServer({
  base: `http://127.0.0.1:${sharedServerHandle.port}`,
  token: SHARED_SERVER_TOKEN,
});

afterEach(async () => {
  await drainSessionIndexMirror();
  await drainQueryStoreDisposals();
});

afterAll(async () => {
  try {
    await sharedServerHandle.close();
    await rm(sharedHome, { recursive: true, force: true, maxRetries: 25, retryDelay: 100 }).catch(
      () => undefined,
    );
  } finally {
    restoreProcessEnv();
  }
});
