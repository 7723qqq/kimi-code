import { PassThrough, Readable } from 'node:stream';
import { afterEach, expect, test } from 'bun:test';

import { deferred, startFakeMcpHttpServer } from '@moonshot-ai/testkit/fixtures';

import type { IHostProcess } from '#/os/interface/hostProcess';
import { IAgentUserToolService } from '#/agent/userTool/userTool';
import { LOOP_CONTROL_SECTION } from '#/agent/loop/configSection';
import { IConfigService } from '#/app/config/config';
import { McpConnectionManager } from '#/mcpCore/connection-manager';

import {
  createCommandRunner,
  execEnvServices,
  InMemoryWireRecordPersistence,
  mcpServices,
  openTestAgent,
  permissionModeServices,
  type TestAgentContext,
} from '../../harness';

interface ModelMessage {
  readonly role: string;
  readonly text: string;
}

interface ModelTool {
  readonly name: string;
  readonly parameters?: Record<string, unknown>;
}

interface ModelRequest {
  readonly state: string;
  readonly body: unknown;
  readonly view: {
    readonly messages: readonly ModelMessage[];
    readonly tools: readonly ModelTool[];
  };
  texts(role: string): readonly string[];
}

interface FakeModel {
  readonly baseUrl: string;
  script(...steps: readonly unknown[]): unknown;
  lane(name: string): { script(...steps: readonly unknown[]): unknown };
  hold(name: string): {
    reached(options?: { readonly timeoutMs?: number }): Promise<void>;
    release(): void;
  };
  requests(lane?: string): readonly ModelRequest[];
  expectCacheBreak(reason: string, options?: { readonly at?: string }): void;
  verify(): void;
  close(): Promise<void>;
}

interface TestkitModelModule {
  startFakeModel(): Promise<FakeModel>;
  call(
    name: string,
    args: Readonly<Record<string, unknown>>,
    options?: {
      readonly id?: string;
      readonly invalid?: boolean;
      readonly extensions?: Readonly<Record<string, unknown>>;
      readonly extras?: Readonly<Record<string, unknown>>;
    },
  ): unknown;
  reply(...steps: readonly unknown[]): unknown;
  rawResponse(options: { status: number; headers?: Record<string, string>; chunks: readonly string[] }): unknown;
  httpError(status: number, options?: { message?: string }): unknown;
  say(text: string | readonly string[]): unknown;
  agent(args: { description: string; prompt: string }): unknown;
  thinkSigned(text: string, signature: string, then?: unknown): unknown;
  held(name: string, step: unknown, beforeUnit?: number): unknown;
}

const testkit = (await import('@moonshot-ai/testkit/model' as string)) as TestkitModelModule;
const { agent: subagent, call, held, httpError, rawResponse, reply, say, startFakeModel, thinkSigned } = testkit;

const agents: TestAgentContext[] = [];
const models: FakeModel[] = [];

afterEach(async () => {
  for (const agent of agents.splice(0)) await agent.dispose();
  for (const model of models.splice(0)) await model.close();
});

async function testkitAgent(): Promise<{ agent: TestAgentContext; model: FakeModel }> {
  const model = await startFakeModel();
  models.push(model);
  const agent = await openTestAgent({
    model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
  });
  agents.push(agent);
  return { agent, model };
}

const completed = expect.objectContaining({
  event: 'turn.ended',
  args: expect.objectContaining({ reason: 'completed' }),
});

type ProviderType = 'kimi' | 'openai' | 'openai_responses' | 'anthropic' | 'google-genai';

function providerInitialConfig(type: ProviderType, baseUrl: string) {
  const providerName = 'test-provider';
  return {
    providers: { [providerName]: { type, apiKey: 'test-key', baseUrl } },
    models: {
      'testkit-model': {
        provider: providerName,
        model: 'testkit-model',
        maxContextSize: 1_000_000,
      },
    },
    defaultProvider: providerName,
    defaultModel: 'testkit-model',
  };
}

