import { afterEach, describe, expect, it } from 'bun:test';

import {
  createTestHome,
  kimiCliCommand,
  kimiCliEnv,
  kimiServiceStubs,
  TestProcess,
  type ProcessExit,
  TIMEOUTS,
  writeKimiConfig,
  type TestHome,
} from '@moonshot-ai/testkit/fixtures';
import {
  batch,
  createFakeModel,
  fakeModelConfig,
  held,
  say,
  updateGoal,
  type FakeModel,
} from '@moonshot-ai/testkit/model';

const homes: TestHome[] = [];
const models: FakeModel[] = [];
const processes: TestProcess[] = [];

afterEach(async () => {
  for (const process of processes.splice(0)) await process.forceKill();
  for (const model of models.splice(0)) await model.close();
  for (const home of homes.splice(0)) await home.remove();
});

async function setupCase(name: string): Promise<{ testHome: TestHome; model: FakeModel }> {
  const testHome = await createTestHome(name);
  homes.push(testHome);
  const model = createFakeModel();
  models.push(model);
  await model.listen();
  await writeKimiConfig(testHome.dataDir, fakeModelConfig(model));
  return { testHome, model };
}

function startPrint(testHome: TestHome, args: readonly string[]): TestProcess {
  const cli = TestProcess.start({
    label: 'kimi -p sessions',
    command: kimiCliCommand(),
    args: [...args, '--output-format', 'stream-json'],
    cwd: testHome.workspace,
    env: kimiCliEnv(testHome),
    logDir: testHome.root,
    fetchStubs: kimiServiceStubs(),
  });
  processes.push(cli);
  return cli;
}

async function exitOf(cli: TestProcess): Promise<ProcessExit> {
  const exit = await cli.closed;
  expect(await cli.networkViolations()).toEqual([]);
  return exit;
}

function records(cli: TestProcess): Record<string, unknown>[] {
  const stdout = cli.stdoutTail();
  expect(stdout.length).toBeLessThan(16 * 1024);
  expect(stdout.endsWith('\n')).toBe(true);
  return stdout
    .slice(0, -1)
    .split('\n')
    .map((line) => JSON.parse(line) as Record<string, unknown>);
}

