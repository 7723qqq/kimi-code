import { afterEach, beforeEach, describe, expect, it } from 'bun:test';
import { promises as fsp } from 'node:fs';
import os from 'node:os';
import { join } from 'node:path';

import { AssociativeMemoryStore } from '#/features/associativeMemory/store';
import type { Atom, Concept, Edge, NoteRecord } from '#/features/associativeMemory/types';

function note(id: string, scopeKey: string, text: string): NoteRecord {
  return { id, scopeKey, text, createdAt: 1, source: 'user' };
}

const LEGACY_TYPE_SET = 1;
const LEGACY_TYPE_DEL = 2;
const LEGACY_TYPE_BATCH = 3;
const LEGACY_CRC_POLY = 0xedb88320;

function legacyCrc32(bytes: Uint8Array): number {
  let crc = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) {
    crc ^= bytes[i]!;
    for (let bit = 0; bit < 8; bit++) {
      crc = (crc & 1) !== 0 ? LEGACY_CRC_POLY ^ (crc >>> 1) : crc >>> 1;
    }
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function legacyFrame(type: number, key: string, value?: string, expireAt = 0): Buffer {
  const keyBytes = Buffer.from(key, 'utf8');
  const valueBytes = value === undefined ? Buffer.alloc(0) : Buffer.from(value, 'utf8');
  const frame = Buffer.alloc(22 + keyBytes.length + valueBytes.length + 4);
  frame.writeUInt8(0x4d, 0);
  frame.writeUInt8(0x44, 1);
  frame.writeUInt8(type, 2);
  frame.writeUInt16LE(keyBytes.length, 4);
  frame.writeUInt32LE(valueBytes.length, 6);
  frame.writeUInt32LE(0, 10);
  frame.writeBigInt64LE(BigInt(expireAt), 14);
  keyBytes.copy(frame, 22);
  valueBytes.copy(frame, 22 + keyBytes.length);
  frame.writeUInt32LE(legacyCrc32(frame.subarray(2, frame.length - 4)), frame.length - 4);
  return frame;
}

function legacyBatchFrame(
  ops: ReadonlyArray<{ readonly type: number; readonly key: string; readonly value?: string }>,
): Buffer {
  const parts: Buffer[] = [];
  const count = Buffer.alloc(2);
  count.writeUInt16LE(ops.length, 0);
  parts.push(count);
  for (const op of ops) {
    const keyBytes = Buffer.from(op.key, 'utf8');
    const valueBytes = op.value === undefined ? Buffer.alloc(0) : Buffer.from(op.value, 'utf8');
    const header = Buffer.alloc(19);
    header.writeUInt8(op.type, 0);
    header.writeUInt16LE(keyBytes.length, 1);
    header.writeUInt32LE(valueBytes.length, 3);
    header.writeUInt32LE(0, 7);
    header.writeBigInt64LE(0n, 11);
    parts.push(header, keyBytes, valueBytes);
  }
  const body = Buffer.concat(parts);
  const frame = Buffer.alloc(22 + body.length + 4);
  frame.writeUInt8(0x4d, 0);
  frame.writeUInt8(0x44, 1);
  frame.writeUInt8(LEGACY_TYPE_BATCH, 2);
  frame.writeUInt16LE(0, 4);
  frame.writeUInt32LE(body.length, 6);
  frame.writeUInt32LE(0, 10);
  frame.writeBigInt64LE(0n, 14);
  body.copy(frame, 22);
  frame.writeUInt32LE(legacyCrc32(frame.subarray(2, frame.length - 4)), frame.length - 4);
  return frame;
}

function atom(id: string, scopeKey: string, noteId: string, text: string): Atom {
  return {
    id,
    noteId,
    scopeKey,
    nodeType: 'atom', spanStart: 0, spanEnd: 0,
    text,
    terms: [text],
    vector: { [text]: 1 },
    denseVector: undefined,
    conceptId: undefined,
    baseWeight: 1,
    confidence: 1,
    replayPriority: 0,
    pinned: false,
    suppressed: false,
    validFrom: 1,
    validUntil: undefined,
    isDeleted: false,
    createdAt: 1,
    lastActivatedAt: 1,
  };
}

function edge(id: string, from: string, to: string): Edge {
  return {
    id,
    from,
    to,
    kind: 'hebbian',
    weight: 1,
    strengthenCount: 1,
    validFrom: 1,
    validUntil: undefined,
    createdAt: 1,
    lastUsedAt: 1,
  };
}

function concept(id: string, scopeKey: string): Concept {
  return {
    id,
    scopeKey,
    nodeType: 'concept',
    label: id,
    labelSource: 'deterministic_v1',
    terms: [],
    vector: {},
    denseVector: undefined,
    atomIds: [],
    load: 0,
    readiness: 1,
    pinned: false,
    suppressed: false,
    validFrom: 1,
    validUntil: undefined,
    createdAt: 1,
    lastActivatedAt: 1,
  };
}

describe('AssociativeMemoryStore', () => {
  let root: string;

  beforeEach(async () => {
    root = await fsp.mkdtemp(join(os.tmpdir(), 'associative-memory-store-'));
  });

  afterEach(async () => {
    await fsp.rm(root, { recursive: true, force: true });
  });

  it('persists notes, atoms, concepts and edges', async () => {
    const store = await AssociativeMemoryStore.open('proj-a', root);
    await store.putNote(note('n1', 'proj-a', 'hello'));
    await store.putAtom(atom('a1', 'proj-a', 'n1', 'hello'));
    await store.putConcept(concept('c1', 'proj-a'));
    await store.putEdge(edge('a1>a2', 'a1', 'a2'));
    await store.close();

    const reopened = await AssociativeMemoryStore.open('proj-a', root);
    expect(reopened.listNotes().map((n) => n.id)).toEqual(['n1']);
    expect(reopened.listAtoms().map((a) => a.id)).toEqual(['a1']);
    expect(reopened.listConcepts().map((c) => c.id)).toEqual(['c1']);
    expect(reopened.listEdges().map((e) => e.id)).toEqual(['a1>a2']);
    await reopened.close();
  });

  it('isolates projects by scope key', async () => {
    const a = await AssociativeMemoryStore.open('proj-a', root);
    await a.putNote(note('n1', 'proj-a', 'hello'));
    const b = await AssociativeMemoryStore.open('proj-b', root);
    await b.putNote(note('n2', 'proj-b', 'world'));

    expect(a.listNotes().map((n) => n.id)).toEqual(['n1']);
    expect(b.listNotes().map((n) => n.id)).toEqual(['n2']);
    await a.close();
    await b.close();
  });

  it('clearGraph drops derived records but keeps notes', async () => {
    const store = await AssociativeMemoryStore.open('proj-a', root);
    await store.putNote(note('n1', 'proj-a', 'hello'));
    await store.putAtom(atom('a1', 'proj-a', 'n1', 'hello'));
    await store.putEdge(edge('a1>a2', 'a1', 'a2'));

    await store.clearGraph();

    expect(store.listAtoms()).toEqual([]);
    expect(store.listEdges()).toEqual([]);
    expect(store.listNotes().map((n) => n.id)).toEqual(['n1']);
    await store.close();
  });

  it('imports legacy MiniDb snapshot and WAL entries on first open', async () => {
    const dir = join(root, 'proj-legacy');
    await fsp.mkdir(dir, { recursive: true });
    const first = note('n1', 'proj-legacy', 'from snapshot');
    const second = note('n2', 'proj-legacy', 'from wal');
    const third = note('n3', 'proj-legacy', 'from batch');
    const snapshot = Buffer.concat([
      legacyFrame(LEGACY_TYPE_SET, 'note:n1', JSON.stringify(first)),
      legacyFrame(LEGACY_TYPE_SET, 'atom:a1', JSON.stringify(atom('a1', 'proj-legacy', 'n1', 'fact'))),
    ]);
    const wal = Buffer.concat([
      legacyFrame(LEGACY_TYPE_SET, 'note:n2', JSON.stringify(second)),
      legacyFrame(LEGACY_TYPE_DEL, 'note:n1'),
      legacyBatchFrame([{ type: LEGACY_TYPE_SET, key: 'note:n3', value: JSON.stringify(third) }]),
      Buffer.from([0x00, 0x01, 0x02]),
    ]);
    await fsp.writeFile(join(dir, 'db.snapshot'), snapshot);
    await fsp.writeFile(join(dir, 'db.wal'), wal);

    const store = await AssociativeMemoryStore.open('proj-legacy', root);
    expect(store.listNotes().map((entry) => entry.id).sort()).toEqual(['n2', 'n3']);
    expect(store.listAtoms().map((entry) => entry.id)).toEqual(['a1']);
    await store.close();
    expect(await fsp.readFile(join(dir, 'db.snapshot'))).toEqual(snapshot);
    expect(await fsp.readFile(join(dir, 'db.wal'))).toEqual(wal);

    const extra = legacyFrame(
      LEGACY_TYPE_SET,
      'note:n4',
      JSON.stringify(note('n4', 'proj-legacy', 'late')),
    );
    await fsp.writeFile(join(dir, 'db.wal'), Buffer.concat([wal, extra]));
    const reopened = await AssociativeMemoryStore.open('proj-legacy', root);
    expect(reopened.listNotes().map((entry) => entry.id).sort()).toEqual(['n2', 'n3']);
    await reopened.close();
  });

  it('keeps newer sqlite entries when importing legacy MiniDb data', async () => {
    const dir = join(root, 'proj-mix');
    const store = await AssociativeMemoryStore.open('proj-mix', root);
    await store.putNote(note('n1', 'proj-mix', 'new'));
    await store.close();
    await fsp.writeFile(
      join(dir, 'db.snapshot'),
      Buffer.concat([
        legacyFrame(LEGACY_TYPE_SET, 'note:n1', JSON.stringify(note('n1', 'proj-mix', 'old'))),
        legacyFrame(
          LEGACY_TYPE_SET,
          'note:n2',
          JSON.stringify(note('n2', 'proj-mix', 'legacy')),
        ),
      ]),
    );

    const reopened = await AssociativeMemoryStore.open('proj-mix', root);
    expect(reopened.getNote('n1')?.text).toBe('new');
    expect(reopened.getNote('n2')?.text).toBe('legacy');
    await reopened.close();
  });

  it('derives atom text from the note instead of persisting a second copy', async () => {
    const text = 'first fact\n\nsecond fact';
    const store = await AssociativeMemoryStore.open('proj-a', root);
    await store.putNote(note('n1', 'proj-a', text));
    await store.putAtom({
      ...atom('a1', 'proj-a', 'n1', text.slice(0, 10)),
      spanStart: 0,
      spanEnd: 10,
    });
    await store.putNote(note('n1', 'proj-a', `FIRST fact${text.slice(10)}`));
    await store.close();

    const reopened = await AssociativeMemoryStore.open('proj-a', root);
    expect(reopened.listAtoms()[0]?.text).toBe('FIRST fact');
    await reopened.close();
  });

  it('rolls back sqlite and in-memory indexes when runInTransaction throws', async () => {
    const store = await AssociativeMemoryStore.open('proj-tx', root);
    await store.putNote(note('n1', 'proj-tx', 'base'));
    await store.putAtom(atom('a1', 'proj-tx', 'n1', 'base'));
    await store.putEdge(edge('a1>a2', 'a1', 'a2'));

    expect(() => {
      store.runInTransaction(() => {
        void store.putAtom(atom('a2', 'proj-tx', 'n1', 'temp'));
        void store.putEdge(edge('a2>a3', 'a2', 'a3'));
        void store.putEdge({ ...edge('a1>a2', 'a3', 'a4') });
        void store.clearGraph();
        throw new Error('boom');
      });
    }).toThrow('boom');

    expect(store.listAtoms().map((entry) => entry.id)).toEqual(['a1']);
    expect(store.listEdges().map((entry) => entry.id)).toEqual(['a1>a2']);
    expect(store.edgesFrom(new Set(['a1'])).map((entry) => entry.id)).toEqual(['a1>a2']);
    expect(store.edgesFrom(new Set(['a2']))).toEqual([]);
    expect(store.edgesFrom(new Set(['a3']))).toEqual([]);

    expect(() => {
      store.runInTransaction(() => {
        void store.putAtom(atom('outer', 'proj-tx', 'n1', 'outer'));
        expect(() => {
          store.runInTransaction(() => {
            void store.putAtom(atom('inner', 'proj-tx', 'n1', 'inner'));
            void store.putEdge(edge('inner>a1', 'inner', 'a1'));
            throw new Error('inner-boom');
          });
        }).toThrow('inner-boom');
        expect(store.listAtoms().map((entry) => entry.id).sort()).toEqual(['a1', 'outer']);
        expect(store.edgesFrom(new Set(['inner']))).toEqual([]);
        throw new Error('outer-boom');
      });
    }).toThrow('outer-boom');

    expect(store.listAtoms().map((entry) => entry.id)).toEqual(['a1']);
    expect(store.edgesFrom(new Set(['a1'])).map((entry) => entry.id)).toEqual(['a1>a2']);
    await store.close();

    const reopened = await AssociativeMemoryStore.open('proj-tx', root);
    expect(reopened.listAtoms().map((entry) => entry.id)).toEqual(['a1']);
    expect(reopened.listEdges().map((entry) => entry.id)).toEqual(['a1>a2']);
    await reopened.close();
  });
});