async function providerAgent(
  providerType: ProviderType,
  options: {
    readonly persistence?: InMemoryWireRecordPersistence;
    readonly manager?: McpConnectionManager;
  } = {},
): Promise<{ agent: TestAgentContext; model: FakeModel }> {
  const model = await startFakeModel();
  models.push(model);
  const agent = await openTestAgent(
    {
      model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
      initialConfig: providerInitialConfig(providerType, model.baseUrl),
      ...(options.persistence === undefined ? {} : { persistence: options.persistence }),
    },
    permissionModeServices('yolo'),
    ...(options.manager === undefined ? [] : [mcpServices({ manager: options.manager })]),
  );
  agents.push(agent);
  return { agent, model };
}

test('drives the engine from the shared testkit script and reads the request the provider sent', async () => {
  const { agent, model } = await testkitAgent();
  model.script(say('Hello from the agent.'), say('I remember.'));
  for (const question of ['Hello', 'Do you remember?']) {
    await agent.rpc.prompt({ input: [{ type: 'text', text: question }] });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);
  }
  const requests = model.requests('main');
  expect(requests).toHaveLength(2);
  expect(requests[1]!.view.messages.map(({ role, text }) => ({ role, text }))).toEqual([
    { role: 'user', text: 'Hello' },
    { role: 'assistant', text: 'Hello from the agent.' },
    { role: 'user', text: 'Do you remember?' },
  ]);
  model.verify();
});

test('holds the provider stream at a named point until the test releases it', async () => {
  const { agent, model } = await testkitAgent();
  model.script(held('after-first-chunk', say(['Hel', 'lo']), 1), say('Still here.'));
  await agent.rpc.prompt({ input: [{ type: 'text', text: 'Hi' }] });
  await model.hold('after-first-chunk').reached();
  expect(model.requests('main')[0]!.state).toBe('held');
  model.hold('after-first-chunk').release();
  expect(await agent.untilTurnEnd()).toContainEqual(completed);
  await agent.rpc.prompt({ input: [{ type: 'text', text: 'Again' }] });
  expect(await agent.untilTurnEnd()).toContainEqual(completed);
  expect(model.requests('main')[1]!.texts('assistant')).toEqual(['Hello']);
  model.verify();
});

test('sends an object parameter schema for empty and untyped user tools', async () => {
  const { agent, model } = await testkitAgent();
  agent.get(IAgentUserToolService).register({
    name: 'EmptyUserTool',
    description: 'Tool with an empty parameter schema',
    parameters: {},
  });
  agent.get(IAgentUserToolService).register({
    name: 'UnionUserTool',
    description: 'Tool with a top-level union parameter schema',
    parameters: {
      anyOf: [
        { type: 'object', properties: { host: { type: 'string' } }, required: ['host'] },
        { type: 'object', properties: { container: { type: 'string' } }, required: ['container'] },
      ],
    },
  });
  model.script(say('done'));

  await agent.rpc.prompt({ input: [{ type: 'text', text: 'hi' }] });
  expect(await agent.untilTurnEnd()).toContainEqual(completed);

  const sent = model.requests('main')[0]!.view.tools;
  expect(sent.find((tool) => tool.name === 'EmptyUserTool')?.parameters).toEqual({
    type: 'object',
    properties: {},
  });
  expect(sent.find((tool) => tool.name === 'UnionUserTool')?.parameters).toMatchObject({
    type: 'object',
  });
  model.verify();
});

