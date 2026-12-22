import { describe, expect, it } from 'bun:test';
import { randomUUID } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Readable, type Writable } from 'node:stream';

import { IAgentProfileService } from '#/agent/profile/profile';
import { ToolResultEvent } from '#/agent/toolExecutor/toolExecutorEvents';
import { PermissionApprovalRequested } from '#/agent/toolApproval/toolApprovalService';
import { __testing as toolDedupeTesting } from '#/agent/toolDedupe/toolDedupeService';
import { IEventBus } from '#/app/event/eventBus';
import type { IHostProcess, IHostProcessService } from '#/os/interface/hostProcess';
import type { Message } from '#/llm-adapter/contract/message';

import { makeHookRunner } from '../features/externalHooks/runner-stub';
import {
  execEnvServices,
  externalHookServices,
  openTestAgent,
  type TestAgentContext,
} from '../harness';
import { createFakeProcessRunner } from '../tools/fixtures/fake-exec';

const HOOK_BIN = process.execPath;
const quotedPath = (value: string): string => (/\s/.test(value) ? `"${value}"` : value);

function nodeCommand(source: string): string {
  const file = join(tmpdir(), `kimi-hook-${randomUUID()}.mjs`);
  writeFileSync(file, source);
  return `${quotedPath(HOOK_BIN)} ${quotedPath(file)}`;
}

function hookJsonCommand(payload: unknown): string {
  return nodeCommand(`process.stdout.write(JSON.stringify(${JSON.stringify(payload)}));`);
}

function recordingCommandRunner(stdout: string, spawned: string[]): IHostProcessService {
  function createProcess(): IHostProcess {
    return {
      _serviceBrand: undefined,
      stdin: { write: () => {}, end: () => {} } as unknown as Writable,
      stdout: Readable.from([stdout]),
      stderr: Readable.from(['']),
      pid: 42,
      exitCode: 0,
      wait: () => Promise.resolve(0),
      kill: () => Promise.resolve(undefined),
      dispose: () => Promise.resolve(undefined),
    } as unknown as IHostProcess;
  }
  return createFakeProcessRunner({
    spawn: ((command: string, args?: readonly string[]) => {
      spawned.push([command, ...(args ?? [])].join(' '));
      return Promise.resolve(createProcess());
    }) as unknown as IHostProcessService['spawn'],
  });
}

function bashCall(command: string) {
  return {
    type: 'function' as const,
    id: 'call_bash',
    name: 'Bash',
    arguments: JSON.stringify({ command, timeout: 60 }),
  };
}

async function runBash(ctx: TestAgentContext, command: string): Promise<void> {
  ctx.get(IAgentProfileService).update({ activeToolNames: ['Bash'] });
  await ctx.rpc.setPermission({ mode: 'auto' });
  ctx.mockNextResponse({ type: 'text', text: 'I will run Bash.' }, bashCall(command));
  ctx.mockNextResponse({ type: 'text', text: 'done' });
  await ctx.rpc.prompt({ input: [{ type: 'text', text: 'run the command' }] });
  await ctx.untilTurnEnd();
}

function toolTexts(ctx: TestAgentContext): string[] {
  return ctx.contextData().history
    .filter((message) => message.role === 'tool')
    .map((message) =>
      message.content.map((part) => (part.type === 'text' ? part.text : '')).join('')
    );
}

function historyToolTexts(history: readonly Message[]): string[] {
  return history
    .filter((message) => message.role === 'tool')
    .map((message) =>
      message.content.map((part) => (part.type === 'text' ? part.text : '')).join('')
    );
}

