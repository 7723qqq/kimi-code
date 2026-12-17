import { expect, it } from 'bun:test';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

import * as main from '#/index';
import * as lite from '#/lite';

const packageDir = resolve(import.meta.dirname, '..');

it('is re-exported whole by the main entry, which adds only what runs the engine in process and the deprecated exports', () => {
  const mainExports = new Map(Object.entries(main));
  const mainOnly = [...mainExports.keys()].filter((name) => !(name in lite));
  expect(mainOnly.toSorted()).toEqual([
    'KimiConfigRpcClient',
    'KimiForCodingProvider',
    'SDKRpcClientV2',
    'SECONDARY_DERIVED_MODEL_ALIAS',
    'createKimiConfigRpc',
    'createKimiHarness',
  ]);
  for (const [name, value] of Object.entries(lite)) expect(mainExports.get(name)).toBe(value);
});

interface EngineRegistrationOrder {
  readonly events: string[];
  readonly configSections: string[];
  readonly scopedServices: string[];
  readonly providerDefinitions: string[];
}

const REGISTRATION_ORDER_PROBE = `
const target = process.argv[1];
await import(target);
const [{ EVENT2_REGISTRY }, { getConfigSectionContributions }, { getScopedServiceDescriptors }, { listProviderDefinitions }] =
  await Promise.all([
    import('@moonshot-ai/agent-core-v2/app/event/event2'),
    import('@moonshot-ai/agent-core-v2/app/config/configSectionContributions'),
    import('@moonshot-ai/agent-core-v2/_base/di/scope'),
    import('@moonshot-ai/agent-core-v2/features/providerCatalog/catalog/provider/provider-definition'),
  ]);
console.log(JSON.stringify({
  events: [...EVENT2_REGISTRY.keys()],
  configSections: getConfigSectionContributions().map((contribution) => contribution.domain),
  scopedServices: (['app', 'session', 'agent']).flatMap((scope) =>
    getScopedServiceDescriptors(scope).map((entry) => scope + ':' + String(entry.id)),
  ),
  providerDefinitions: listProviderDefinitions().map((definition) => definition.id),
}));
`;

function engineRegistrationOrder(target: string): EngineRegistrationOrder {
  const result = Bun.spawnSync([process.execPath, '-e', REGISTRATION_ORDER_PROBE, target], {
    cwd: packageDir,
    env: { ...process.env, KIMI_LOG_LEVEL: 'off' },
  });
  if (result.exitCode !== 0) {
    throw new Error(
      `registration probe failed for ${target} (exit ${String(result.exitCode)}): ${new TextDecoder().decode(result.stderr)}`,
    );
  }
  return JSON.parse(new TextDecoder().decode(result.stdout)) as EngineRegistrationOrder;
}

it('loads the engine root before its own modules, so the engine registers in the same order as when the root is loaded alone', () => {
  const mainEntryPath = pathToFileURL(resolve(packageDir, 'src', 'index.ts')).href;
  const rootAlone = engineRegistrationOrder('@moonshot-ai/agent-core-v2');
  const mainEntry = engineRegistrationOrder(mainEntryPath);
  expect(rootAlone.events.length).toBeGreaterThan(0);
  expect(mainEntry).toEqual(rootAlone);
}, 30_000);