test('sends standard JSON schema user tools to the kimi protocol in a form Kimi accepts', async () => {
  const { agent, model } = await providerAgent('kimi');
  agent.get(IAgentUserToolService).register({
    name: 'StandardSchemaTool',
    description: 'Tool whose parameters use standard JSON Schema constructs',
    parameters: {
      type: 'object',
      properties: {
        mode: { enum: ['auto', 0, 1] },
        label: { type: ['string', 'null'] },
        target: { type: 'string', anyOf: [{ enum: ['host'] }, { minLength: 2 }] },
        codec: { type: 'object', properties: { codecName: { type: 'string' } }, required: ['codecName', 'codecType'] },
        shape: { type: 'object', enum: ['circle', 'square'] },
      },
    },
  });
  model.script(say('done'));
  await agent.rpc.prompt({ input: [{ type: 'text', text: 'hi' }] });
  expect(await agent.untilTurnEnd()).toContainEqual(completed);
  expect(model.requests('main')[0]!.view.tools.map((tool) => tool.name)).toContain('StandardSchemaTool');
  model.verify();
});

const REPLAYED_CALL = { id: 'call_replayed', invalid: true } as const;
const REPLAY_CASES: readonly {
  readonly type: 'openai' | 'anthropic' | 'google-genai';
  readonly returned: string;
  readonly marker: string;
  readonly step: unknown;
}[] = [
  {
    type: 'openai',
    returned: 'extension fields',
    marker: 'provider_state',
    step: call('LookupTool', {}, { ...REPLAYED_CALL, extensions: { provider_state: { turn: 1 } } }),
  },
  {
    type: 'anthropic',
    returned: 'signed thinking',
    marker: 'signature-1',
    step: thinkSigned('Plan the lookup.\n', 'signature-1', call('LookupTool', {}, REPLAYED_CALL)),
  },
  {
    type: 'google-genai',
    returned: 'thought signature',
    marker: 'c2lnbmF0dXJl',
    step: call('LookupTool', {}, { ...REPLAYED_CALL, extras: { thought_signature_b64: 'c2lnbmF0dXJl' } }),
  },
];

for (const entry of REPLAY_CASES) {
  test(`sends back the ${entry.returned} the ${entry.type} model returned with a tool call`, async () => {
    const { agent, model } = await providerAgent(entry.type);
    model.script(entry.step, say('done'));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'Look it up.' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);
    expect(
      model.requests('main')[1]!.view.messages.filter(({ role }) => role === 'tool'),
    ).toHaveLength(1);
    model.verify();
    expect(JSON.stringify(model.requests('main')[1]!.body)).toContain(entry.marker);
  });
}

for (const type of ['openai', 'anthropic'] as const) {
  test(`sends an object parameter schema for untyped user tools on the ${type} protocol`, async () => {
    const { agent, model } = await providerAgent(type);
    agent.get(IAgentUserToolService).register({
      name: 'UnionUserTool',
      description: 'Tool with a top-level union parameter schema',
      parameters: {
        anyOf: [
          { type: 'object', properties: { host: { type: 'string' } }, required: ['host'] },
          { type: 'object', properties: { container: { type: 'string' } }, required: ['container'] },
        ],
      },
    });
    model.script(say('done'));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'hi' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);
    model.verify();
    const sent = model.requests('main')[0]!.view.tools.find((tool) => tool.name === 'UnionUserTool');
    expect(sent?.parameters).toMatchObject({ type: 'object' });
  });
}

for (const type of ['kimi', 'openai', 'anthropic', 'google-genai'] as const) {
  test(`sends MCP tool names that the ${type} protocol accepts`, async () => {
    const server = await startFakeMcpHttpServer({
      name: 'docs.example',
      tools: [
        { name: 'search pages/v2' },
        { name: 'list_every_page_in_the_documentation_site_including_drafts_and_archives' },
      ],
    });
    const manager = new McpConnectionManager();
    try {
      const { agent, model } = await providerAgent(type, { manager });
      await manager.connectAll({ 'docs.example': { transport: 'http', url: server.url } });
      model.script(say('done'));
      await agent.rpc.prompt({ input: [{ type: 'text', text: 'hi' }] });
      expect(await agent.untilTurnEnd()).toContainEqual(completed);
      expect(
        model.requests('main')[0]!.view.tools.filter((tool) => tool.name.startsWith('mcp__docs')),
      ).toHaveLength(2);
      model.verify();
    } finally {
      await manager.shutdown();
      await server.close();
    }
  });
}

