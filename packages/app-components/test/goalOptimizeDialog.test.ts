// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Ref } from 'vue';
import { DaemonApiError } from '@moonshot-ai/app-core/api';
import type { AppGoalOptimizeResult } from '@moonshot-ai/app-core/api';

import GoalOptimizeDialog from '../src/chat/dock/GoalOptimizeDialog.vue';
import { cleanup, render, settle } from './helpers/dom';

const clientState = vi.hoisted(() => ({
  optimizeGoal: vi.fn<(input: unknown, opts?: unknown) => Promise<AppGoalOptimizeResult | null>>(),
  activeSessionId: null as null | Ref<string | null>,
}));

vi.mock('@moonshot-ai/app-client/client', async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const vue = await import('vue');
  clientState.activeSessionId = vue.ref<string | null>('s1');
  return {
    ...actual,
    useKimiWebClient: () => ({
      activeSessionId: clientState.activeSessionId!,
      optimizeGoal: clientState.optimizeGoal,
    }),
  };
});

const OBJECTIVE = 'Ship the goal optimizer';

const QUESTIONS = [
  {
    id: 'q1',
    question: 'Which area should the goal cover?',
    header: 'Scope',
    options: [
      { id: 'o1', label: 'Frontend only', description: 'Touch the renderer' },
      { id: 'o2', label: 'Full stack', description: 'Touch both sides' },
    ],
  },
  {
    id: 'q2',
    question: 'Which checks must pass?',
    multiSelect: true,
    allowOther: true,
    options: [
      { id: 'c1', label: 'Unit tests' },
      { id: 'c2', label: 'Type check' },
    ],
  },
];

const RESULT: AppGoalOptimizeResult = {
  kind: 'result',
  objective: 'Ship the goal optimizer with tests',
  completionCriterion: 'Every goal suite passes',
};

interface Accepted {
  objective: string;
  completionCriterion?: string;
}

let accepted: Accepted[];
let closed: boolean[];

function mountDialog(): void {
  accepted = [];
  closed = [];
  render(GoalOptimizeDialog, () => ({
    open: true,
    objective: OBJECTIVE,
    'onUpdate:open': (value: boolean) => closed.push(value),
    onAccept: (payload: Accepted) => accepted.push(payload),
  }));
}

async function flush(): Promise<void> {
  await settle(8);
}

function dialogEl(): HTMLElement {
  const el = document.querySelector<HTMLElement>('[role="dialog"]');
  if (!el) throw new Error('the goal optimize dialog is not open');
  return el;
}

function card(): HTMLElement {
  const el = document.querySelector<HTMLElement>('.qcard');
  if (!el) throw new Error('the question card is not rendered');
  return el;
}

function optionLabels(): string[] {
  return [...card().querySelectorAll('.qopt-label')].map((el) => el.textContent ?? '');
}

function optionByLabel(label: string): HTMLElement {
  const found = [...card().querySelectorAll<HTMLElement>('.qopt')].find((el) =>
    (el.querySelector('.qopt-label')?.textContent ?? '').includes(label),
  );
  if (!found) throw new Error(`missing option ${label}`);
  return found;
}

function mainButton(): HTMLButtonElement {
  const el = card().querySelector<HTMLButtonElement>('.qmain');
  if (!el) throw new Error('missing the question card main button');
  return el;
}

function footButton(label: string): HTMLButtonElement {
  const found = [...dialogEl().querySelectorAll<HTMLButtonElement>('.goal-opt__foot button')].find(
    (el) => (el.textContent ?? '').trim() === label,
  );
  if (!found) throw new Error(`missing dialog button ${label}`);
  return found;
}

function otherInput(): HTMLInputElement {
  const el = card().querySelector<HTMLInputElement>('.other-input');
  if (!el) throw new Error('missing the other input');
  return el;
}

function selectedCount(): number {
  return card().querySelectorAll('.qopt[aria-checked="true"]').length;
}

async function answerFirstQuestion(): Promise<void> {
  optionByLabel('Frontend only').click();
  await flush();
  mainButton().click();
  await flush();
}

