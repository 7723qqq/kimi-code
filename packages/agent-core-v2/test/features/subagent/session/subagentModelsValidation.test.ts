import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { SyncDescriptor } from '#/_base/di/descriptors';
import { DisposableStore } from '#/_base/di/lifecycle';
import { TestInstantiationService } from '#/_base/di/test';
import { IConfigService } from '#/app/config/config';
import { SECONDARY_MODEL_SECTION, SUBAGENT_SECTION } from '#/features/subagent/session/configSection';
import { ISessionSubagentModelsValidationService } from '#/features/subagent/session/subagentModelsValidation';
import { SessionSubagentModelsValidationService } from '#/features/subagent/session/subagentModelsValidationService';

import { StubConfigService } from '../../../stubs';

describe('SessionSubagentModelsValidationService', () => {
  let disposables: DisposableStore;
  let ix: TestInstantiationService;

  beforeEach(() => {
    disposables = new DisposableStore();
    ix = disposables.add(new TestInstantiationService());
  });

  afterEach(() => {
    disposables.dispose();
  });

  function setup(configValues: Record<string, unknown>): void {
    ix.stub(IConfigService, new StubConfigService(configValues));
    ix.set(
      ISessionSubagentModelsValidationService,
      new SyncDescriptor(SessionSubagentModelsValidationService),
    );
  }

  function resolve(): unknown {
    try {
      ix.get(ISessionSubagentModelsValidationService);
      return undefined;
    } catch (error) {
      return error;
    }
  }

  it('is a no-op when no secondary_model section is configured', () => {
    setup({});
    expect(resolve()).toBeUndefined();
  });

  it('is a no-op when only the [subagent] timeout is configured', () => {
    setup({ [SUBAGENT_SECTION]: { timeoutMs: 5000 } });
    expect(resolve()).toBeUndefined();
  });

  it('defers secondary_model validation to spawn time rather than blocking session creation', () => {
    setup({
      [SECONDARY_MODEL_SECTION]: {
        models: { 'provider/typo': 'unresolvable at session start' },
      },
    });
    expect(resolve()).toBeUndefined();
  });
});