test('resumes a legacy session with root oneOf MCP tools for prompts, select_tools, and compaction', async () => {
  const inlineServer = await startFakeMcpHttpServer({
    name: 'cu_inline',
    tools: [{
      name: 'click',
      reply: 'clicked',
      inputSchema: {
        type: 'object',
        properties: { x: { type: 'number' }, y: { type: 'number' }, index: { type: 'integer' } },
        oneOf: [{ required: ['x', 'y'] }, { required: ['index'] }],
      },
    }],
  });
  const deferredServer = await startFakeMcpHttpServer({
    name: 'cu_deferred',
    tools: [{
      name: 'scroll',
      reply: 'scrolled',
      inputSchema: {
        type: 'object',
        oneOf: [
          { type: 'object', properties: { dy: { type: 'integer' } }, required: ['dy'] },
          { type: 'object', properties: { page: { type: 'integer' } }, required: ['page'] },
        ],
      },
    }],
  });
  const model = await startFakeModel();
  models.push(model);
  const manager = new McpConnectionManager();
  const provider = { type: 'kimi' as const, apiKey: 'test-key', baseUrl: model.baseUrl, model: 'testkit-model' };
  const config = providerInitialConfig('kimi', model.baseUrl);
  let agent: TestAgentContext | undefined;
  try {
    const persistence = new InMemoryWireRecordPersistence();
    const seed = await openTestAgent(
      {
        model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
        initialConfig: config,
        persistence,
      },
      permissionModeServices('yolo'),
      mcpServices({ manager }),
    );
    agent = seed;
    seed.configure({
      provider,
      modelCapabilities: { tool_use: true, dynamically_loaded_tools: true },
      preserveProfile: true,
    });
    await manager.connectAll({
      cu_inline: { transport: 'http', url: inlineServer.url, deferred: false },
      cu_deferred: { transport: 'http', url: deferredServer.url, deferred: true },
    });
    model.script(say('seeded'));
    await seed.rpc.prompt({ input: [{ type: 'text', text: 'Remember the legacy baseline.' }] });
    expect(await seed.untilTurnEnd()).toContainEqual(completed);
    const seedRecords = await seed.persistedWireRecords();
    await seed.dispose();
    agent = undefined;

    const legacyRecords = seedRecords.filter((record) => record.type !== 'tools.settled');
    expect(legacyRecords.some((record) => record.type === 'tool_select.initialized')).toBe(true);
    const legacyPersistence = new InMemoryWireRecordPersistence(legacyRecords);
    const resumed = await openTestAgent(
      {
        model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' },
        initialConfig: config,
        persistence: legacyPersistence,
        autoConfigure: false,
      },
      permissionModeServices('yolo'),
      mcpServices({ manager }),
    );
    agent = resumed;
    resumed.configure({
      provider,
      modelCapabilities: { tool_use: true, dynamically_loaded_tools: true },
      preserveProfile: true,
    });
    await resumed.restorePersisted();

    model.script(
      reply(call('select_tools', { names: ['mcp__cu_deferred__scroll'] }, { id: 'call_select' })),
      reply(call('mcp__cu_deferred__scroll', { dy: 2 }, { id: 'call_scroll', invalid: true })),
      say('scrolled'),
    );
    await resumed.rpc.prompt({ input: [{ type: 'text', text: 'Scroll down twice.' }] });
    expect(await resumed.untilTurnEnd()).toContainEqual(completed);

    model.lane('compaction').script(say('Legacy baseline with scroll summary.'));
    const compacted = resumed.once('compaction.completed');
    await resumed.rpc.beginCompaction({});
    await compacted;

    const mainBodies = model.requests('main').slice(1).map((request) => request.body as {
      tools?: Array<{ function?: { name?: string; parameters?: Record<string, unknown> } }>;
      messages?: Array<{ tools?: Array<{ function?: { name?: string; parameters?: Record<string, unknown> } }> }>;
    });
    const inlineSent = mainBodies[0]?.tools?.find((tool) => tool.function?.name === 'mcp__cu_inline__click')?.function?.parameters;
    expect(inlineSent).toMatchObject({ type: 'object' });
    expect(inlineSent?.['oneOf']).toBeUndefined();
    expect(inlineSent?.['anyOf']).toHaveLength(2);

    const dynamicSent = mainBodies[1]?.messages
      ?.flatMap((message) => message.tools ?? [])
      .find((tool) => tool.function?.name === 'mcp__cu_deferred__scroll')?.function?.parameters;
    expect(dynamicSent?.['type']).toBe('object');
    expect(dynamicSent?.['oneOf']).toBeUndefined();
    expect(dynamicSent?.['anyOf']).toHaveLength(2);

    const compactionBody = model.requests('compaction')[0]!.body as {
      tools?: Array<{ function?: { name?: string; parameters?: Record<string, unknown> } }>;
    };
    const compactionInline = compactionBody.tools?.find((tool) => tool.function?.name === 'mcp__cu_inline__click')?.function?.parameters;
    expect(compactionInline?.['type']).toBe('object');
    expect(compactionInline?.['anyOf']).toHaveLength(2);

    model.verify();
  } finally {
    try {
      await agent?.dispose();
    } finally {
      await manager.shutdown();
      await inlineServer.close();
      await deferredServer.close();
    }
  }
});