beforeEach(() => {
  clientState.optimizeGoal.mockReset();
  clientState.activeSessionId!.value = 's1';
});

afterEach(() => {
  cleanup();
  document.body.innerHTML = '';
});

describe('GoalOptimizeDialog clarifying questions', () => {
  it('renders single-select, multi-select and other answers from the server', async () => {
    clientState.optimizeGoal.mockResolvedValue({ kind: 'questions', questions: QUESTIONS });
    mountDialog();
    await flush();

    expect(clientState.optimizeGoal).toHaveBeenCalledTimes(1);
    expect(clientState.optimizeGoal.mock.calls[0]?.[0]).toEqual({ objective: OBJECTIVE });
    expect(dialogEl().textContent).toContain('Which area should the goal cover?');
    expect(optionLabels()).toEqual(['Frontend only', 'Full stack']);
    expect(card().querySelectorAll('.qopt[role="radio"]')).toHaveLength(2);
    expect(card().querySelector('.qopt-other')).toBeNull();

    optionByLabel('Frontend only').click();
    await flush();
    mainButton().click();
    await flush();

    expect(dialogEl().textContent).toContain('Which checks must pass?');
    expect(card().querySelectorAll('.qopt[role="checkbox"]')).toHaveLength(3);
    expect(optionLabels()).toEqual(['Unit tests', 'Type check', 'Other']);
    expect(otherInput()).not.toBeNull();
  });

  it('keeps submit enabled once the request settles and submits every answered question', async () => {
    clientState.optimizeGoal.mockResolvedValue({ kind: 'questions', questions: QUESTIONS });
    mountDialog();
    await flush();

    expect(mainButton().disabled).toBe(true);
    optionByLabel('Frontend only').click();
    await flush();
    expect(mainButton().disabled).toBe(false);

    mainButton().click();
    await flush();
    expect(mainButton().disabled).toBe(false);

    optionByLabel('Unit tests').click();
    await flush();
    expect(mainButton().disabled).toBe(false);
    expect(selectedCount()).toBe(1);

    mainButton().click();
    await flush();
    expect(clientState.optimizeGoal).toHaveBeenCalledTimes(2);
    expect(clientState.optimizeGoal.mock.calls[1]?.[0]).toEqual({
      objective: OBJECTIVE,
      answers: [
        { questionId: 'q1', answers: ['o1'] },
        { questionId: 'q2', answers: ['c1'] },
      ],
    });
  });

  it('counts an other answer as an answer and sends its text', async () => {
    clientState.optimizeGoal.mockResolvedValue({ kind: 'questions', questions: QUESTIONS });
    mountDialog();
    await flush();
    await answerFirstQuestion();

    const input = otherInput();
    input.value = 'Manual smoke run';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await flush();

    expect(mainButton().disabled).toBe(false);
    mainButton().click();
    await flush();

    expect(clientState.optimizeGoal.mock.calls[1]?.[0]).toEqual({
      objective: OBJECTIVE,
      answers: [
        { questionId: 'q1', answers: ['o1'] },
        { questionId: 'q2', answers: ['Manual smoke run'] },
      ],
    });
  });

  it('treats dismissing the question card as skipping the questions', async () => {
    clientState.optimizeGoal.mockResolvedValue({ kind: 'questions', questions: QUESTIONS });
    mountDialog();
    await flush();

    card().querySelector<HTMLButtonElement>('.qdismiss')!.click();
    await flush();

    expect(clientState.optimizeGoal).toHaveBeenCalledTimes(2);
    expect(clientState.optimizeGoal.mock.calls[1]?.[0]).toEqual({ objective: OBJECTIVE });
  });

  it('skips the questions from the dialog footer too', async () => {
    clientState.optimizeGoal.mockResolvedValue({ kind: 'questions', questions: QUESTIONS });
    mountDialog();
    await flush();

    footButton('Skip questions').click();
    await flush();

    expect(clientState.optimizeGoal).toHaveBeenCalledTimes(2);
    expect(clientState.optimizeGoal.mock.calls[1]?.[0]).toEqual({ objective: OBJECTIVE });
  });
});

