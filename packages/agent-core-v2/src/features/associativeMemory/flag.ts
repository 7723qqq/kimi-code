import { type FlagDefinitionInput, registerFlagDefinition } from '#/app/flag/flagRegistry';

export const ASSOCIATIVE_MEMORY_FLAG_ID = 'associative_memory';
export const ASSOCIATIVE_MEMORY_FLAG_ENV = 'KIMI_CODE_EXPERIMENTAL_ASSOCIATIVE_MEMORY';

export const associativeMemoryFlag: FlagDefinitionInput = {
  id: ASSOCIATIVE_MEMORY_FLAG_ID,
  title: 'Associative memory',
  description:
    'Encode experience into atoms, learn weighted associations, and inject related memories on each turn.',
  env: ASSOCIATIVE_MEMORY_FLAG_ENV,
  stages: {
    tui: 'experimental',
    desktop: 'experimental',
    web: 'experimental',
  },
};

registerFlagDefinition(associativeMemoryFlag);

export const ASSOCIATIVE_MEMORY_PREFETCH_FLAG_ID = 'associative_memory_prefetch';

registerFlagDefinition({
  id: ASSOCIATIVE_MEMORY_PREFETCH_FLAG_ID,
  title: 'Predictive memory prefetch',
  description: 'Prepare a local query embedding for the next predicted prompt while idle.',
  env: 'KIMI_CODE_EXPERIMENTAL_ASSOCIATIVE_MEMORY_PREFETCH',
  stages: { tui: 'experimental', desktop: 'experimental', web: 'experimental' },
  effectTiming: 'immediate',
});