describe('kimi -p sessions', () => {
  it(
    'kimi -p chains saved exchanges with -S and -c and rejects a concurrent writer without calling the model',
    async () => {
      const { testHome, model } = await setupCase('kimi-print-sessions-chain');
      model.script(say('First answer'), held('answer', say('Second answer')), say('Third answer'));

      const first = startPrint(testHome, ['-p', 'Remember the first exchange.']);
      expect((await exitOf(first)).code, first.stderrTail()).toBe(0);
      const firstOutput = records(first);
      const sessionId = String(firstOutput.at(-1)!['session_id']);
      expect(firstOutput).toMatchObject([
        { role: 'meta', type: 'system.version', version: expect.any(String) },
        { role: 'assistant', content: 'First answer' },
        { role: 'meta', type: 'session.resume_hint', session_id: sessionId, command: `kimi -r ${sessionId}` },
      ]);

      const owner = startPrint(testHome, ['-S', sessionId, '-p', 'Remember the second exchange.']);
      try {
        await model.hold('answer').reached({ timeoutMs: TIMEOUTS.server });
        expect(model.requests('main')).toHaveLength(2);
        expect(model.requests('main')[1]!.texts('user').join('\n')).toContain('Remember the first exchange.');
        expect(model.requests('main')[1]!.texts('assistant')).toContain('First answer');
        expect(model.requests('main')[1]!.userTextsSinceReply).toEqual(['Remember the second exchange.']);

        const contender = startPrint(testHome, [
          '-S',
          sessionId,
          '-p',
          'This prompt must not reach the model.',
        ]);
        expect((await exitOf(contender)).code, contender.stderrTail()).toBe(4);
        expect(records(contender)).toMatchObject([
          { role: 'meta', type: 'system.version', version: expect.any(String) },
          { type: 'error', code: 'session.occupied', message: expect.any(String) },
        ]);
        expect(contender.stderrTail()).not.toContain('To resume this session:');
        expect(model.requests('main')).toHaveLength(2);
      } finally {
        model.hold('answer').release();
      }
      expect((await exitOf(owner)).code, owner.stderrTail()).toBe(0);
      expect(records(owner)).toMatchObject([
        { role: 'meta', type: 'system.version', version: expect.any(String) },
        { role: 'assistant', content: 'Second answer' },
        { role: 'meta', type: 'session.resume_hint', session_id: sessionId, command: `kimi -r ${sessionId}` },
      ]);

      const continued = startPrint(testHome, ['-c', '-p', 'Recall both exchanges.']);
      expect((await exitOf(continued)).code, continued.stderrTail()).toBe(0);
      expect(records(continued)).toMatchObject([
        { role: 'meta', type: 'system.version', version: expect.any(String) },
        { role: 'assistant', content: 'Third answer' },
        { role: 'meta', type: 'session.resume_hint', session_id: sessionId, command: `kimi -r ${sessionId}` },
      ]);
      expect(model.requests('main')).toHaveLength(3);
      const request = model.requests('main')[2]!;
      expect(request.texts('user').join('\n')).toContain('Remember the first exchange.');
      expect(request.texts('user').join('\n')).toContain('Remember the second exchange.');
      expect(request.texts('assistant')).toEqual(['First answer', 'Second answer']);
      expect(request.userTextsSinceReply).toEqual(['Recall both exchanges.']);
      model.verify();
    },
    TIMEOUTS.server * 4,
  );

  const goalCases = [
    { status: 'complete', code: 0 },
    { status: 'blocked', code: 3 },
  ] as const;

  for (const { status, code } of goalCases) {
    it(
      `kimi -p reports a ${status} goal before its resume hint and exits with ${code}`,
      async () => {
        const { testHome, model } = await setupCase(`kimi-print-sessions-goal-${status}`);
        const objective = 'Evaluate the requested objective.';
        const verdictReply =
          status === 'complete'
            ? JSON.stringify({ ok: true, reason: 'The objective is complete.' })
            : JSON.stringify({ ok: false, impossible: true, reason: 'The objective is blocked.' });
        model.lane('subagent').script(say(verdictReply));
        model.script(
          batch(say('Evaluating objective'), updateGoal(status, { id: 'goal-outcome' })),
          say('Goal outcome explanation'),
        );

        const cli = startPrint(testHome, ['-p', `/goal ${objective}`]);
        const exit = await exitOf(cli);
        const output = records(cli);
        const sessionId = String(output.at(-1)!['session_id']);
        const resumeCommand = output.at(-1)!['command'];
        const reason = status === 'complete' ? 'The objective is complete.' : 'The objective is blocked.';

        expect(exit.code, cli.stderrTail()).toBe(code);
        expect(output).toMatchObject([
          { role: 'meta', type: 'system.version', version: expect.any(String) },
          {
            role: 'assistant',
            content: 'Evaluating objective',
            tool_calls: [
              {
                type: 'function',
                id: 'goal-outcome',
                function: { name: 'UpdateGoal', arguments: JSON.stringify({ status }) },
              },
            ],
          },
          { role: 'tool', tool_call_id: 'goal-outcome', content: expect.any(String) },
          { role: 'assistant', content: 'Goal outcome explanation' },
          {
            type: 'goal.summary',
            status,
            goalId: expect.any(String),
            reason,
            turnsUsed: expect.any(Number),
            tokensUsed: expect.any(Number),
            wallClockMs: expect.any(Number),
          },
          { role: 'meta', type: 'session.resume_hint', session_id: expect.any(String) },
        ]);
        expect(resumeCommand).toBe(`kimi -r ${sessionId}`);
        expect(model.requests('main')).toHaveLength(2);
        expect(model.requests('main')[0]!.userTextsSinceReply).toEqual([objective]);
        model.verify();
      },
      90_000,
    );
  }
});