test('refuses the built-in mock API on an agent driven by the testkit model', async () => {
  const { agent } = await testkitAgent();
  const refused = /belongs to the built-in harness model, but this agent uses the testkit model/;
  expect(() =>{  agent.mockNextResponse({ type: 'text', text: 'ignored' }); }).toThrow(refused);
  expect(() => agent.llmCalls).toThrow(refused);
  expect(() => agent.lastLlmInput()).toThrow(refused);
  expect(() => agent.llmInputs()).toThrow(refused);
});

test('fails an engine test that leaves a scripted reply unused', async () => {
  const { model } = await testkitAgent();
  model.script(say('never requested'));
  expect(() =>{  model.verify(); }).toThrow(/lane "main" has 1 unused step\(s\)/);
});

test('fails an engine test that leaves a reached hold unreleased', async () => {
  const { agent, model } = await testkitAgent();
  model.script(held('forgotten', say('late')));
  await agent.rpc.prompt({ input: [{ type: 'text', text: 'go' }] });
  await model.hold('forgotten').reached();
  expect(() =>{  model.verify(); }).toThrow(/hold "forgotten" was reached by request #0 but never released, failed, or cut/);
});


async function withStoppedTurnAfterBackgroundCompletion(
  run: (context: {
    readonly agent: TestAgentContext;
    readonly model: FakeModel;
  }) => Promise<void>,
): Promise<void> {
  const bgStarted = deferred();
  const bgExit = deferred<number>();
  const stdout = new PassThrough();
  let exitCode: number | null = null;
  const heldProcess: IHostProcess = {
    _serviceBrand: undefined,
    pid: 101,
    get exitCode() {
      return exitCode;
    },
    stdin: new PassThrough(),
    stdout,
    stderr: Readable.from(['']),
    wait: () => bgExit.promise,
    kill: () => {
      if (exitCode !== null) return Promise.resolve();
      exitCode = 137;
      bgExit.resolve(137);
      return Promise.resolve();
    },
    dispose: () => {},
  };
  const immediate = createCommandRunner('ok');
  const model = await startFakeModel();
  const agent = await openTestAgent(
    { model: { baseUrl: model.baseUrl, apiKey: 'test-key', model: 'testkit-model' } },
    permissionModeServices('yolo'),
    execEnvServices({
      processRunner: {
        _serviceBrand: undefined,
        spawn: (command, args, options) => {
          if (args?.some((arg) => arg.includes('hold-background-task')) !== true) {
            return immediate.spawn(command, args, options);
          }
          bgStarted.resolve();
          return Promise.resolve(heldProcess);
        },
      },
    }),
  );
  try {
    model.script(
      reply(call('Bash', { command: 'hold-background-task', description: 'Hold background task', run_in_background: true }, { id: 'call_bg' })),
      say('Background task started.'),
    );
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'Start a background task.' }] });
    expect(await agent.untilTurnEnd()).toContainEqual(completed);
    await bgStarted.promise;

    model.script(held('second-turn', say(['Working on it']), 1));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'Second turn to cancel.' }] });
    await model.hold('second-turn').reached();

    const terminated = agent.once('task.terminated');
    stdout.end('background output');
    exitCode = 0;
    bgExit.resolve(0);
    await terminated;

    const cancelledTurn = agent.untilTurnEnd();
    const cancelledEvent = agent.once('turn.ended');
    await agent.rpc.cancel({});
    model.hold('second-turn').release();
    expect(await cancelledTurn).toContainEqual(
      expect.objectContaining({
        event: 'turn.ended',
        args: expect.objectContaining({ reason: 'cancelled', interruptReason: 'user_cancelled' }),
      }),
    );
    await cancelledEvent;
    await run({ agent, model });
    model.verify();
  } finally {
    await agent.dispose();
    await model.close();
  }
}

