import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { ConversationTurnHeader } from '@moonshot-ai/app-core/conversation';
import { initClientApi, resetClientApi } from '../src/client/api';
import { usePromptPrediction } from '../src/composables/usePromptPrediction';
import { configStore } from '../src/stores/config';
import { modeStore } from '../src/stores/mode';
import { sessionsStore } from '../src/stores/sessions';
import { createFakeKimiWebApi } from '../src/testing/fakeKimiWebApi';

const SID = 's1';
const predictNextPrompt = vi.fn(async () => 'next step');

function completedTurn(ordinal: number, turnNumber?: number): ConversationTurnHeader {
  return {
    turn_id: `t${ordinal}`,
    ordinal,
    ...(turnNumber === undefined ? {} : { turn_number: turnNumber }),
    kind: 'agent',
    status: 'ended',
    outcome: 'completed',
    started_at: new Date(Date.now() - 1000).toISOString(),
    ended_at: new Date().toISOString(),
    steps: [],
  };
}

let stopObserving: (() => void) | undefined;

beforeEach(() => {
  vi.stubGlobal('document', { visibilityState: 'visible', hasFocus: () => true });
  initClientApi(createFakeKimiWebApi({ predictNextPrompt }));
  configStore().config = { providers: {}, promptPrediction: { enabled: true } } as never;
  sessionsStore().setActiveSessionId(SID);
});

afterEach(() => {
  stopObserving?.();
  stopObserving = undefined;
  const { handlePredictionTurnsRemoved } = usePromptPrediction();
  handlePredictionTurnsRemoved(SID, ['t0', 't1']);
  modeStore().setPlanMode(false);
  configStore().resetConfig();
  sessionsStore().setActiveSessionId(undefined);
  resetClientApi();
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

describe('usePromptPrediction', () => {
  it('returns one shared instance', () => {
    expect(usePromptPrediction()).toBe(usePromptPrediction());
  });

  it('predicts the next prompt after a completed turn in the open chat and hides it in plan mode', async () => {
    const { promptPrediction, promptPredictionHasTurn, reducePredictionTurnEnded, observePromptPrediction } = usePromptPrediction();
    stopObserving = observePromptPrediction();

    reducePredictionTurnEnded(SID, completedTurn(0));

    await vi.waitFor(() => expect(promptPrediction.value?.text).toBe('next step'));
    expect(predictNextPrompt).toHaveBeenCalledWith(SID, { predictionId: expect.any(String) });
    expect(promptPredictionHasTurn.value).toBe(true);

    modeStore().setPlanMode(true);
    expect(promptPrediction.value).toBeNull();
  });

  it('defaults to enabled without config and respects promptPrediction.enabled = false', async () => {
    const { promptPrediction, reducePredictionTurnEnded, observePromptPrediction } = usePromptPrediction();
    stopObserving = observePromptPrediction();

    configStore().config = { providers: {} } as never;
    reducePredictionTurnEnded(SID, completedTurn(0));
    await vi.waitFor(() => expect(promptPrediction.value?.text).toBe('next step'));

    configStore().config = { providers: {}, promptPrediction: { enabled: false } } as never;
    await vi.waitFor(() => expect(promptPrediction.value).toBeNull());
    predictNextPrompt.mockClear();
    reducePredictionTurnEnded(SID, completedTurn(1));
    expect(predictNextPrompt).not.toHaveBeenCalled();
    expect(promptPrediction.value).toBeNull();
  });

  it('still predicts when the UI ordinal diverges from the engine turn number', async () => {
    const { promptPrediction, reducePredictionTurnEnded, handlePredictionTurnStarted, observePromptPrediction } = usePromptPrediction();
    stopObserving = observePromptPrediction();

    reducePredictionTurnEnded(SID, completedTurn(0, 185));
    await vi.waitFor(() => expect(promptPrediction.value?.text).toBe('next step'));
    expect(predictNextPrompt).toHaveBeenCalledWith(SID, { predictionId: expect.any(String) });
    expect(promptPrediction.value?.turnId).toBe(185);

    handlePredictionTurnStarted(SID);
    expect(promptPrediction.value).toBeNull();

    reducePredictionTurnEnded(SID, completedTurn(1, 0));
    await vi.waitFor(() => expect(promptPrediction.value?.turnId).toBe(0));
    expect(predictNextPrompt).toHaveBeenCalledTimes(2);
  });
});
