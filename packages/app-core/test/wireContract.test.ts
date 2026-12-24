import { questionResponseSchema } from '@moonshot-ai/kap-server/protocol/question';
import { inspectWorktreesResponseSchema } from '@moonshot-ai/kap-server/protocol/rest-worktree';
import { sessionWorktreeSchema, worktreeSetupRequestSchema } from '@moonshot-ai/kap-server/protocol/worktree';
import { goalStateSchema } from '@moonshot-ai/kap-server/protocol/ws-agent';
import { describe, expect, it } from 'vitest';
import type { z } from 'zod';

import {
  toAppGoal,
  toAppSessionWorktree,
  toWireQuestionResponse,
  toWireWorktreeSetupRequest,
  toWorktreeInspection,
} from '../src/api/daemon/mappers';
import type { WireQueuedInput, WireSessionWorktree } from '../src/api/daemon/wire';
import type { AppGoalStatus, AppMessageContent, QuestionAnswer } from '../src/api/types';

const AT = '2026-01-01T00:00:00.000Z';

function sent<S extends z.ZodType>(schema: S, body: unknown): z.output<S> {
  const wire: unknown = JSON.parse(JSON.stringify(body));
  const accepted = schema.parse(wire);
  expect(accepted, 'The server drops part of what the client sent').toEqual(wire);
  return accepted;
}

describe('answers the user gives to a question', () => {
  it.each<{ answer: QuestionAnswer; wire: unknown }>([
    { answer: { kind: 'single', optionId: 'pg' }, wire: { kind: 'single', option_id: 'pg' } },
    { answer: { kind: 'multi', optionIds: ['pg', 'redis'] }, wire: { kind: 'multi', option_ids: ['pg', 'redis'] } },
    { answer: { kind: 'other', text: 'SQLite' }, wire: { kind: 'other', text: 'SQLite' } },
    {
      answer: { kind: 'multiWithOther', optionIds: ['pg'], otherText: 'and SQLite' },
      wire: { kind: 'multi_with_other', option_ids: ['pg'], other_text: 'and SQLite' },
    },
    { answer: { kind: 'skipped' }, wire: { kind: 'skipped' } },
  ])('sends a $answer.kind answer the server accepts', ({ answer, wire }) => {
    expect(sent(questionResponseSchema, toWireQuestionResponse({ answers: { q1: answer }, method: 'click' }))).toEqual({
      answers: { q1: wire }, method: 'click',
    });
  });

  it('keeps each answer with its own question', () => {
    const response = toWireQuestionResponse({
      answers: { database: { kind: 'single', optionId: 'pg' }, region: { kind: 'skipped' } },
      note: 'Decide the region later',
    });
    expect(sent(questionResponseSchema, response)).toEqual({
      answers: { database: { kind: 'single', option_id: 'pg' }, region: { kind: 'skipped' } },
      note: 'Decide the region later',
    });
  });
});

const ATTACHMENTS: { app: AppMessageContent; wire: WireQueuedInput['content'] }[] = [
  { app: { type: 'text', text: 'Compare these' }, wire: [{ type: 'text', text: 'Compare these' }] },
  {
    app: { type: 'image', source: { kind: 'file', fileId: 'f_1' }, name: 'before.png' },
    wire: [{ type: 'image', source: { kind: 'file', file_id: 'f_1' }, name: 'before.png' }],
  },
  {
    app: { type: 'video', source: { kind: 'sessionMedia', fileId: 'f_2' } },
    wire: [{ type: 'video', source: { kind: 'session_media', file_id: 'f_2' } }],
  },
  {
    app: { type: 'file', fileId: 'f_3', name: 'report.pdf', mediaType: 'application/pdf', size: 2048 },
    wire: [{ type: 'file', file_id: 'f_3', name: 'report.pdf', media_type: 'application/pdf', size: 2048 }],
  },
];
const APP_CONTENT = ATTACHMENTS.map((part) => part.app);
const WIRE_CONTENT = ATTACHMENTS.flatMap((part) => part.wire ?? []);

describe('session worktrees', () => {
  it.each([true, false])('sends the choice to carry local changes and use the remote as %s', (choice) => {
    const body = toWireWorktreeSetupRequest({ sourceBranch: 'main', includeLocalChanges: choice, useRemote: choice });
    expect(sent(worktreeSetupRequestSchema, body)).toEqual({
      source_branch: 'main', include_local_changes: choice, use_remote: choice,
    });
  });

  it('keeps the first prompt and why it was not sent while the worktree is being prepared', () => {
    const wire = sessionWorktreeSchema.parse({
      setup: {
        status: 'failed', purpose: 'create', request: { source_branch: 'main' }, steps: [], commands_ran: 0,
        started_at: AT,
      },
      held_prompt: {
        prompt_id: 'prompt-1', kind: 'skill', created_at: AT, content: WIRE_CONTENT,
        skill: { name: 'review', args: '--fast' }, skills: [{ name: 'lint' }], metadata: { draft: 'a' },
        failure: { code: 40901, msg: 'The session is busy' },
      },
    });
    expect(toAppSessionWorktree(wire as WireSessionWorktree).heldPrompt).toEqual({
      promptId: 'prompt-1', kind: 'skill', createdAt: AT, content: APP_CONTENT,
      skill: { name: 'review', args: '--fast' }, skills: [{ name: 'lint' }], metadata: { draft: 'a' },
      failure: { code: 40901, msg: 'The session is busy' },
    });
  });

  it('reports unsaved work and running sessions before a worktree is deleted', () => {
    const wire = inspectWorktreesResponseSchema.parse({
      items: [{
        path: '/wt/a', branch: 'fix', uncommitted_files: 3, unpushed_commits: 2,
        sessions: [{ id: 's1', title: 'Fix it', archived: false, busy: true }],
      }],
      errors: { '/wt/b': { code: 40401, msg: 'Not found' } },
    });
    expect(toWorktreeInspection(wire)).toEqual({
      items: [{
        path: '/wt/a', branch: 'fix', uncommittedFiles: 3, unpushedCommits: 2,
        sessions: [{ id: 's1', title: 'Fix it', archived: false, busy: true }],
      }],
      errors: { '/wt/b': { code: 40401, msg: 'Not found' } },
    });
  });
});

describe('goal progress', () => {
  it.each<AppGoalStatus>(['active', 'paused', 'blocked', 'complete'])('shows a goal that is %s', (status) => {
    const goal = goalStateSchema.parse({
      objective: 'Make the tests pass', status, completion_criterion: 'CI is green',
      turns_used: 4, tokens_used: 1200, wall_clock_ms: 90_000,
    });
    expect(toAppGoal(goal)).toMatchObject({
      objective: 'Make the tests pass', status, completionCriterion: 'CI is green',
      turnsUsed: 4, tokensUsed: 1200, wallClockMs: 90_000,
    });
  });
});