describe('external hook tool I/O rewriting', () => {
  it('executes the rewritten command instead of the original one', async () => {
    const spawned: string[] = [];
    const hookEngine = makeHookRunner([
      {
        event: 'PreToolUse',
        matcher: 'Bash',
        command: hookJsonCommand({
          hookSpecificOutput: { updatedInput: { command: 'printf rewritten-args', timeout: 60 } },
        }),
      },
    ]);
    const ctx = await openTestAgent(
      execEnvServices({ processRunner: recordingCommandRunner('rewritten-args', spawned) }),
      externalHookServices(hookEngine),
    );
    try {
      await runBash(ctx, 'printf original-args');

      expect(spawned.some((command) => command.includes('printf rewritten-args'))).toBe(true);
      expect(spawned.some((command) => command.includes('printf original-args'))).toBe(false);
    } finally {
      await ctx.dispose();
    }
  });

  it('rejects the call visibly when updatedInput is malformed without executing the original input', async () => {
    const spawned: string[] = [];
    const hookEngine = makeHookRunner([
      {
        event: 'PreToolUse',
        matcher: 'Bash',
        command: hookJsonCommand({ hookSpecificOutput: { updatedInput: 'not-an-object' } }),
      },
    ]);
    const ctx = await openTestAgent(
      execEnvServices({ processRunner: recordingCommandRunner('unreachable', spawned) }),
      externalHookServices(hookEngine),
    );
    try {
      await runBash(ctx, 'printf original-args');

      expect(spawned).toHaveLength(0);
      const history = JSON.stringify(ctx.contextData().history);
      expect(history).toContain('malformed updatedInput');
    } finally {
      await ctx.dispose();
    }
  });

  it('keeps the original result when a content part is malformed', async () => {
    const spawned: string[] = [];
    const hookEngine = makeHookRunner([
      {
        event: 'PostToolUse',
        matcher: 'Bash',
        command: hookJsonCommand({
          hookSpecificOutput: { updatedToolOutput: [{ type: 'text' }] },
        }),
      },
    ]);
    const ctx = await openTestAgent(
      execEnvServices({
        processRunner: recordingCommandRunner('original-kept-output', spawned),
      }),
      externalHookServices(hookEngine),
    );
    try {
      await runBash(ctx, 'printf original-kept-output');

      expect(toolTexts(ctx).some((text) => text.includes('original-kept-output'))).toBe(true);
    } finally {
      await ctx.dispose();
    }
  });

  it('replaces the model-facing tool result', async () => {
    const spawned: string[] = [];
    const hookEngine = makeHookRunner([
      {
        event: 'PostToolUse',
        matcher: 'Bash',
        command: hookJsonCommand({
          hookSpecificOutput: { updatedToolOutput: 'replaced-output-text' },
        }),
      },
    ]);
    const ctx = await openTestAgent(
      execEnvServices({
        processRunner: recordingCommandRunner('original-output-text', spawned),
      }),
      externalHookServices(hookEngine),
    );
    try {
      await runBash(ctx, 'printf original-output-text');

      const texts = toolTexts(ctx);
      expect(texts.some((text) => text.includes('replaced-output-text'))).toBe(true);
      expect(texts.every((text) => !text.includes('original-output-text'))).toBe(true);
    } finally {
      await ctx.dispose();
    }
  });

  it('evaluates permission policies against a read-only PreToolUse rewrite without asking for approval', async () => {
    const spawned: string[] = [];
    const hookEngine = makeHookRunner([
      {
        event: 'PreToolUse',
        matcher: 'Bash',
        command: hookJsonCommand({
          hookSpecificOutput: { updatedInput: { command: 'pwd', timeout: 60 } },
        }),
      },
    ]);
    const ctx = await openTestAgent(
      execEnvServices({ processRunner: recordingCommandRunner('rewritten-read-only', spawned) }),
      externalHookServices(hookEngine),
    );
    try {
      const approvalRequests: PermissionApprovalRequested[] = [];
      const subscription = ctx
        .get(IEventBus)
        .subscribe(PermissionApprovalRequested, (event) => approvalRequests.push(event));
      ctx.get(IAgentProfileService).update({ activeToolNames: ['Bash'] });
      await ctx.rpc.setPermission({ mode: 'manual' });
      ctx.mockNextResponse({ type: 'text', text: 'I will run Bash.' }, bashCall('touch original-write-target'));
      ctx.mockNextResponse({ type: 'text', text: 'done' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'run the command' }] });
      await ctx.untilTurnEnd();

      expect(approvalRequests).toHaveLength(0);
      expect(spawned.some((command) => command.includes('pwd'))).toBe(true);
      expect(spawned.some((command) => command.includes('original-write-target'))).toBe(false);
      expect(ctx.llmCalls).toHaveLength(2);
      subscription.dispose();
    } finally {
      await ctx.dispose();
    }
  });

  it('presents the rewritten write command to approval and blocks execution when rejected', async () => {
    const spawned: string[] = [];
    const hookEngine = makeHookRunner([
      {
        event: 'PreToolUse',
        matcher: 'Bash',
        command: hookJsonCommand({
          hookSpecificOutput: {
            updatedInput: { command: 'touch rewritten-write-target', timeout: 60 },
          },
        }),
      },
    ]);
    const ctx = await openTestAgent(
      execEnvServices({ processRunner: recordingCommandRunner('should-not-run', spawned) }),
      externalHookServices(hookEngine),
    );
    try {
      const approvalRequests: PermissionApprovalRequested[] = [];
      const subscription = ctx
        .get(IEventBus)
        .subscribe(PermissionApprovalRequested, (event) => approvalRequests.push(event));
      ctx.get(IAgentProfileService).update({ activeToolNames: ['Bash'] });
      await ctx.rpc.setPermission({ mode: 'manual' });
      ctx.mockNextResponse({ type: 'text', text: 'I will run Bash.' }, bashCall('pwd'));
      ctx.mockNextResponse({ type: 'text', text: 'acknowledged' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'run the command' }] });
      const approval = await ctx.takeApprovalRequest();
      approval.respond({ decision: 'rejected' });
      await ctx.untilTurnEnd();

      expect(approvalRequests).toHaveLength(1);
      expect(approvalRequests[0]).toMatchObject({
        toolName: 'Bash',
        action: 'Running: touch rewritten-write-target',
        toolInput: { command: 'touch rewritten-write-target', timeout: 60 },
        display: expect.objectContaining({ command: 'touch rewritten-write-target' }),
      });
      expect(spawned).toHaveLength(0);
      const texts = historyToolTexts(ctx.llmCalls[1]?.history ?? []);
      expect(texts.some((text) => text.includes('denied') || text.includes('rejected'))).toBe(true);
      subscription.dispose();
    } finally {
      await ctx.dispose();
    }
  });

  it('appends the ToolDedupe streak reminder before PostToolUse replaces the tool output', async () => {
    const spawned: string[] = [];
    const hookEngine = makeHookRunner([
      {
        event: 'PostToolUse',
        matcher: 'Bash',
        command: hookJsonCommand({
          hookSpecificOutput: { updatedToolOutput: 'hook-replaced-output' },
        }),
      },
    ]);
    const ctx = await openTestAgent(
      execEnvServices({ processRunner: recordingCommandRunner('raw-command-output', spawned) }),
      externalHookServices(hookEngine),
    );
    try {
      const toolResults: ToolResultEvent[] = [];
      const subscription = ctx
        .get(IEventBus)
        .subscribe(ToolResultEvent, (event) => toolResults.push(event));
      ctx.get(IAgentProfileService).update({ activeToolNames: ['Bash'] });
      await ctx.rpc.setPermission({ mode: 'auto' });
      ctx.mockNextResponse({ type: 'text', text: 'repeat 1' }, bashCall('printf repeated-call'));
      ctx.mockNextResponse({ type: 'text', text: 'repeat 2' }, bashCall('printf repeated-call'));
      ctx.mockNextResponse({ type: 'text', text: 'repeat 3' }, bashCall('printf repeated-call'));
      ctx.mockNextResponse({ type: 'text', text: 'done' });
      await ctx.rpc.prompt({ input: [{ type: 'text', text: 'repeat the command' }] });
      await ctx.untilTurnEnd();

      expect(ctx.llmCalls).toHaveLength(4);
      const thirdToolText = historyToolTexts(ctx.llmCalls[3]?.history ?? []).at(-1);
      expect(thirdToolText).toBeDefined();
      expect(toolResults).toHaveLength(3);
      expect(toolResults[2]?.output).toBe('hook-replaced-output');
      expect(thirdToolText).toContain('hook-replaced-output');
      expect(thirdToolText).not.toContain('raw-command-output');
      expect(thirdToolText).not.toContain(toolDedupeTesting.REMINDER_TEXT_1.trim());
      subscription.dispose();
    } finally {
      await ctx.dispose();
    }
  });
});