describe('GoalOptimizeDialog review', () => {
  it('emits the accepted objective and completion criterion', async () => {
    clientState.optimizeGoal.mockResolvedValue(RESULT);
    mountDialog();
    await flush();

    expect(dialogEl().textContent).toContain(OBJECTIVE);
    expect(dialogEl().textContent).toContain('Ship the goal optimizer with tests');
    expect(dialogEl().textContent).toContain('Every goal suite passes');

    footButton('Apply').click();
    await flush();

    expect(accepted).toEqual([
      { objective: 'Ship the goal optimizer with tests', completionCriterion: 'Every goal suite passes' },
    ]);
    expect(closed).toEqual([]);
  });

  it('omits the completion criterion when the optimizer returns none', async () => {
    clientState.optimizeGoal.mockResolvedValue({ kind: 'result', objective: 'Sharper objective' });
    mountDialog();
    await flush();

    footButton('Apply').click();
    await flush();

    expect(accepted).toEqual([{ objective: 'Sharper objective' }]);
  });

  it('resets the answers when the questions are asked again', async () => {
    clientState.optimizeGoal
      .mockResolvedValueOnce({ kind: 'questions', questions: QUESTIONS })
      .mockResolvedValueOnce(RESULT)
      .mockResolvedValueOnce({ kind: 'questions', questions: QUESTIONS });
    mountDialog();
    await flush();

    await answerFirstQuestion();
    optionByLabel('Unit tests').click();
    await flush();
    expect(selectedCount()).toBe(1);
    mainButton().click();
    await flush();

    expect(dialogEl().textContent).toContain('Ship the goal optimizer with tests');
    footButton('Ask again').click();
    await flush();

    expect(clientState.optimizeGoal).toHaveBeenCalledTimes(3);
    expect(clientState.optimizeGoal.mock.calls[2]?.[0]).toEqual({ objective: OBJECTIVE });
    expect(dialogEl().textContent).toContain('Which area should the goal cover?');
    expect(selectedCount()).toBe(0);
    expect(mainButton().disabled).toBe(true);
  });

  it('discards without emitting an accept', async () => {
    clientState.optimizeGoal.mockResolvedValue(RESULT);
    mountDialog();
    await flush();

    footButton('Discard').click();
    await flush();

    expect(accepted).toEqual([]);
    expect(closed).toEqual([false]);
  });
});

describe('GoalOptimizeDialog failures', () => {
  it('shows the disabled error and stays open', async () => {
    clientState.optimizeGoal.mockRejectedValue(
      new DaemonApiError({ code: 40957, msg: 'disabled', requestId: 'r1' }),
    );
    mountDialog();
    await flush();

    expect(dialogEl().textContent).toContain('Goal optimization is turned off for this session.');
    expect(closed).toEqual([]);
  });

  it('shows the timeout error and stays open', async () => {
    clientState.optimizeGoal.mockRejectedValue(
      new DaemonApiError({ code: 40961, msg: 'timeout', requestId: 'r2' }),
    );
    mountDialog();
    await flush();

    expect(dialogEl().textContent).toContain('Goal optimization timed out. Please try again.');
    expect(closed).toEqual([]);
  });

  it('reports a missing session instead of closing', async () => {
    clientState.optimizeGoal.mockResolvedValue(null);
    mountDialog();
    await flush();

    expect(dialogEl().textContent).toContain('There is no active session to optimize.');
    expect(closed).toEqual([]);
  });

  it('retries after a failure', async () => {
    clientState.optimizeGoal
      .mockRejectedValueOnce(new DaemonApiError({ code: 40956, msg: 'busy', requestId: 'r3' }))
      .mockResolvedValueOnce(RESULT);
    mountDialog();
    await flush();

    expect(dialogEl().textContent).toContain(
      'The goal optimizer is already running. Wait for it to finish, then try again.',
    );

    footButton('Retry').click();
    await flush();

    expect(clientState.optimizeGoal).toHaveBeenCalledTimes(2);
    expect(dialogEl().textContent).toContain('Ship the goal optimizer with tests');
  });
});
