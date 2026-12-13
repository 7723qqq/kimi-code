import { describe, expect, it, mock } from 'bun:test';

import { ReverseRpcModalCoordinator } from '#/tui/reverse-rpc/modal-coordinator';
import type { ApprovalPanelData, QuestionPanelData } from '#/tui/reverse-rpc/types';

const approvalPayload = {
  id: 'req-1',
  tool_call_id: 'tc-1',
  tool_name: 'Bash',
  action: 'run command',
  description: '',
  display: [],
  choices: [{ label: 'Allow', response: 'approved' }],
} as ApprovalPanelData;

const questionPayload = {
  id: 'q-1',
  questions: [],
} as unknown as QuestionPanelData;

function makeHooks(withTeardown: boolean) {
  return {
    showApprovalPanel: mock(),
    hideApprovalPanel: mock(),
    ...(withTeardown ? { teardownApprovalPanel: mock() } : {}),
    showQuestionDialog: mock(),
    hideQuestionDialog: mock(),
  };
}

describe('ReverseRpcModalCoordinator clear routing', () => {
  it('routes an approval teardown to teardownApprovalPanel instead of hide', () => {
    const hooks = makeHooks(true);
    const coordinator = new ReverseRpcModalCoordinator(hooks);
    coordinator.showApproval(approvalPayload);

    coordinator.clear();

    expect(hooks.teardownApprovalPanel).toHaveBeenCalledTimes(1);
    expect(hooks.hideApprovalPanel).not.toHaveBeenCalled();
  });

  it('falls back to hideApprovalPanel when no teardown hook is registered', () => {
    const hooks = makeHooks(false);
    const coordinator = new ReverseRpcModalCoordinator(hooks);
    coordinator.showApproval(approvalPayload);

    coordinator.clear();

    expect(hooks.hideApprovalPanel).toHaveBeenCalledTimes(1);
  });

  it('still hides a question dialog on clear even when a teardown hook exists', () => {
    const hooks = makeHooks(true);
    const coordinator = new ReverseRpcModalCoordinator(hooks);
    coordinator.showQuestion(questionPayload);

    coordinator.clear();

    expect(hooks.hideQuestionDialog).toHaveBeenCalledTimes(1);
    expect(hooks.teardownApprovalPanel).not.toHaveBeenCalled();
  });

  it('hide(owner) for approval still uses the hide hook, not teardown', () => {
    const hooks = makeHooks(true);
    const coordinator = new ReverseRpcModalCoordinator(hooks);
    coordinator.showApproval(approvalPayload);

    coordinator.hide('approval');

    expect(hooks.hideApprovalPanel).toHaveBeenCalledTimes(1);
    expect(hooks.teardownApprovalPanel).not.toHaveBeenCalled();
  });
});
