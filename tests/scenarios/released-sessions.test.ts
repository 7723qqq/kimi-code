import { isDeepStrictEqual } from 'node:util';

import {
  createTestHome,
  kimiCliCommand,
  kimiCliEnv,
  kimiServiceStubs,
  TestProcess,
  writeKimiConfig,
  type TestHome,
} from '@moonshot-ai/testkit/fixtures';
import { KapProcess, type KapTurn } from '@moonshot-ai/testkit/kap';
import { fakeModelConfig, say, type FakeModel } from '@moonshot-ai/testkit/model';
import { modelFixtures, modelTest } from '@moonshot-ai/testkit/bun';
import { expect } from 'bun:test';

import {
  contextOf,
  expectedOf,
  installCorpus,
  recipeOf,
  releasedCorpora,
  RICH_CONTINUE_ANSWER,
  RICH_CONTINUE_PROMPT,
  RICH_FINAL_ANSWER,
  untilTurnEndedOnDisk,
  type ContextMessage,
  type ReleasedCorpus,
} from './support/released-corpus';

const test = modelTest(modelFixtures());
const corpora = (await releasedCorpora()).filter((corpus) => recipeOf(corpus) === 'rich');

async function installRich(corpus: ReleasedCorpus, testHome: TestHome, model: FakeModel): Promise<void> {
  await installCorpus(corpus, testHome);
  await model.listen();
  await writeKimiConfig(testHome.dataDir, fakeModelConfig(model, { type: 'openai' }));
  model.script(say(RICH_CONTINUE_ANSWER));
}

function startServer(testHome: TestHome): Promise<KapProcess> {
  return KapProcess.start({ home: testHome, env: { KIMI_CODE_PERSISTENCE_MINIDB_READMODEL: undefined } });
}

async function expectContinuedContext(
  corpus: ReleasedCorpus,
  testHome: TestHome,
  model: FakeModel,
): Promise<void> {
  const { writer } = corpus.manifest;
  const firstSent = await expectedOf<ContextMessage[]>(corpus, 'first-sent', testHome);
  const lastSent = await expectedOf<ContextMessage[]>(corpus, 'last-sent', testHome);
  const [request] = model.requests('main');
  expect(model.requests('main'), `requests continuing ${writer}`).toHaveLength(1);
  const sent = contextOf(request!.view.messages);
  const history = sent.slice(0, lastSent.length);
  expect(history, `history as ${writer} first sent it, or as it last sent it`).toEqual(
    history.map((message, index) =>
      isDeepStrictEqual(message, lastSent[index]) ? lastSent[index]! : firstSent[index]!,
    ),
  );
  expect(sent[lastSent.length], `the last answer ${writer} recorded`).toEqual({
    role: 'assistant',
    text: RICH_FINAL_ANSWER,
  });
  expect(
    sent.slice(lastSent.length + 1).map((message) => message.role),
    'messages after the recorded history',
  ).toEqual(sent.slice(lastSent.length + 1).map(() => 'user'));
  expect(request!.userTextsSinceReply).toEqual([RICH_CONTINUE_PROMPT]);
}

test('finds the rich released corpora', () => {
  expect(corpora.map((corpus) => corpus.version)).not.toEqual([]);
});

for (const corpus of corpora) {
  test(
    `continues the session ${corpus.version} wrote through kimi -p with the context ${corpus.version} sent`,
    { timeout: 90_000 },
    async ({ model }) => {
      const testHome = await createTestHome(`released-${corpus.version}-cli`);
      try {
        await installRich(corpus, testHome, model);
        const cli = TestProcess.start({
          label: `kimi -p continuing ${corpus.manifest.writer}`,
          command: kimiCliCommand(),
          args: [
            '-S',
            corpus.manifest.sessionId,
            '-p',
            RICH_CONTINUE_PROMPT,
            '--output-format',
            'stream-json',
          ],
          cwd: testHome.workspace,
          env: kimiCliEnv(testHome),
          logDir: testHome.root,
          fetchStubs: kimiServiceStubs(),
        });
        try {
          const exit = await cli.closed;
          expect(await cli.networkViolations()).toEqual([]);
          expect(exit.code, cli.stderrTail()).toBe(0);
          expect(cli.stdoutTail()).toContain(JSON.stringify(RICH_CONTINUE_ANSWER));
          await expectContinuedContext(corpus, testHome, model);
        } finally {
          await cli.forceKill();
        }
      } finally {
        await testHome.remove();
      }
    },
  );

  test(
    `shows the turns ${corpus.version} showed, continues the session through KAP and recovers it after a crash`,
    { timeout: 120_000 },
    async ({ model }) => {
      const testHome = await createTestHome(`released-${corpus.version}-kap`);
      try {
        const { writer, sessionId } = corpus.manifest;
        await installRich(corpus, testHome, model);
        const recorded = await expectedOf<KapTurn[]>(corpus, 'turns', testHome);
        const server = await startServer(testHome);
        let turns: readonly KapTurn[];
        try {
          expect(await server.turns(sessionId), `turns ${writer} showed`).toMatchObject(recorded);
          await server.prompt(sessionId, RICH_CONTINUE_PROMPT);
          expect((await server.waitIdle(sessionId)).last_turn_outcome).toBe('completed');
          turns = await server.turns(sessionId);
          expect(turns, `turns continuing ${writer}`).toMatchObject([
            ...recorded,
            {
              status: 'ended',
              outcome: 'completed',
              items: [
                { type: 'user_message', text: RICH_CONTINUE_PROMPT },
                { type: 'assistant_message', text: RICH_CONTINUE_ANSWER },
              ],
            },
          ]);
          await untilTurnEndedOnDisk(corpus, testHome, turns.at(-1)?.['turn_number']);
        } finally {
          await server.crash();
        }
        const recovered = await startServer(testHome);
        try {
          expect(recovered.pid).not.toBe(server.pid);
          const socket = await recovered.connect();
          await socket.subscribe(sessionId);
          expect<readonly KapTurn[]>(socket.turns(sessionId), `turns continuing ${writer} after a crash`).toEqual(turns);
          expect<readonly KapTurn[]>(await recovered.turns(sessionId)).toEqual(turns);
        } finally {
          await recovered.close();
        }
        await expectContinuedContext(corpus, testHome, model);
      } finally {
        await testHome.remove();
      }
    },
  );
}
