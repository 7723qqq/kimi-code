import { readFile } from 'node:fs/promises';

import { installedCorpusPath, installedCorpusText, until, type ReleasedCorpus, type TestHome } from '@moonshot-ai/testkit/fixtures';
import type { ViewMessage } from '@moonshot-ai/testkit/model';

export interface ContextMessage {
  readonly role: ViewMessage['role'];
  readonly text: string;
  readonly calls?: ViewMessage['calls'];
  readonly callId?: string;
}

export function contextOf(messages: readonly ViewMessage[]): ContextMessage[] {
  const result: ContextMessage[] = [];
  for (const message of messages) {
    if (message.role === 'system') continue;
    const entry: { role: ViewMessage['role']; text: string; calls?: ViewMessage['calls']; callId?: string } = {
      role: message.role,
      text: message.text,
    };
    if (message.calls.length > 0) entry.calls = message.calls;
    if (message.callId !== undefined) entry.callId = message.callId;
    result.push(entry);
  }
  return result;
}

export async function untilTurnEndedOnDisk(corpus: ReleasedCorpus, home: TestHome, turnNumber: unknown): Promise<void> {
  const wire = installedCorpusPath(corpus, Object.keys(corpus.manifest.files).find((name) => name.endsWith('/agents/main/wire.jsonl'))!, home);
  await untilTurnEndedInWire(wire, corpus.manifest.writer, turnNumber);
}

export async function untilTurnEndedInWire(wire: string, writer: string, turnNumber: unknown): Promise<void> {
  await until(`the turn continuing ${writer} is on disk before the process is killed`, async () => (await readFile(wire, 'utf8')).trimEnd().split('\n').some((line) => {
    const record = JSON.parse(line) as { type: string; turnId?: number; reason?: string };
    return record.type === 'turn.ended' && record.turnId === turnNumber && record.reason === 'completed';
  }));
}

export async function expectedOf<T>(corpus: ReleasedCorpus, name: string, home: TestHome): Promise<T> {
  return JSON.parse(await installedCorpusText(corpus, `expected/${name}.json`, home)) as T;
}
