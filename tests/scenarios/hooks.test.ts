import { existsSync } from 'node:fs';
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

import { describe, expect } from 'bun:test';
import { until } from '@moonshot-ai/testkit/fixtures';
import { held, say } from '@moonshot-ai/testkit/model';

import { scenarioTest, type ScenarioFixtures } from './support/scenario';

const GATE_HOOK_SOURCE = [
  "const fs=require('fs');",
  "const input=JSON.parse(fs.readFileSync(0,'utf8'));",
  "const parts=Array.isArray(input.prompt)?input.prompt:[];",
  "const text=parts.map((part)=>part&&part.text||'').join('');",
  "if(!text.includes('hold-at-gate'))process.exit(0);",
  "fs.writeFileSync('hook-entered','1');",
  "const done=()=>{if(fs.existsSync('gate')){watcher.close();process.exit(0);}};",
  "const watcher=fs.watch('.',done);",
  'done();',
].join('');

const STOPPED_TEXT = 'hold-at-gate and stop me while I am prepared';
const STOPPED_SKILL = 'stopped-early';
const STOPPED_EARLY: ReadonlyArray<
  readonly [
    string,
    (kap: ScenarioFixtures['kap'], sessionId: string) => Promise<unknown>,
  ]
> = [
  [
    'a prompt',
    (kap, sessionId) => kap.prompt(sessionId, STOPPED_TEXT, { promptId: 'p_stopped_early' }),
  ],
  [
    'a prompt with a skill',
    (kap, sessionId) =>
      kap.rest.post(`/api/v1/sessions/${sessionId}/prompts`, {
        prompt_id: 'p_stopped_early',
        content: [{ type: 'text', text: STOPPED_TEXT }],
        skills: [{ name: STOPPED_SKILL }],
      }),
  ],
];

const gateTest = scenarioTest({
  config: {
    hooks: [
      {
        event: 'UserPromptSubmit',
        command: `"${process.execPath}" -e ${JSON.stringify(GATE_HOOK_SOURCE)}`,
        timeout: 10,
      },
    ],
  },
});

const BLOCK_REASON = 'forbidden by policy';
const blockedTest = scenarioTest({
  config: {
    hooks: [
      {
        event: 'UserPromptSubmit',
        matcher: 'forbidden',
        command: `"${process.execPath}" -e "process.stderr.write('${BLOCK_REASON}'); process.exit(2)"`,
      },
    ],
  },
});

