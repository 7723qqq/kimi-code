import { describe, expect, it, mock } from 'bun:test';

import { SessionEventHandler } from '#/tui/controllers/session-event-handler';
import { getBuiltInPalette } from '#/tui/theme';

function makeHost() {
  const host = {
    state: {
      appState: {
        sessionId: 's1',
        streamingPhase: 'waiting',
        isCompacting: true,
        model: 'kimi-model',
        permissionMode: 'auto',
      },
      queuedMessages: [],
      queuedMessageDispatchPending: false,
      theme: { palette: getBuiltInPalette('dark') },
      toolOutputExpanded: false,
      todoPanel: { getTodos: mock(() => []) },
      transcriptContainer: { addChild: mock() },
      ui: { requestRender: mock() },
    },
    session: { id: 's1' },
    aborted: false,
    sessionEventUnsubscribe: undefined,
    streamingUI: {
      setTurnId: mock(),
      flushNow: mock(),
      resetToolUi: mock(),
      clearNotifyPanel: mock(),
      markNotifyPanelEnded: mock(),
      finalizeTurn: mock(),
      resumeContinuation: mock(),
      hasActiveTurn: mock(() => false),
      hasThinkingDraft: mock(() => false),
      flushThinkingToTranscript: mock(),
      appendAssistantDelta: mock(),
      addOutputTokens: mock(),
      resetPendingOutputTokens: mock(),
      scheduleFlush: mock(),
      beginCompaction: mock(),
      endCompaction: mock(),
      cancelCompaction: mock(),
    },
    requireSession: mock(),
    setAppState: mock((patch: Record<string, unknown>) =>
      Object.assign(host.state.appState, patch),
    ),
    patchLivePane: mock(),
    resetLivePane: mock(),
    showError: mock(),
    showStatus: mock(),
    showNotice: mock(),
    track: mock(),
    recordSessionActivity: mock(),
    noteStepUsage: mock(),
    noteCompactionFinished: mock(),
    mountEditorReplacement: mock(),
    restoreEditor: mock(),
    restoreInputText: mock(),
    appendTranscriptEntry: mock(),
    sendNormalUserInput: mock(),
    sendQueuedMessage: mock(),
    shiftQueuedMessage: mock(),
    btwPanelController: { routeEvent: mock(() => false) },
    surveyController: { notifyCompactionFinished: mock() },
    tasksBrowserController: {},
    updateQueueDisplay: mock(),
    drainQueueIfIdle: mock(),
  };
  return { host: host as any };
}

const compactionCompleted = {
  type: 'compaction.completed',
  sessionId: 's1',
  agentId: 'main',
  result: { summary: 'summary', tokensBefore: 100, tokensAfter: 10, compactedCount: 1 },
} as const;

const compactionCancelled = {
  type: 'compaction.cancelled',
  sessionId: 's1',
  agentId: 'main',
} as const;

describe('SessionEventHandler compaction cache bookkeeping', () => {
  it('records activity and resets the cache-break baseline after a completed compaction', () => {
    const { host } = makeHost();
    const handler = new SessionEventHandler(host);
    handler.handleEvent(compactionCompleted, mock());
    expect(host.recordSessionActivity).toHaveBeenCalledTimes(1);
    expect(host.noteCompactionFinished).toHaveBeenCalledTimes(1);
  });

  it('refreshes context tokens and the footer ratio on completion alone, and keeps them on cancel', () => {
    const { host } = makeHost();
    const state = host.state.appState;
    Object.assign(state, { contextTokens: 315_000, maxContextTokens: 977_000, contextUsage: 315 / 977 });
    const handler = new SessionEventHandler(host);
    handler.handleEvent(compactionCancelled, mock());
    expect(state.contextTokens).toBe(315_000);
    handler.handleEvent({
      ...compactionCompleted,
      result: { ...compactionCompleted.result, tokensBefore: 315_000, tokensAfter: 21_000 },
    }, mock());
    expect(state.contextTokens).toBe(21_000);
    expect(state.contextUsage).toBeCloseTo(21 / 977);
    expect(state.maxContextTokens).toBe(977_000);
  });

  it('keeps both baselines after a cancelled compaction (context was not cut)', () => {
    const { host } = makeHost();
    const handler = new SessionEventHandler(host);
    handler.handleEvent(compactionCancelled, mock());
    expect(host.noteCompactionFinished).not.toHaveBeenCalled();
    expect(host.recordSessionActivity).not.toHaveBeenCalled();
  });

  it('tracks a scheduled compaction and resumes idle continuation when it clears', () => {
    const { host } = makeHost();
    host.state.appState.isCompacting = false;
    const handler = new SessionEventHandler(host);
    const sendQueued = mock();

    handler.handleEvent(
      {
        type: 'compaction.schedule_changed',
        sessionId: 's1',
        agentId: 'main',
        promptId: 'compact-1',
        instruction: 'keep the plan',
      },
      sendQueued,
    );
    expect(host.state.scheduledCompaction).toEqual({
      promptId: 'compact-1',
      instruction: 'keep the plan',
    });
    expect(host.updateQueueDisplay).toHaveBeenCalledTimes(1);
    expect(host.streamingUI.resumeContinuation).not.toHaveBeenCalled();

    handler.handleEvent(
      {
        type: 'compaction.schedule_changed',
        sessionId: 's1',
        agentId: 'main',
      },
      sendQueued,
    );
    expect(host.state.scheduledCompaction).toBeUndefined();
    expect(host.updateQueueDisplay).toHaveBeenCalledTimes(2);
    expect(host.streamingUI.resumeContinuation).toHaveBeenCalledWith(sendQueued);
    expect(host.drainQueueIfIdle).toHaveBeenCalled();
  });
});
