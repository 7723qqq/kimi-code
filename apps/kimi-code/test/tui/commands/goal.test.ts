import { afterEach, beforeEach, describe, expect, it, mock, type Mock } from 'bun:test';

import { ErrorCodes, KimiError } from '@moonshot-ai/kimi-code-sdk/lite';

import type { SlashCommandHost } from '#/tui/commands/dispatch';
import {
  dispatchInput,
  goalArgumentCompletions,
  handleGoalCommand,
  parseGoalCommand,
  setExperimentalFeatures,
} from '#/tui/commands/index';
import {
  appendGoalQueueItem,
  moveGoalQueueItem,
  readGoalQueue,
  removeGoalQueueItem,
  updateGoalQueueItem,
} from '#/tui/goal-queue-store';
import { getBuiltInPalette } from '#/tui/theme';
import { permissionModeDescription } from '#/tui/utils/permission-mode';
import { waitForAssertion } from '#test/helpers/waitFor';

void mock.module('#/tui/goal-queue-store', () => ({
  appendGoalQueueItem: mock(async () => ({
    goals: [{ id: 'q1', objective: 'obj', createdAt: '', updatedAt: '' }],
  })),
  readGoalQueue: mock(async () => ({
    goals: [
      { id: 'q1', objective: 'First queued goal', createdAt: '', updatedAt: '' },
      { id: 'q2', objective: 'Second queued goal', createdAt: '', updatedAt: '' },
    ],
  })),
  moveGoalQueueItem: mock(async () => ({
    goals: [
      { id: 'q2', objective: 'Second queued goal', createdAt: '', updatedAt: '' },
      { id: 'q1', objective: 'First queued goal', createdAt: '', updatedAt: '' },
    ],
  })),
  removeGoalQueueItem: mock(async () => ({
    goals: [{ id: 'q2', objective: 'Second queued goal', createdAt: '', updatedAt: '' }],
  })),
  updateGoalQueueItem: mock(async () => ({
    goals: [
      { id: 'q1', objective: 'First queued goal updated', createdAt: '', updatedAt: '' },
      { id: 'q2', objective: 'Second queued goal', createdAt: '', updatedAt: '' },
    ],
  })),
}));

const appendGoalQueueItemMock = appendGoalQueueItem as Mock<typeof appendGoalQueueItem>;
const readGoalQueueMock = readGoalQueue as Mock<typeof readGoalQueue>;
const moveGoalQueueItemMock = moveGoalQueueItem as Mock<typeof moveGoalQueueItem>;
const removeGoalQueueItemMock = removeGoalQueueItem as Mock<typeof removeGoalQueueItem>;
const updateGoalQueueItemMock = updateGoalQueueItem as Mock<typeof updateGoalQueueItem>;

const ENTER = '\r';
const TAB = '\t';
const ESCAPE = '\u001B';
const UP = '\u001B[A';
const DOWN = '\u001B[B';

function fakeSnapshot() {
  return {
    goalId: 'g1',
    objective: 'obj',
    status: 'active' as const,
    turnsUsed: 0,
    tokensUsed: 0,
    wallClockMs: 0,
    budget: {
      tokenBudget: null,
      turnBudget: 20,
      wallClockBudgetMs: null,
      remainingTokens: null,
      remainingTurns: 20,
      remainingWallClockMs: null,
      tokenBudgetReached: false,
      turnBudgetReached: false,
      wallClockBudgetReached: false,
      overBudget: false,
    },
  };
}

