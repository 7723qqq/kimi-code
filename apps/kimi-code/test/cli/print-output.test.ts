import { afterEach, describe, expect, it } from 'bun:test';

import {
  createTestHome,
  kimiCliCommand,
  kimiCliEnv,
  kimiServiceStubs,
  mergeKimiConfig,
  TestProcess,
  type ProcessExit,
  writeKimiConfig,
  type TestHome,
} from '@moonshot-ai/testkit/fixtures';
import {
  bash,
  batch,
  createFakeModel,
  fakeModelConfig,
  httpError,
  say,
  think,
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
    label: 'kimi -p output',
    command: kimiCliCommand(),
    args,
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
  return stdout.slice(0, -1).split('\n').map((line) => JSON.parse(line) as Record<string, unknown>);
}

describe('kimi -p output formats', () => {
  it(
    'kimi -p frames text replies and keeps thinking, tools and the resume hint off stdout',
    { timeout: 90_000 },
    async () => {
      const { testHome, model } = await setupCase('kimi-print-output-text');
      model.script(
        think(
          'private reasoning',
          batch(say(['First line\n', 'second line']), bash('echo tool-output', { id: 'text-tool' })),
        ),
        say('Final answer'),
      );

      const cli = startPrint(testHome, ['-p', 'Run the command and answer on two lines.']);
      const exit = await exitOf(cli);

      expect(exit.code, cli.stderrTail()).toBe(0);
      expect(cli.stdoutTail()).toBe('• First line\n  second line\n\n• Final answer\n\n');
      expect(cli.stderrTail()).toMatch(/^kimi version \S+\n/);
      expect(cli.stderrTail()).toContain('private reasoning');
      expect(cli.stderrTail()).toMatch(/To resume this session: kimi -r \S+/);
      expect(model.requests('main')).toHaveLength(2);
      expect(model.requests('main')[1]!.texts('tool').join('\n')).toContain('tool-output');
      model.verify();
    },
  );

  it(
    'kimi -p writes the auto review outage warning to stderr without polluting stdout',
    { timeout: 90_000 },
    async () => {
      const { testHome, model } = await setupCase('kimi-print-output-auto-review');
      model.script(
        bash('mkdir -p .tmp/print-review', { id: 'review-tool' }),
        say('Done'),
      );
      model.lane('side').script(
        httpError(400, { message: 'prompt is too long', type: 'context_length_exceeded' }),
      );
      await writeKimiConfig(
        testHome.dataDir,
        mergeKimiConfig(fakeModelConfig(model), {
          extra: { experimental: { cli: { auto_review: true } } },
        }),
      );

      const cli = startPrint(testHome, ['-p', 'Create the directory.']);
      const exit = await exitOf(cli);

      expect(exit.code, cli.stderrTail()).toBe(0);
      expect(cli.stdoutTail()).toBe('• Done\n\n');
      expect(cli.stderrTail()).toContain('Warning: Tool approval review is unavailable');
    },
  );

  it(
    'kimi -p emits ordered JSON records for retries, assistant tool calls, results and the resume hint',
    { timeout: 90_000 },
    async () => {
      const { testHome, model } = await setupCase('kimi-print-output-json');
      model.script(
        httpError(503, { message: 'temporarily unavailable' }),
        think(
          'private reasoning',
          batch(
            say('Running command'),
            bash('echo tool-output', { id: 'json-tool', argumentChunks: 3 }),
          ),
        ),
        say('Recovered answer'),
      );

      const cli = startPrint(testHome, [
        '-p',
        'Run the command and report its result.',
        '--output-format',
        'stream-json',
      ]);
      const exit = await exitOf(cli);
      const output = records(cli);
      const sessionId = String(output.at(-1)!['session_id']);
      const resumeCommand = output.at(-1)!['command'];

      expect(exit.code, cli.stderrTail()).toBe(0);
      expect(output).toMatchObject([
        { role: 'meta', type: 'system.version', version: expect.any(String) },
        {
          role: 'meta',
          type: 'turn.step.retrying',
          failed_attempt: 1,
          next_attempt: 2,
          max_attempts: expect.any(Number),
          delay_ms: expect.any(Number),
          error_name: expect.any(String),
          error_message: expect.stringContaining('temporarily unavailable'),
          status_code: 503,
        },
        {
          role: 'assistant',
          content: 'Running command',
          tool_calls: [
            {
              type: 'function',
              id: 'json-tool',
              function: { name: 'Bash', arguments: JSON.stringify({ command: 'echo tool-output' }) },
            },
          ],
        },
        { role: 'tool', tool_call_id: 'json-tool', content: expect.stringContaining('tool-output') },
        { role: 'assistant', content: 'Recovered answer' },
        { role: 'meta', type: 'session.resume_hint', session_id: expect.any(String) },
      ]);
      expect(resumeCommand).toBe(`kimi -r ${sessionId}`);
      expect(cli.stdoutTail()).not.toContain('private reasoning');
      expect(cli.stderrTail()).not.toContain('To resume this session:');
      expect(model.requests('main')).toHaveLength(3);
      expect(model.requests('main')[0]!.view.messages).toEqual(model.requests('main')[1]!.view.messages);
      expect(model.requests('main')[2]!.texts('tool').join('\n')).toContain('tool-output');
      model.verify();
    },
  );

  it(
    'kimi -p exits with an error and no resume hint when the provider rejects authentication',
    { timeout: 90_000 },
    async () => {
      const { testHome, model } = await setupCase('kimi-print-output-auth');
      model.script(httpError(401, { message: 'invalid test credentials' }));

      const cli = startPrint(testHome, ['-p', 'hello', '--output-format', 'stream-json']);
      const exit = await exitOf(cli);

      expect(exit.code, cli.stderrTail()).toBe(1);
      expect(records(cli)).toMatchObject([
        { role: 'meta', type: 'system.version', version: expect.any(String) },
      ]);
      expect(cli.stderrTail()).toMatch(/^error: .*invalid test credentials/m);
      expect(cli.stderrTail()).not.toContain('To resume this session:');
      expect(model.requests('main')).toHaveLength(1);
      model.verify();
    },
  );

  const rejectionCases = [
    {
      input: 'an unsupported output format',
      args: ['-p', 'hello', '--output-format', 'json'],
      error: 'Allowed choices are text, stream-json',
    },
    {
      input: 'a conflicting permission option',
      args: ['-p', 'hello', '--yolo'],
      error: 'Cannot combine --prompt with --yolo.',
    },
    {
      input: 'an empty prompt',
      args: ['-p', ''],
      error: 'Prompt cannot be empty.',
    },
  ] as const;

  for (const { input, args, error } of rejectionCases) {
    it(
      `kimi -p rejects ${input} before requesting the model`,
      { timeout: 90_000 },
      async () => {
        const { testHome, model } = await setupCase('kimi-print-output-reject');

        const cli = startPrint(testHome, args);
        const exit = await exitOf(cli);

        expect(exit.code, cli.stderrTail()).toBe(1);
        expect(cli.stdoutTail()).toBe('');
        expect(cli.stderrTail()).toContain(error);
        expect(cli.stderrTail()).not.toContain('To resume this session:');
        expect(model.requests()).toHaveLength(0);
        model.verify();
      },
    );
  }
});