describe('hooks over KAP', () => {
  blockedTest('runs the next prompt after a UserPromptSubmit hook block instead of failing busy', async ({ kap, model }) => {
    model.script(say('answer after block'));
    const session = await kap.createSession();

    expect(await kap.prompt(session.id, 'say the forbidden word')).toMatchObject({ status: 'blocked' });
    await kap.waitIdle(session.id);
    expect(model.requests('main')).toEqual([]);

    await kap.prompt(session.id, 'say something allowed');
    await kap.waitIdle(session.id);
    expect(model.requests('main')).toHaveLength(1);
    const turns = await kap.turns(session.id);
    expect(turns.at(-1)).toMatchObject({ outcome: 'completed' });
    expect(turns.at(-1)?.items.at(-1)).toMatchObject({
      type: 'assistant_message',
      text: 'answer after block',
    });
  });

  blockedTest('flushes the blocked hook reminder into manual compaction instead of failing busy', async ({ kap, model }) => {
    model.script(say('answer after compaction'));
    model.lane('compaction').script(say('compacted summary'));
    const session = await kap.createSession();

    expect(await kap.prompt(session.id, 'say the forbidden word')).toMatchObject({ status: 'blocked' });
    await kap.waitIdle(session.id);

    await kap.compact(session.id);
    await kap.waitIdle(session.id);
    const [compactionRequest] = model.requests('compaction');
    expect(compactionRequest?.view.messages.some((message) => message.text.includes(BLOCK_REASON))).toBe(true);

    await kap.prompt(session.id, 'say something allowed');
    await kap.waitIdle(session.id);
    const turns = await kap.turns(session.id);
    expect(turns.at(-1)).toMatchObject({ outcome: 'completed' });
    expect(turns.at(-1)?.items.at(-1)).toMatchObject({ type: 'assistant_message', text: 'answer after compaction' });
  });

  gateTest('retracts a prompt aborted during UserPromptSubmit and reuses turn number zero', async ({ kap, model }) => {
    model.script(
      held('survivor-stream', say(['survivor part one ', 'survivor part two']), 1),
      say('survivor steered reply'),
    );
    const session = await kap.createSession();
    const enteredPath = join(kap.home.workspace, 'hook-entered');
    const gatePath = join(kap.home.workspace, 'gate');

    const retractedPrompt = kap.prompt(session.id, 'hold-at-gate and retract me', { promptId: 'p_retracted' });
    await until('UserPromptSubmit hook entered', () => existsSync(enteredPath));
    const abortAck = await kap.rest.post<{ readonly aborted: boolean }>(
      `/api/v1/sessions/${session.id}/prompts/p_retracted:abort`,
      {},
    );
    expect(abortAck).toEqual({ aborted: true });
    await writeFile(gatePath, 'open' + String.fromCodePoint(10));
    await retractedPrompt;
    await kap.waitIdle(session.id);
    expect(model.requests('main')).toEqual([]);

    await kap.prompt(session.id, 'surviving question', { promptId: 'p_survivor' });
    await model.hold('survivor-stream').reached();
    try {
      await kap.steer(session.id, 'steer the survivor', { promptId: 'p_steer' });
    } finally {
      model.hold('survivor-stream').release();
    }
    await kap.waitIdle(session.id);

    const turns = await kap.turns(session.id);
    expect(turns.map((turn) => [turn.ordinal, turn['turn_number']])).toEqual([[0, 0]]);
    expect(turns.at(-1)).toMatchObject({ outcome: 'completed' });
    const requests = model.requests('main');
    expect(requests).toHaveLength(2);
    expect(JSON.stringify(requests)).not.toContain('hold-at-gate and retract me');
    expect(requests[1]?.userTextsSinceReply.at(-1)).toBe('steer the survivor');
  });

  for (const [label, submit] of STOPPED_EARLY) {
    gateTest(
      `retracts ${label} aborted while the server still prepares it, so the model never sees it and it leaves no turn`,
      async ({ kap, model }) => {
        model.script(say('answer to the next prompt'));
        const skillDir = join(kap.home.workspace, '.agents', 'skills', STOPPED_SKILL);
        await mkdir(skillDir, { recursive: true });
        await writeFile(
          join(skillDir, 'SKILL.md'),
          `---\nname: ${STOPPED_SKILL}\ndescription: Stopped right after it is sent\n---\n\n${STOPPED_TEXT}\n`,
        );
        const session = await kap.createSession();

        const stopped = submit(kap, session.id);
        const abortAck = await kap.rest.post<{ readonly aborted: boolean }>(
          `/api/v1/sessions/${session.id}/prompts/p_stopped_early:abort`,
          {},
        );
        expect(abortAck).toEqual({ aborted: true });
        await stopped;
        await kap.waitIdle(session.id);
        expect(model.requests('main')).toEqual([]);

        await kap.prompt(session.id, 'the next prompt');
        await kap.waitIdle(session.id);
        const turns = await kap.turns(session.id);
        expect(turns.map((turn) => [turn.ordinal, turn['outcome']])).toEqual([[0, 'completed']]);
        expect(turns[0]?.items.at(-1)).toMatchObject({
          type: 'assistant_message',
          text: 'answer to the next prompt',
        });
        expect(model.requests('main')).toHaveLength(1);
        expect(JSON.stringify(model.requests('main'))).not.toContain(STOPPED_TEXT);
      },
    );
  }
});