test('allows undo after stopping a turn whose background task just finished', async () => {
  await withStoppedTurnAfterBackgroundCompletion(async ({ agent, model }) => {
    model.expectCacheBreak('undo removes the cancelled turn', { at: 'history' });
    model.script(say('Background task acknowledged.'));
    const noticeTurn = agent.untilTurnEnd();
    expect(await agent.rpc.undoHistory({ count: 1 })).toBe(1);
    expect(await noticeTurn).toContainEqual(completed);

    const noticeTexts = model.requests('main').at(-1)!.texts('user').join(' ');
    expect(noticeTexts).toContain('Start a background task.');
    expect(noticeTexts).not.toContain('Second turn to cancel.');
    expect(noticeTexts).toContain('task.completed');
  });
});

const GATEWAY_PAGE = {
  status: 502,
  headers: { 'content-type': 'text/html' },
  chunks: [
    '<html>\r\n<head><title>502 Bad Gateway</title></head>\r\n<body>\r\n',
    '<center><h1>502 Bad Gateway</h1></center>\r\n<hr><center>nginx</center>\r\n</body>\r\n</html>\r\n',
  ],
};

async function askOnce(agent: TestAgentContext): Promise<readonly unknown[]> {
  await agent.get(IConfigService).set(LOOP_CONTROL_SECTION, { maxAttemptsPerStep: 1 });
  await agent.rpc.prompt({ input: [{ type: 'text', text: 'Hello' }] });
  return agent.untilTurnEnd();
}

function failedTurn(message: string, statusCode: number): unknown {
  const error = expect.objectContaining({ message, details: expect.objectContaining({ statusCode }) });
  return expect.objectContaining({ event: 'turn.ended', args: expect.objectContaining({ reason: 'failed', error }) });
}

for (const provider of [
  { type: 'kimi', baseUrl: 'https://api.example.test/v1' },
  { type: 'openai', baseUrl: 'https://api.example.test/v1' },
  { type: 'openai_responses', baseUrl: 'https://api.example.test/v1' },
  { type: 'anthropic', baseUrl: 'https://api.example.test' },
  { type: 'google-genai', baseUrl: 'https://api.example.test' },
] as const) {
  test(`a ${provider.type} request answered by a gateway HTML page fails with the page title`, async () => {
    const { agent, model } = await providerAgent(provider.type);
    model.script(rawResponse(GATEWAY_PAGE));
    expect(await askOnce(agent)).toContainEqual(failedTurn('502 Bad Gateway', 502));
    model.verify();
  });
}

