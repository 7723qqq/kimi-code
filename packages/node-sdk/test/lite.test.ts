import { expect, it, mock } from 'bun:test';

void mock.module('@moonshot-ai/agent-core-v2', () => {
  throw new Error('@moonshot-ai/kimi-code-sdk/lite loaded the agent-core-v2 root entry');
});

it('loads without the agent-core-v2 root entry, so callers that only need errors, logging, config or catalogs skip the engine', async () => {
  const lite = await import('#/lite');
  expect(lite.ErrorCodes.CONFIG_INVALID).toBe('config.invalid');
  expect(typeof lite.resolveKimiHome).toBe('function');
});

it('registers no config sections or scoped services, so loading it before the engine root does not move them in the engine registration order', async () => {
  await import('#/lite');
  const [{ getConfigSectionContributions }, { getScopedServiceDescriptors }] = await Promise.all([
    import('@moonshot-ai/agent-core-v2/app/config/configSectionContributions'),
    import('@moonshot-ai/agent-core-v2/_base/di/scope'),
  ]);
  expect(getConfigSectionContributions()).toEqual([]);
  expect(['app', 'session', 'agent'].flatMap((scope) => getScopedServiceDescriptors(scope))).toEqual([]);
});
