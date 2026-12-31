import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';

import { KIMI_REGION_MARKER_FILENAME } from '@moonshot-ai/agent-core-v2/features/serviceRegion/resolve';
import { kapFixtures, type KapFixtures } from '@moonshot-ai/testkit/bun';
import { expect, test as base } from 'bun:test';

import { startServer, type RunningServer } from '../src/start';
import { PRODUCT_DEFAULT_READ_MODEL } from './helpers/readModel';

const test = base.extend<KapFixtures<RunningServer>>(kapFixtures({
  startServer,
  env: {
    ...PRODUCT_DEFAULT_READ_MODEL,
    KIMI_CODE_REGION_MARKER: 'on',
    KIMI_CODE_EDGE_LLM_MODE: 'off',
    KIMI_CODE_EDGE_LLM_ENABLED: 'false',
  },
}));

test('GET /oauth/region reports the install region from the server data directory', async ({ kap }) => {
  const marker = join(kap.home.dataDir, KIMI_REGION_MARKER_FILENAME);
  for (const region of ['global', 'mainland-cn']) {
    await writeFile(marker, region + '\n');
    await kap.restart();
    expect(await kap.rest.get('/api/v1/oauth/region')).toEqual({ region });
  }
});