function stripAnsi(text: string): string {
  return text.replaceAll(/\u001B\[[0-9;]*m/g, '');
}

function makeHost(
  overrides: {
    model?: string;
    hasSession?: boolean;
    streaming?: boolean;
    permissionMode?: 'manual' | 'auto' | 'yolo';
  } = {},
) {
  const session = {
    setPermission: mock(async () => {}),
    createGoal: mock(async () => fakeSnapshot()),
    getGoal: mock(async (): Promise<{ goal: ReturnType<typeof fakeSnapshot> | null }> => ({
      goal: null,
    })),
    pauseGoal: mock(async () => fakeSnapshot()),
    resumeGoal: mock(async () => fakeSnapshot()),
    cancelGoal: mock(async () => fakeSnapshot()),
    cancel: mock(async () => {}),
  };
  const hasSession = overrides.hasSession ?? true;
  const transcriptContainer = { addChild: mock() };
  const host = {
    state: {
      appState: {
        model: overrides.model ?? 'kimi-model',
        permissionMode: overrides.permissionMode ?? 'auto',
        streamingPhase: overrides.streaming ? 'streaming' : 'idle',
        isCompacting: false,
      },
      editor: { getText: mock(() => '') },
      editorReplacementMounted: false,
      // Present on every real TUIState; the gate reads it directly.
      statusSurface: { hasBlockingRegion: () => false },
      transcriptContainer,
      ui: { requestRender: mock() },
      theme: { palette: getBuiltInPalette('dark') },
    },
    session: hasSession ? session : undefined,
    skillCommandMap: new Map<string, string>(),
    requireSession: () => session,
    setAppState: mock((patch: Record<string, unknown>) =>
      Object.assign(host.state.appState, patch),
    ),
    showError: mock(),
    showStatus: mock(),
    showNotice: mock(),
    // Mirrors the real host contract: appending an entry ends in a repaint.
    appendTranscriptEntry: mock(() => {
      host.state.ui.requestRender();
    }),
    mountEditorReplacement: mock(),
    restoreEditor: mock(),
    restoreInputText: mock(),
    sendNormalUserInput: mock(),
    requestQueuedGoalPromotion: mock(),
    cancelInFlight: mock(),
    track: mock(),
  } as unknown as SlashCommandHost;
  return { host, session };
}

interface TestPicker {
  handleInput(data: string): void;
  render(width: number): string[];
}

function mountedPicker(host: SlashCommandHost): TestPicker {
  const mock = host.mountEditorReplacement as Mock<(...args: any[]) => any>;
  return mock.mock.calls[0]?.[0] as TestPicker;
}

function latestMountedPicker(host: SlashCommandHost): TestPicker {
  const mock = host.mountEditorReplacement as Mock<(...args: any[]) => any>;
  return mock.mock.calls.at(-1)?.[0] as TestPicker;
}

describe('parseGoalCommand', () => {
  it('treats empty and status as status', () => {
    expect(parseGoalCommand('')).toEqual({ kind: 'status' });
    expect(parseGoalCommand('status')).toEqual({ kind: 'status' });
  });

  it('parses control subcommands', () => {
    expect(parseGoalCommand('pause')).toEqual({ kind: 'pause' });
    expect(parseGoalCommand('resume')).toEqual({ kind: 'resume' });
    expect(parseGoalCommand('cancel')).toEqual({ kind: 'cancel' });
  });

  it('treats `clear` as an objective, not a subcommand (cancel is the remove action)', () => {
    expect(parseGoalCommand('clear')).toMatchObject({ kind: 'create', objective: 'clear' });
  });

  it('parses a plain objective', () => {
    expect(parseGoalCommand('Ship feature X')).toMatchObject({
      kind: 'create',
      objective: 'Ship feature X',
      replace: false,
    });
  });

  it('keeps option-looking tokens as part of the objective (no goal flags)', () => {
    // Goal command flags are not parsed after `/goal`; stop conditions go in the
    // objective as natural language, so option-looking text stays objective text.
    expect(parseGoalCommand('--retry-strategy Ship feature X')).toMatchObject({
      kind: 'create',
      objective: '--retry-strategy Ship feature X',
    });
  });

  it('treats text after -- as the objective', () => {
    expect(parseGoalCommand('-- --leading-option is part of the goal')).toMatchObject({
      kind: 'create',
      objective: '--leading-option is part of the goal',
    });
    expect(parseGoalCommand('-- cancel')).toMatchObject({ kind: 'create', objective: 'cancel' });
  });

  it('parses replace as the first argument', () => {
    expect(parseGoalCommand('replace Ship feature Y')).toMatchObject({
      kind: 'create',
      objective: 'Ship feature Y',
      replace: true,
    });
  });

  it('parses next as an upcoming-goal command', () => {
    expect(parseGoalCommand('next Ship release notes')).toEqual({
      kind: 'next-add',
      objective: 'Ship release notes',
    });
    expect(parseGoalCommand('next manage')).toEqual({ kind: 'next-manage' });
    expect(parseGoalCommand('next -- manage release notes')).toEqual({
      kind: 'next-add',
      objective: 'manage release notes',
    });
  });

  it('parses a trailing --done completion criterion clause', () => {
    expect(parseGoalCommand('Ship feature X --done the test suite passes')).toEqual({
      kind: 'create',
      objective: 'Ship feature X',
      replace: false,
      completionCriterion: 'the test suite passes',
    });
    expect(parseGoalCommand('replace Ship feature Y --done the build is green')).toEqual({
      kind: 'create',
      objective: 'Ship feature Y',
      replace: true,
      completionCriterion: 'the build is green',
    });
    expect(parseGoalCommand('next Ship release notes --done the changelog is published')).toEqual({
      kind: 'next-add',
      objective: 'Ship release notes',
      completionCriterion: 'the changelog is published',
    });
  });

  it('rejects an empty or over-long --done completion criterion', () => {
    expect(parseGoalCommand('Ship feature X --done')).toMatchObject({
      kind: 'error',
      severity: 'hint',
    });
    expect(parseGoalCommand(`Ship feature X --done ${'c'.repeat(4001)}`)).toMatchObject({
      kind: 'error',
      restoreInput: true,
    });
  });

  it('shows a hint for /goal next without an objective', () => {
    expect(parseGoalCommand('next')).toEqual({
      kind: 'error',
      severity: 'hint',
      message:
        'Provide an upcoming goal objective, e.g. `/goal next Ship feature X`, or use `/goal next manage`.',
    });
  });

  it('rejects objectives longer than 4000 characters', () => {
    expect(parseGoalCommand('x'.repeat(4001))).toMatchObject({ kind: 'error' });
  });
});

describe('handleGoalCommand', () => {
  let host: SlashCommandHost;
  let session: ReturnType<typeof makeHost>['session'];

  beforeEach(() => {
    const made = makeHost();
    host = made.host;
    session = made.session;
    appendGoalQueueItemMock.mockClear();
    readGoalQueueMock.mockClear();
    moveGoalQueueItemMock.mockClear();
    removeGoalQueueItemMock.mockClear();
    updateGoalQueueItemMock.mockClear();
  });

  it('/goal calls getGoal and does not send input', async () => {
    await handleGoalCommand(host, '');
    expect(session.getGoal).toHaveBeenCalledTimes(1);
    expect(host.track).toHaveBeenCalledWith('goal_status', { status: 'none' });
    expect(host.sendNormalUserInput).not.toHaveBeenCalled();
  });

  it('/goal status calls getGoal and does not send input', async () => {
    await handleGoalCommand(host, 'status');
    expect(session.getGoal).toHaveBeenCalledTimes(1);
    expect(host.sendNormalUserInput).not.toHaveBeenCalled();
  });

  it('/goal <objective> creates a goal and sends the objective as input', async () => {
    await handleGoalCommand(host, 'Ship feature X');
    expect(session.createGoal).toHaveBeenCalledWith(
      expect.objectContaining({ objective: 'Ship feature X', replace: false }),
    );
    expect(host.sendNormalUserInput).toHaveBeenCalledWith('Ship feature X');
    expect(host.sendNormalUserInput).not.toHaveBeenCalledWith('/goal Ship feature X');
  });

  it('/goal <objective> --done <criterion> creates the goal with the criterion', async () => {
    await handleGoalCommand(host, 'Ship feature X --done the test suite passes');
    expect(session.createGoal).toHaveBeenCalledWith(
      expect.objectContaining({
        objective: 'Ship feature X',
        replace: false,
        completionCriterion: 'the test suite passes',
      }),
    );
    expect(host.sendNormalUserInput).toHaveBeenCalledWith('Ship feature X');
  });

  it('/goal <objective> keeps the sendNormalUserInput host receiver', async () => {
    const calls: Array<{ receiver: unknown; text: string }> = [];
    host.sendNormalUserInput = function (this: unknown, text: string): void {
      calls.push({ receiver: this, text });
    };

    await handleGoalCommand(host, 'Ship feature X');

    expect(calls).toEqual([{ receiver: host, text: 'Ship feature X' }]);
  });

  it('asks before starting a goal in Manual mode', async () => {
    const { host: manualHost, session: s } = makeHost({ permissionMode: 'manual' });

    await handleGoalCommand(manualHost, 'Ship feature X');

    expect(manualHost.mountEditorReplacement).toHaveBeenCalledTimes(1);
    expect(s.createGoal).not.toHaveBeenCalled();
    expect(manualHost.sendNormalUserInput).not.toHaveBeenCalled();
    const text = stripAnsi(mountedPicker(manualHost).render(80).join('\n'));
    expect(text).toContain('Always Ask mode is not suitable for unattended goal work');
    expect(text).toContain('Return to the input box with your goal command');
  });

  it('keeps Always Ask when confirming a Manual-mode goal start', async () => {
    const { host: manualHost, session: s } = makeHost({ permissionMode: 'manual' });

    await handleGoalCommand(manualHost, 'Ship feature X');
    mountedPicker(manualHost).handleInput(ENTER);

    await waitForAssertion(() => {
      expect(s.createGoal).toHaveBeenCalledWith(
        expect.objectContaining({ objective: 'Ship feature X' }),
      );
    });
    expect(s.setPermission).not.toHaveBeenCalled();
    expect(manualHost.setAppState).not.toHaveBeenCalledWith({ permissionMode: 'auto' });
    expect(manualHost.showNotice).not.toHaveBeenCalledWith('Permission mode: Never Ask');
    expect(manualHost.showStatus).not.toHaveBeenCalledWith(
      permissionModeDescription('auto'),
      'warning',
    );
    expect(manualHost.sendNormalUserInput).toHaveBeenCalledWith('Ship feature X');
  });

  it('still switches to Auto when the cursor is moved there first', async () => {
    const { host: manualHost, session: s } = makeHost({ permissionMode: 'manual' });

    await handleGoalCommand(manualHost, 'Ship feature X');
    const picker = mountedPicker(manualHost);
    picker.handleInput(UP);
    picker.handleInput(UP);
    picker.handleInput(ENTER);

    await waitForAssertion(() => {
      expect(s.createGoal).toHaveBeenCalledWith(
        expect.objectContaining({ objective: 'Ship feature X' }),
      );
    });
    expect(s.setPermission).toHaveBeenCalledWith('auto');
    expect(manualHost.showNotice).toHaveBeenCalledWith('Permission mode: Never Ask');
    expect(manualHost.sendNormalUserInput).toHaveBeenCalledWith('Ship feature X');
  });

  it('can start a Manual-mode goal without changing permission', async () => {
    const { host: manualHost, session: s } = makeHost({ permissionMode: 'manual' });

    await handleGoalCommand(manualHost, 'Ship feature X');
    const picker = mountedPicker(manualHost);
    picker.handleInput(ENTER);

    await waitForAssertion(() => {
      expect(s.createGoal).toHaveBeenCalledWith(
        expect.objectContaining({ objective: 'Ship feature X' }),
      );
    });
    expect(s.setPermission).not.toHaveBeenCalled();
    expect(manualHost.showNotice).not.toHaveBeenCalled();
    expect(manualHost.showStatus).not.toHaveBeenCalledWith(
      permissionModeDescription('auto'),
      'warning',
    );
    expect(manualHost.sendNormalUserInput).toHaveBeenCalledWith('Ship feature X');
  });

  it('can switch to YOLO when starting a Manual-mode goal', async () => {
    const { host: manualHost, session: s } = makeHost({ permissionMode: 'manual' });

    await handleGoalCommand(manualHost, 'Ship feature X');
    const picker = mountedPicker(manualHost);
    picker.handleInput(UP);
    picker.handleInput(ENTER);

    await waitForAssertion(() => {
      expect(s.createGoal).toHaveBeenCalledWith(
        expect.objectContaining({ objective: 'Ship feature X' }),
      );
    });
    expect(s.setPermission).toHaveBeenCalledWith('yolo');
    expect(manualHost.setAppState).toHaveBeenCalledWith({ permissionMode: 'yolo' });
    expect(manualHost.showNotice).toHaveBeenCalledWith('Permission mode: Ask When Needed');
    expect(manualHost.showStatus).toHaveBeenCalledWith(
      permissionModeDescription('yolo'),
      'warning',
    );
  });

  it('restores the previous permission mode when the goal fails to start', async () => {
    const { host: manualHost, session: s } = makeHost({ permissionMode: 'manual' });
    s.createGoal = mock(async () => {
      throw new KimiError(ErrorCodes.GOAL_ALREADY_EXISTS, 'A goal already exists');
    });

    await handleGoalCommand(manualHost, 'Ship feature X');
    const picker = mountedPicker(manualHost);
    picker.handleInput(UP);
    picker.handleInput(ENTER);

    await waitForAssertion(() => {
      // Switched to YOLO to run the goal, then restored to Manual on failure.
      expect(s.setPermission).toHaveBeenLastCalledWith('manual');
    });
    expect(s.setPermission).toHaveBeenCalledWith('yolo');
    expect(manualHost.setAppState).toHaveBeenLastCalledWith({ permissionMode: 'manual' });
    // The permissive-mode notice is deferred until the goal starts, so a failed
    // start leaves no stale notice behind.
    expect(manualHost.showNotice).not.toHaveBeenCalled();
    expect(manualHost.showStatus).not.toHaveBeenCalledWith(
      permissionModeDescription('yolo'),
      'warning',
    );
  });

  it('returns the command to the input box when a Manual-mode goal start is cancelled', async () => {
    const { host: manualHost, session: s } = makeHost({ permissionMode: 'manual' });

    await handleGoalCommand(manualHost, 'Ship feature X');
    mountedPicker(manualHost).handleInput(ESCAPE);

    expect(manualHost.restoreInputText).toHaveBeenCalledWith('/goal Ship feature X');
    expect(manualHost.showStatus).toHaveBeenCalledWith('Goal not started.');
    expect(s.createGoal).not.toHaveBeenCalled();
  });

  it('returns the command to the input box when Do not start is selected', async () => {
    const { host: manualHost, session: s } = makeHost({ permissionMode: 'manual' });

    await handleGoalCommand(manualHost, 'replace Ship feature Y');
    const picker = mountedPicker(manualHost);
    picker.handleInput(DOWN);
    picker.handleInput(DOWN);
    picker.handleInput(DOWN);
    picker.handleInput(ENTER);

    expect(manualHost.restoreInputText).toHaveBeenCalledWith('/goal replace Ship feature Y');
    expect(s.createGoal).not.toHaveBeenCalled();
  });

  it('asks before starting a goal in YOLO mode', async () => {
    const { host: yoloHost, session: s } = makeHost({ permissionMode: 'yolo' });

    await handleGoalCommand(yoloHost, 'Ship feature X');

    expect(yoloHost.mountEditorReplacement).toHaveBeenCalledTimes(1);
    expect(s.createGoal).not.toHaveBeenCalled();
    expect(yoloHost.sendNormalUserInput).not.toHaveBeenCalled();
    const text = stripAnsi(mountedPicker(yoloHost).render(80).join('\n'));
    expect(text).toContain('Ask When Needed mode can still stop for questions');
    expect(text).toContain('Keep Ask When Needed and start');
    expect(text).not.toContain('Start in Always Ask');
  });

  it('switches to Auto when the YOLO-mode prompt is moved up first', async () => {
    const { host: yoloHost, session: s } = makeHost({ permissionMode: 'yolo' });

    await handleGoalCommand(yoloHost, 'Ship feature X');
    const picker = mountedPicker(yoloHost);
    picker.handleInput(UP);
    picker.handleInput(ENTER);

    await waitForAssertion(() => {
      expect(s.createGoal).toHaveBeenCalledWith(
        expect.objectContaining({ objective: 'Ship feature X' }),
      );
    });
    expect(s.setPermission).toHaveBeenCalledWith('auto');
    expect(yoloHost.setAppState).toHaveBeenCalledWith({ permissionMode: 'auto' });
    expect(yoloHost.sendNormalUserInput).toHaveBeenCalledWith('Ship feature X');
  });

  it('can keep YOLO when starting a YOLO-mode goal', async () => {
    const { host: yoloHost, session: s } = makeHost({ permissionMode: 'yolo' });

    await handleGoalCommand(yoloHost, 'Ship feature X');
    const picker = mountedPicker(yoloHost);
    picker.handleInput(ENTER);

    await waitForAssertion(() => {
      expect(s.createGoal).toHaveBeenCalledWith(
        expect.objectContaining({ objective: 'Ship feature X' }),
      );
    });
    expect(s.setPermission).not.toHaveBeenCalled();
    expect(yoloHost.sendNormalUserInput).toHaveBeenCalledWith('Ship feature X');
  });

  it('returns the command to the input box when a YOLO-mode goal start is cancelled', async () => {
    const { host: yoloHost, session: s } = makeHost({ permissionMode: 'yolo' });

    await handleGoalCommand(yoloHost, 'replace Ship feature Y');
    const picker = mountedPicker(yoloHost);
    picker.handleInput(DOWN);
    picker.handleInput(DOWN);
    picker.handleInput(ENTER);

    expect(yoloHost.restoreInputText).toHaveBeenCalledWith('/goal replace Ship feature Y');
    expect(s.createGoal).not.toHaveBeenCalled();
  });

  it('does not pass budget limits (flags were removed)', async () => {
    await handleGoalCommand(host, 'Ship feature X');
    const arg = (session.createGoal as Mock<(...args: any[]) => any>).mock.calls[0]?.[0] as Record<
      string,
      unknown
    >;
    expect(arg).not.toHaveProperty('budgetLimits');
  });

  it('rejects too-long objectives before any SDK call', async () => {
    await handleGoalCommand(host, 'x'.repeat(4001));
    expect(host.showError).toHaveBeenCalled();
    expect(session.createGoal).not.toHaveBeenCalled();
  });

  it('/goal replace passes replace: true', async () => {
    await handleGoalCommand(host, 'replace Ship feature Y');
    expect(session.createGoal).toHaveBeenCalledWith(
      expect.objectContaining({ objective: 'Ship feature Y', replace: true }),
    );
  });

  it('/goal next queues an upcoming goal and does not send it to the agent', async () => {
    session.getGoal.mockResolvedValueOnce({ goal: fakeSnapshot() });

    await handleGoalCommand(host, 'next Ship release notes');

    expect(session.getGoal).toHaveBeenCalledTimes(1);
    expect(appendGoalQueueItem).toHaveBeenCalledWith(session, {
      objective: 'Ship release notes',
    });
    expect(host.track).toHaveBeenCalledWith('goal_queue_append');
    expect(host.showStatus).not.toHaveBeenCalledWith(
      'Upcoming goal added. It will start after the current goal is complete.',
    );
    const append = host.appendTranscriptEntry as Mock<(...args: any[]) => any>;
    const message = append.mock.calls[0]?.[1] as { render(width: number): string[] };
    expect(stripAnsi(message.render(80).join('\n'))).toBe(
      '\n● Upcoming goal added. It will start after the current goal is complete.',
    );
    expect(host.state.ui.requestRender).toHaveBeenCalled();
    expect(host.sendNormalUserInput).not.toHaveBeenCalled();
    expect(session.createGoal).not.toHaveBeenCalled();
  });

  it('/goal next starts immediately when there is no current goal', async () => {
    await handleGoalCommand(host, 'next Ship release notes');

    expect(session.getGoal).toHaveBeenCalledTimes(1);
    expect(appendGoalQueueItem).not.toHaveBeenCalled();
    expect(session.createGoal).toHaveBeenCalledWith(
      expect.objectContaining({ objective: 'Ship release notes', replace: false }),
    );
    expect(host.showStatus).toHaveBeenCalledWith('No active goal. Starting this goal now.');
    expect(host.sendNormalUserInput).toHaveBeenCalledWith('Ship release notes');
  });

  it('/goal next queues instead of starting immediately while streaming with no current goal', async () => {
    const { host: streamingHost, session: s } = makeHost({ streaming: true });

    await handleGoalCommand(streamingHost, 'next Ship release notes');

    expect(s.getGoal).toHaveBeenCalledTimes(1);
    expect(appendGoalQueueItem).toHaveBeenCalledWith(s, {
      objective: 'Ship release notes',
    });
    expect(streamingHost.requestQueuedGoalPromotion).toHaveBeenCalledTimes(1);
    expect(s.createGoal).not.toHaveBeenCalled();
    expect(streamingHost.sendNormalUserInput).not.toHaveBeenCalled();
  });

  it('/goal next follows the normal goal-start prompt when there is no current goal', async () => {
    const { host: manualHost, session: s } = makeHost({ permissionMode: 'manual' });

    await handleGoalCommand(manualHost, 'next Ship release notes');

    expect(s.getGoal).toHaveBeenCalledTimes(1);
    expect(appendGoalQueueItem).not.toHaveBeenCalled();
    expect(manualHost.mountEditorReplacement).toHaveBeenCalledTimes(1);
    expect(s.createGoal).not.toHaveBeenCalled();

    mountedPicker(manualHost).handleInput(ESCAPE);
    expect(manualHost.restoreInputText).toHaveBeenCalledWith('/goal next Ship release notes');
  });

  it('/goal next does not require a configured model when queueing after a current goal', async () => {
    const { host: noModelHost, session: s } = makeHost({ model: '' });
    s.getGoal.mockResolvedValueOnce({ goal: fakeSnapshot() });

    await handleGoalCommand(noModelHost, 'next Ship release notes');

    expect(appendGoalQueueItem).toHaveBeenCalledWith(s, {
      objective: 'Ship release notes',
    });
    expect(noModelHost.showError).not.toHaveBeenCalled();
  });

  it('/goal next requires a configured model when it starts immediately', async () => {
    const { host: noModelHost, session: s } = makeHost({ model: '' });

    await handleGoalCommand(noModelHost, 'next Ship release notes');

    expect(s.getGoal).toHaveBeenCalledTimes(1);
    expect(appendGoalQueueItem).not.toHaveBeenCalled();
    expect(s.createGoal).not.toHaveBeenCalled();
    expect(noModelHost.showError).toHaveBeenCalled();
  });

  it('/goal next manage opens the upcoming goal manager without sending input', async () => {
    await handleGoalCommand(host, 'next manage');

    expect(readGoalQueue).toHaveBeenCalledWith(session);
    expect(host.track).toHaveBeenCalledWith('goal_queue_manage');
    expect(host.mountEditorReplacement).toHaveBeenCalledTimes(1);
    const text = stripAnsi(mountedPicker(host).render(100).join('\n'));
    expect(text).toContain('Upcoming goals');
    expect(text).toContain('First queued goal');
    expect(text).toContain('Second queued goal');
    expect(host.sendNormalUserInput).not.toHaveBeenCalled();
    expect(session.createGoal).not.toHaveBeenCalled();
  });

  it('/goal next manage reorders goals through the queue store', async () => {
    await handleGoalCommand(host, 'next manage');
    const manager = mountedPicker(host);

    manager.handleInput(DOWN);
    manager.handleInput(' ');
    manager.handleInput(UP);

    await waitForAssertion(() => {
      expect(moveGoalQueueItem).toHaveBeenCalledWith(session, {
        goalId: 'q2',
        direction: 'up',
      });
    });
  });

  it('/goal next manage removes goals through the queue store', async () => {
    await handleGoalCommand(host, 'next manage');

    mountedPicker(host).handleInput('d');

    await waitForAssertion(() => {
      expect(removeGoalQueueItem).toHaveBeenCalledWith(session, { goalId: 'q1' });
    });
  });

  it('/goal next manage edits goals through the queue store', async () => {
    await handleGoalCommand(host, 'next manage');

    mountedPicker(host).handleInput('e');
    await waitForAssertion(() => {
      expect(host.mountEditorReplacement).toHaveBeenCalledTimes(2);
    });
    const editDialog = latestMountedPicker(host);
    editDialog.handleInput(' updated');
    editDialog.handleInput(ENTER);

    await waitForAssertion(() => {
      expect(updateGoalQueueItem).toHaveBeenCalledWith(session, {
        goalId: 'q1',
        objective: 'First queued goal updated',
      });
    });
  });

  it('/goal next manage edits the completion criterion through the queue store', async () => {
    await handleGoalCommand(host, 'next manage');

    mountedPicker(host).handleInput('e');
    await waitForAssertion(() => {
      expect(host.mountEditorReplacement).toHaveBeenCalledTimes(2);
    });
    const editDialog = latestMountedPicker(host);
    editDialog.handleInput(TAB);
    editDialog.handleInput('the test suite passes');
    editDialog.handleInput(ENTER);

    await waitForAssertion(() => {
      expect(updateGoalQueueItem).toHaveBeenCalledWith(session, {
        goalId: 'q1',
        objective: 'First queued goal',
        completionCriterion: 'the test suite passes',
      });
    });
  });

  it('surfaces duplicate-goal errors with replace guidance', async () => {
    session.createGoal.mockRejectedValueOnce(
      new KimiError(ErrorCodes.GOAL_ALREADY_EXISTS, 'exists'),
    );
    await handleGoalCommand(host, 'Ship feature X');
    expect(host.showError).toHaveBeenCalledWith(expect.stringContaining('/goal replace'));
    expect(host.sendNormalUserInput).not.toHaveBeenCalled();
  });

  it('/goal pause calls pauseGoal and does not send input', async () => {
    await handleGoalCommand(host, 'pause');
    expect(session.pauseGoal).toHaveBeenCalledTimes(1);
    expect(host.track).toHaveBeenCalledWith('goal_pause');
    expect(host.sendNormalUserInput).not.toHaveBeenCalled();
  });

  it('/goal pause cancels an active stream', async () => {
    const { host: streamingHost, session: s } = makeHost({ streaming: true });
    await handleGoalCommand(streamingHost, 'pause');
    expect(s.pauseGoal).toHaveBeenCalledTimes(1);
    expect(s.cancel).toHaveBeenCalledTimes(1);
  });

  it('/goal resume calls resumeGoal and sends a resume input', async () => {
    await handleGoalCommand(host, 'resume');
    expect(session.resumeGoal).toHaveBeenCalledTimes(1);
    expect(host.track).toHaveBeenCalledWith('goal_resume');
    expect(host.showStatus).not.toHaveBeenCalledWith('Goal resumed.');
    expect(host.sendNormalUserInput).toHaveBeenCalledWith('Resume the active goal.');
  });

  it('/goal cancel calls cancelGoal and does not send input', async () => {
    await handleGoalCommand(host, 'cancel');
    expect(session.cancelGoal).toHaveBeenCalledTimes(1);
    expect(host.track).toHaveBeenCalledWith('goal_cancel');
    expect(host.showNotice).toHaveBeenCalledWith('Goal cancelled.');
    expect(host.showStatus).not.toHaveBeenCalledWith('Goal cancelled.');
    expect(host.sendNormalUserInput).not.toHaveBeenCalled();
  });

  it('/goal cancel cancels an active stream', async () => {
    const { host: streamingHost, session: s } = makeHost({ streaming: true });
    await handleGoalCommand(streamingHost, 'cancel');
    expect(s.cancelGoal).toHaveBeenCalledTimes(1);
    expect(s.cancel).toHaveBeenCalledTimes(1);
  });

  // No-goal control commands all read as calm status messages, never red errors.
  it('pausing with no goal shows a friendly status, not an error', async () => {
    session.pauseGoal.mockRejectedValueOnce(
      new KimiError(ErrorCodes.GOAL_NOT_FOUND, 'No current goal'),
    );
    await handleGoalCommand(host, 'pause');
    expect(host.showStatus).toHaveBeenCalledWith('No goal to pause.');
    expect(host.showError).not.toHaveBeenCalled();
  });

  it('resuming with no goal shows a friendly status, not an error', async () => {
    session.resumeGoal.mockRejectedValueOnce(
      new KimiError(ErrorCodes.GOAL_NOT_FOUND, 'No current goal'),
    );
    await handleGoalCommand(host, 'resume');
    expect(host.showStatus).toHaveBeenCalledWith('No goal to resume.');
    expect(host.showError).not.toHaveBeenCalled();
  });

  it('`replace` with no objective is a hint (status), not an error', async () => {
    await handleGoalCommand(host, 'replace');
    expect(host.showStatus).toHaveBeenCalledWith(
      expect.stringContaining('Provide a goal objective'),
    );
    expect(host.showError).not.toHaveBeenCalled();
  });

  it('status/pause/cancel work without a configured model', async () => {
    const { host: noModelHost, session: s } = makeHost({ model: '' });
    await handleGoalCommand(noModelHost, 'status');
    await handleGoalCommand(noModelHost, 'pause');
    await handleGoalCommand(noModelHost, 'cancel');
    expect(s.getGoal).toHaveBeenCalled();
    expect(s.pauseGoal).toHaveBeenCalled();
    expect(s.cancelGoal).toHaveBeenCalled();
    expect(noModelHost.showError).not.toHaveBeenCalled();
  });

  it('resume without a configured model does not activate the goal', async () => {
    const { host: noModelHost, session: s } = makeHost({ model: '' });
    await handleGoalCommand(noModelHost, 'resume');
    expect(noModelHost.showError).toHaveBeenCalled();
    expect(s.resumeGoal).not.toHaveBeenCalled();
    expect(noModelHost.sendNormalUserInput).not.toHaveBeenCalled();
  });

  it('creation without a configured model shows LLM_NOT_SET_MESSAGE', async () => {
    const { host: noModelHost, session: s } = makeHost({ model: '' });
    await handleGoalCommand(noModelHost, 'Ship feature X');
    expect(noModelHost.showError).toHaveBeenCalled();
    expect(s.createGoal).not.toHaveBeenCalled();
  });

  it('creation without an active session shows LLM_NOT_SET_MESSAGE', async () => {
    const { host: noSessionHost, session: s } = makeHost({ hasSession: false });
    await handleGoalCommand(noSessionHost, 'Ship feature X');
    expect(noSessionHost.showError).toHaveBeenCalled();
    expect(s.createGoal).not.toHaveBeenCalled();
  });
});

describe('dispatchInput /goal integration', () => {
  afterEach(() => {
    setExperimentalFeatures([]);
  });

  it('routes /goal through the real resolver, creates the goal, and sends the objective', async () => {
    const { host, session } = makeHost();

    dispatchInput(host, '/goal Ship feature X');

    await waitForAssertion(() => {
      expect(session.createGoal).toHaveBeenCalledWith(
        expect.objectContaining({ objective: 'Ship feature X' }),
      );
    });
    expect(host.sendNormalUserInput).toHaveBeenCalledWith('Ship feature X');
    expect(host.sendNormalUserInput).not.toHaveBeenCalledWith('/goal Ship feature X');
  });

  it('restores the input when /goal is rejected by the busy gate while streaming', async () => {
    const { host, session } = makeHost({ streaming: true });

    dispatchInput(host, '/goal Ship feature X');

    await waitForAssertion(() => {
      expect(host.showError).toHaveBeenCalledWith(
        'Cannot /goal while streaming — press Esc or Ctrl-C first.',
      );
    });
    expect(session.createGoal).not.toHaveBeenCalled();
    expect(host.restoreInputText).toHaveBeenCalledWith('/goal Ship feature X');
  });

  it('restores the input when the post-creation busy re-check rejects /goal', async () => {
    const { host, session } = makeHost({ hasSession: false });
    Object.assign(host, {
      // A first prompt starts a turn while the lazy session creation awaits.
      ensureSession: mock(async () => {
        host.state.appState.streamingPhase = 'thinking';
        return session;
      }),
    });

    dispatchInput(host, '/goal Ship feature X');

    await waitForAssertion(() => {
      expect(host.showError).toHaveBeenCalledWith(
        'Cannot /goal while streaming — press Esc or Ctrl-C first.',
      );
    });
    expect(session.createGoal).not.toHaveBeenCalled();
    expect(host.restoreInputText).toHaveBeenCalledWith('/goal Ship feature X');
  });

  it('does not restore over a draft typed while lazy session creation was pending', async () => {
    const { host, session } = makeHost({ hasSession: false });
    Object.assign(host, {
      ensureSession: mock(async () => {
        host.state.appState.streamingPhase = 'thinking';
        // The user kept typing after submitting /goal.
        (host.state.editor.getText as Mock<() => string>).mockReturnValue('a newer draft');
        return session;
      }),
    });

    dispatchInput(host, '/goal Ship feature X');

    await waitForAssertion(() => {
      expect(host.showError).toHaveBeenCalledWith(
        'Cannot /goal while streaming — press Esc or Ctrl-C first.',
      );
    });
    expect(session.createGoal).not.toHaveBeenCalled();
    expect(host.restoreInputText).not.toHaveBeenCalled();
  });

  it('restores the input when lazy session creation fails before /goal runs', async () => {
    const { host, session } = makeHost({ hasSession: false });
    Object.assign(host, {
      ensureSession: mock(async () => undefined),
    });

    dispatchInput(host, '/goal Ship feature X');

    await waitForAssertion(() => {
      expect(host.restoreInputText).toHaveBeenCalledWith('/goal Ship feature X', []);
    });
    expect(session.createGoal).not.toHaveBeenCalled();
  });

  it('does not restore when an editor-replacement panel opened during creation', async () => {
    const { host, session } = makeHost({ hasSession: false });
    Object.assign(host, {
      ensureSession: mock(async () => {
        // The user opened a panel (e.g. /help) while creation was pending.
        Object.assign(host.state, { editorReplacementMounted: true });
        return undefined;
      }),
    });

    dispatchInput(host, '/goal Ship feature X');

    await waitForAssertion(() => {
      expect(host.state.editorReplacementMounted).toBe(true);
    });
    // Allow the post-creation branch to run before asserting.
    await new Promise((resolve) => setImmediate(resolve));
    expect(session.createGoal).not.toHaveBeenCalled();
    expect(host.restoreInputText).not.toHaveBeenCalled();
  });
});

describe('goalArgumentCompletions', () => {
  function values(prefix: string): string[] | null {
    const items = goalArgumentCompletions(prefix);
    return items === null ? null : items.map((i) => i.value);
  }

  function labels(prefix: string): string[] | null {
    const items = goalArgumentCompletions(prefix);
    return items === null ? null : items.map((i) => i.label);
  }

  it('offers every subcommand for an empty prefix', () => {
    expect(values('')).toEqual(['status', 'pause', 'resume', 'cancel', 'replace', 'next']);
  });

  it('prefix-filters subcommands case-insensitively', () => {
    expect(values('pa')).toEqual(['pause']);
    expect(values('RE')).toEqual(['resume', 'replace']);
  });

  it('returns items whose value/label are the token itself', () => {
    const items = goalArgumentCompletions('paus');
    expect(items).toEqual([
      { value: 'pause', label: 'pause', description: 'Pause the active goal' },
    ]);
  });

  it('suppresses the menu once a token is fully typed and unambiguous', () => {
    // `status` is the sole match and equals the prefix exactly, so there is
    // nothing left to complete: the menu hides and Enter submits `/goal status`
    // instead of confirming a no-op completion.
    expect(values('status')).toBeNull();
    expect(values('pause')).toBeNull();
    // `re` still has two completions, so the menu stays open.
    expect(values('re')).toEqual(['resume', 'replace']);
  });

  it('stops completing once past the first token (space typed)', () => {
    expect(values('pause ')).toBeNull();
    expect(values('replace Ship feature')).toBeNull();
    expect(values('next Ship feature')).toBeNull();
  });

  it('completes /goal next manage as the second token', () => {
    expect(values('next ')).toEqual(['next manage']);
    expect(values('next m')).toEqual(['next manage']);
    expect(values('next MA')).toEqual(['next manage']);
    expect(labels('next m')).toEqual(['manage']);
    expect(values('next manage')).toBeNull();
  });

  it('returns null when nothing matches', () => {
    expect(values('zzz')).toBeNull();
    expect(values('next ship')).toBeNull();
  });
});
