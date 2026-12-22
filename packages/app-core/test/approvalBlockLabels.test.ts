import { describe, expect, it } from 'vitest';

import type { AppApprovalRequest } from '../src/api/types';
import { buildApprovalBlock } from '../src/client/toolCalls';

function request(toolName: string, display: unknown): AppApprovalRequest {
  return {
    approvalId: 'approval-1', sessionId: 'session-1', toolCallId: 'call-1', toolName,
    action: `Approve ${toolName}`, display,
  };
}

describe('approval card invocation and goal blocks', () => {
  it('shows the skill name and its arguments', () => {
    expect(buildApprovalBlock(request('Skill', { kind: 'skill_call', skill_name: 'deploy-prod', args: '--force' }))).toEqual({
      kind: 'invocation', target: 'skill', name: 'deploy-prod', description: '--force',
    });
  });

  it('shows the subagent name and its prompt', () => {
    expect(buildApprovalBlock(request('Agent', {
      kind: 'agent_call', agent_name: 'coder', prompt: 'Delete the old branches',
    }))).toEqual({
      kind: 'invocation', target: 'agent', name: 'coder', description: 'Delete the old branches',
    });
  });

  it('shows the objective and completion criterion of a new goal', () => {
    expect(buildApprovalBlock(request('CreateGoal', {
      kind: 'goal_start', objective: 'Drop the unused tables', completionCriterion: 'CI is green',
    }))).toEqual({
      kind: 'goal', objective: 'Drop the unused tables', completionCriterion: 'CI is green',
    });
  });

  it('uses a goal card without a completion criterion when none is given', () => {
    expect(buildApprovalBlock(request('CreateGoal', {
      kind: 'goal_start', objective: 'Drop the unused tables',
    }))).toEqual({
      kind: 'goal', objective: 'Drop the unused tables', completionCriterion: undefined,
    });
  });
});