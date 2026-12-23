import { afterEach, describe, expect, it } from 'vitest';

import { usePromptPipeline } from '../src/composables/usePromptPipeline';
import { promptStore } from '../src/stores/prompt';
import { sessionsStore } from '../src/stores/sessions';

const SID = 's1';

afterEach(() => {
  promptStore().setInFlight(SID, false);
  promptStore().clearQueued(SID);
  sessionsStore().setActiveSessionId(undefined);
});

describe('usePromptPipeline', () => {
  it('shares one pipeline whose backlog follows the open session activity', () => {
    const { promptBacklog } = usePromptPipeline();
    expect(usePromptPipeline()).toBe(usePromptPipeline());
    expect(promptBacklog(SID)).toBe('clear');

    sessionsStore().setActiveSessionId(SID);
    promptStore().setInFlight(SID, true);
    expect(promptBacklog(SID)).toBe('busy');

    promptStore().setInFlight(SID, false);
    expect(promptBacklog(SID)).toBe('clear');
  });
});