for (const entry of [
  { body: 'an HTML page without a title', status: 502, type: 'text/html', text: '<html>bad gateway</html>', message: 'HTTP 502 Bad Gateway' },
  { body: 'JSON without a message', status: 404, type: 'application/json', text: '{"detail":"Not Found"}', message: 'HTTP 404 Not Found' },
]) {
  test(`a request answered by ${entry.body} fails with the HTTP status`, async () => {
    const { agent, model } = await providerAgent('openai');
    model.script(rawResponse({ status: entry.status, headers: { 'content-type': entry.type }, chunks: [entry.text] }));
    expect(await askOnce(agent)).toContainEqual(failedTurn(entry.message, entry.status));
    model.verify();
  });
}

test('a subagent answered by a gateway HTML page tells the parent model why it failed', async () => {
  const { agent, model } = await providerAgent('openai');
  model.script(subagent({ description: 'Review files', prompt: 'Review a.ts.' }), rawResponse(GATEWAY_PAGE), say('Reported.'));
  await askOnce(agent);
  expect(model.requests('main').at(-1)!.texts('tool').at(-1)).toContain('Reason: 502 Bad Gateway\n');
  model.verify();
});

function subagentFailureReasons(agent: TestAgentContext): readonly unknown[] {
  return agent.allEvents
    .filter(({ type, event }) => type !== '[wire]' && event === 'subagent.failed')
    .map(({ args }) => (args as { readonly error?: unknown }).error);
}

test('a subagent rejected with 400 tells the parent model and the client why', async () => {
  const message = 'Invalid request: unsupported parameter.';
  const { agent, model } = await providerAgent('openai');
  model.script(subagent({ description: 'Review files', prompt: 'Review a.ts.' }), httpError(400, { message }), say('Reported.'));
  await askOnce(agent);
  const result = model.requests('main').at(-1)!.texts('tool').at(-1)!;
  expect(result).toContain(`Reason: ${message}\n`);
  expect(result).toContain('stop_reason: provider_error');
  expect(subagentFailureReasons(agent)).toEqual([message]);
  model.verify();
});

test('a subagent that runs out of retries on 429 tells the parent model and the client why', async () => {
  const message = 'Too many requests, slow down.';
  const { agent, model } = await providerAgent('openai');
  model.script(
    subagent({ description: 'Review files', prompt: 'Review a.ts.' }),
    httpError(429, { message }),
    httpError(429, { message }),
    say('Reported.'),
  );
  await agent.get(IConfigService).set(LOOP_CONTROL_SECTION, { maxAttemptsPerStep: 2 });
  await agent.rpc.prompt({ input: [{ type: 'text', text: 'Have a subagent review a.ts.' }] });
  await agent.untilTurnEnd();
  const result = model.requests('main').at(-1)!.texts('tool').at(-1)!;
  expect(result).toContain(`Reason: ${message}\n`);
  expect(result).toContain('stop_reason: provider_error');
  expect(subagentFailureReasons(agent)).toEqual([message]);
  model.verify();
});

test('allows manual compaction after stopping a turn whose background task just finished and delivers the notice on the next prompt', async () => {
  await withStoppedTurnAfterBackgroundCompletion(async ({ agent, model }) => {
    const requestsBeforeCompact = model.requests('main').length;
    model.expectCacheBreak('manual compaction rewrites the stopped turn history', {
      at: 'history',
    });
    model.lane('compaction').script(say('Summary with the background start.'));
    const compacted = agent.once('compaction.completed');
    await agent.rpc.beginCompaction({});
    await compacted;
    expect(model.requests('main')).toHaveLength(requestsBeforeCompact);
    expect(model.requests('compaction')).toHaveLength(1);

    model.script(say('Acknowledged the background result.'));
    await agent.rpc.prompt({ input: [{ type: 'text', text: 'What happened?' }] });
    await agent.untilTurnEnd();
    expect(await agent.untilTurnEnd()).toContainEqual(completed);

    const userTexts = model.requests('main').at(-1)!.texts('user').join(' ');
    expect(userTexts).toContain('What happened?');
    expect(userTexts).toContain('task.completed');
  });
});
