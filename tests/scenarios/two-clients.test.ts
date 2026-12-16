import { describe, expect } from 'bun:test';
import type { KapFrame } from '@moonshot-ai/testkit/kap';
import { held, say } from '@moonshot-ai/testkit/model';

import { scenarioTest } from './support/scenario';

const test = scenarioTest({}, 30_000);

function isCompactingAgentFrame(frame: KapFrame, sessionId: string, compacting: boolean): boolean {
  return frame.type === 'agent' && frame['session_id'] === sessionId && frame['compacting'] === compacting;
}

describe('two clients over KAP', () => {
  test('reports the compaction start time to live and newly subscribed clients until compaction finishes', async ({ kap, model }) => {
    model.script(say('Ready to compact.'));
    const session = await kap.createSession();
    await kap.prompt(session.id, 'Hello');
    await kap.waitIdle(session.id);

    const clientA = await kap.connect();
    await clientA.subscribe(session.id);
    const beforeCompact = clientA.mark();
    model.lane('compaction').script(held('compaction-summary', say('Summary: greeted.')));
    await kap.compact(session.id);
    await model.hold('compaction-summary').reached();
    const beforeRelease = clientA.mark();
    try {
      const liveFrame = await clientA.waitFor(
        (frame) => isCompactingAgentFrame(frame, session.id, true),
        { after: beforeCompact },
      );
      expect(liveFrame['compacting_started_at']).toEqual(expect.any(String));
      expect(Number.isFinite(Date.parse(liveFrame['compacting_started_at'] as string))).toBe(true);

      const clientB = await kap.connect();
      await clientB.subscribe(session.id);
      const snapshotFrame = await clientB.waitFor(
        (frame) => isCompactingAgentFrame(frame, session.id, true),
      );
      expect(snapshotFrame['compacting_started_at']).toBe(liveFrame['compacting_started_at']);
    } finally {
      model.hold('compaction-summary').release();
    }

    await kap.waitIdle(session.id);
    const idleFrame = await clientA.waitFor(
      (frame) => isCompactingAgentFrame(frame, session.id, false),
      { after: beforeRelease },
    );
    expect(idleFrame['compacting_started_at']).toBeUndefined();
  });
});
