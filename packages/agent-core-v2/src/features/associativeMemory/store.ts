import { mkdir } from 'node:fs/promises';
import type { DatabaseSync } from 'node:sqlite';

import { join } from 'pathe';

import { migrateLegacyMinidbStore } from './minidbMigration';
import type { Atom, Concept, Cooccurrence, Edge, NoteRecord, Procedure } from './types';

const NOTE_PREFIX = 'note:';
const ATOM_PREFIX = 'atom:';
const CONCEPT_PREFIX = 'concept:';
const EDGE_PREFIX = 'edge:';
const COOC_PREFIX = 'cooc:';
const PROCEDURE_PREFIX = 'procedure:';
const STORE_FILE = 'associative-memory.sqlite';

export interface ProjectMemory {
  readonly atoms: readonly Atom[];
  readonly concepts: readonly Concept[];
  readonly edges: readonly Edge[];
  readonly notes: readonly NoteRecord[];
  readonly cooccurrences: readonly Cooccurrence[];
}

export class AssociativeMemoryStore {
  private db: DatabaseSync | undefined;
  private readonly atoms = new Map<string, Atom>();
  private readonly concepts = new Map<string, Concept>();
  private readonly edges = new Map<string, Edge>();
  private readonly bySource = new Map<string, Set<string>>();
  private readonly notes = new Map<string, NoteRecord>();
  private readonly coocs = new Map<string, Cooccurrence>();
  private readonly procedures = new Map<string, Procedure>();

  private constructor(
    readonly scopeKey: string,
    private readonly dir: string,
  ) {}

  static async open(scopeKey: string, storeRoot: string): Promise<AssociativeMemoryStore> {
    const store = new AssociativeMemoryStore(scopeKey, join(storeRoot, scopeKey));
    await mkdir(store.dir, { recursive: true });
    const { DatabaseSync } = await import('node:sqlite');
    const db = new DatabaseSync(join(store.dir, STORE_FILE), { timeout: 5_000 });
    try {
      db.exec(`
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA busy_timeout = 5000;
        CREATE TABLE IF NOT EXISTS kv (
          key TEXT PRIMARY KEY,
          value TEXT NOT NULL
        );
      `);
      await migrateLegacyMinidbStore(db, store.dir);
      store.db = db;
      store.load();
      return store;
    } catch (error) {
      try {
        db.close();
      } catch (closeError) {
        void closeError;
      }
      throw error;
    }
  }

  private load(): void {
    const db = this.requireDb();
    const rows = db.prepare('SELECT key, value FROM kv').all() as Array<{
      key: string;
      value: string;
    }>;
    const rawAtoms: Array<Partial<Atom>> = [];
    for (const row of rows) {
      if (row.key.startsWith(NOTE_PREFIX)) {
        const stored = JSON.parse(row.value) as Partial<NoteRecord>;
        if (stored.id === undefined) continue;
        const note: NoteRecord = { ...stored, source: stored.source ?? 'legacy' } as NoteRecord;
        this.notes.set(note.id, note);
      } else if (row.key.startsWith(ATOM_PREFIX)) {
        const stored = JSON.parse(row.value) as Partial<Atom>;
        if (stored.id !== undefined) rawAtoms.push(stored);
      } else if (row.key.startsWith(CONCEPT_PREFIX)) {
        const concept = JSON.parse(row.value) as Concept;
        this.concepts.set(concept.id, concept);
      } else if (row.key.startsWith(EDGE_PREFIX)) {
        const edge = JSON.parse(row.value) as Edge;
        this.edges.set(edge.id, edge);
        this.indexEdge(edge);
      } else if (row.key.startsWith(COOC_PREFIX)) {
        const cooc = JSON.parse(row.value) as Cooccurrence;
        this.coocs.set(cooc.key, cooc);
      } else if (row.key.startsWith(PROCEDURE_PREFIX)) {
        const procedure = JSON.parse(row.value) as Procedure;
        this.procedures.set(procedure.id, procedure);
      }
    }
    for (const stored of rawAtoms) {
      if (stored.id === undefined) continue;
      const note = stored.noteId === undefined ? undefined : this.notes.get(stored.noteId);
      const text =
        note !== undefined && stored.spanStart !== undefined && stored.spanEnd !== undefined
          ? note.text.slice(stored.spanStart, stored.spanEnd)
          : (stored.text ?? '');
      this.atoms.set(stored.id, { ...stored, text } as Atom);
    }
  }

  private putKv(key: string, value: unknown): void {
    this.requireDb()
      .prepare(
        `INSERT INTO kv (key, value) VALUES (?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value`,
      )
      .run(key, JSON.stringify(value));
  }

  private delKv(key: string): void {
    this.requireDb().prepare('DELETE FROM kv WHERE key = ?').run(key);
  }

  listAtoms(): readonly Atom[] {
    return [...this.atoms.values()];
  }

  listConcepts(): readonly Concept[] {
    return [...this.concepts.values()];
  }

  private indexEdge(edge: Edge): void {
    let ids = this.bySource.get(edge.from);
    if (ids === undefined) {
      ids = new Set();
      this.bySource.set(edge.from, ids);
    }
    ids.add(edge.id);
  }

  edgesFrom(sources: ReadonlySet<string>): readonly Edge[] {
    const out: Edge[] = [];
    for (const source of sources) {
      for (const id of this.bySource.get(source) ?? []) {
        const edge = this.edges.get(id);
        if (edge !== undefined) out.push(edge);
      }
    }
    return out;
  }

  listEdges(): readonly Edge[] {
    return [...this.edges.values()];
  }

  listNotes(): readonly NoteRecord[] {
    return [...this.notes.values()];
  }

  listCooccurrences(): readonly Cooccurrence[] {
    return [...this.coocs.values()];
  }

  listProcedures(): readonly Procedure[] {
    return [...this.procedures.values()];
  }

  getProcedure(id: string): Procedure | undefined {
    return this.procedures.get(id);
  }

  getAtom(id: string): Atom | undefined {
    return this.atoms.get(id);
  }

  getEdge(id: string): Edge | undefined {
    return this.edges.get(id);
  }

  getConcept(id: string): Concept | undefined {
    return this.concepts.get(id);
  }

  getNote(id: string): NoteRecord | undefined {
    return this.notes.get(id);
  }

  snapshot(): ProjectMemory {
    return {
      atoms: this.listAtoms(),
      concepts: this.listConcepts(),
      edges: this.listEdges(),
      notes: this.listNotes(),
      cooccurrences: this.listCooccurrences(),
    };
  }

  putNote(note: NoteRecord): Promise<void> {
    this.notes.set(note.id, note);
    this.putKv(`${NOTE_PREFIX}${note.id}`, note);
    return Promise.resolve();
  }

  getCooccurrence(key: string): Cooccurrence | undefined {
    return this.coocs.get(key);
  }

  putAtom(atom: Atom): Promise<void> {
    this.atoms.set(atom.id, atom);
    const persisted: Record<string, unknown> = { ...atom };
    delete persisted['text'];
    this.putKv(`${ATOM_PREFIX}${atom.id}`, persisted);
    return Promise.resolve();
  }

  putConcept(concept: Concept): Promise<void> {
    this.concepts.set(concept.id, concept);
    this.putKv(`${CONCEPT_PREFIX}${concept.id}`, concept);
    return Promise.resolve();
  }

  putEdge(edge: Edge): Promise<void> {
    this.edges.set(edge.id, edge);
    this.indexEdge(edge);
    this.putKv(`${EDGE_PREFIX}${edge.id}`, edge);
    return Promise.resolve();
  }

  putCooccurrence(cooc: Cooccurrence): Promise<void> {
    this.coocs.set(cooc.key, cooc);
    this.putKv(`${COOC_PREFIX}${cooc.key}`, cooc);
    return Promise.resolve();
  }

  putProcedure(procedure: Procedure): Promise<void> {
    this.procedures.set(procedure.id, procedure);
    this.putKv(`${PROCEDURE_PREFIX}${procedure.id}`, procedure);
    return Promise.resolve();
  }

  deleteAtom(id: string): Promise<void> {
    this.atoms.delete(id);
    this.delKv(`${ATOM_PREFIX}${id}`);
    return Promise.resolve();
  }

  deleteEdge(id: string): Promise<void> {
    const existing = this.edges.get(id);
    if (existing !== undefined) this.bySource.get(existing.from)?.delete(id);
    this.edges.delete(id);
    this.delKv(`${EDGE_PREFIX}${id}`);
    return Promise.resolve();
  }

  deleteNote(id: string): Promise<void> {
    this.notes.delete(id);
    this.delKv(`${NOTE_PREFIX}${id}`);
    return Promise.resolve();
  }

  deleteConcept(id: string): Promise<void> {
    this.concepts.delete(id);
    this.delKv(`${CONCEPT_PREFIX}${id}`);
    return Promise.resolve();
  }

  deleteCooccurrence(key: string): Promise<void> {
    this.coocs.delete(key);
    this.delKv(`${COOC_PREFIX}${key}`);
    return Promise.resolve();
  }

  deleteProcedure(id: string): Promise<void> {
    this.procedures.delete(id);
    this.delKv(`${PROCEDURE_PREFIX}${id}`);
    return Promise.resolve();
  }

  clearGraph(): Promise<void> {
    const db = this.requireDb();
    db.exec('BEGIN IMMEDIATE');
    try {
      const del = db.prepare('DELETE FROM kv WHERE key = ?');
      for (const key of this.atoms.keys()) del.run(`${ATOM_PREFIX}${key}`);
      for (const key of this.concepts.keys()) del.run(`${CONCEPT_PREFIX}${key}`);
      for (const key of this.edges.keys()) del.run(`${EDGE_PREFIX}${key}`);
      for (const key of this.coocs.keys()) del.run(`${COOC_PREFIX}${key}`);
      for (const key of this.procedures.keys()) del.run(`${PROCEDURE_PREFIX}${key}`);
      db.exec('COMMIT');
    } catch (error) {
      db.exec('ROLLBACK');
      throw error;
    }
    this.atoms.clear();
    this.concepts.clear();
    this.edges.clear();
    this.coocs.clear();
    this.procedures.clear();
    return Promise.resolve();
  }

  close(): Promise<void> {
    this.closeSync();
    return Promise.resolve();
  }

  closeSync(): void {
    this.db?.close();
    this.db = undefined;
  }

  private requireDb(): DatabaseSync {
    if (this.db === undefined) throw new Error('associative memory store is closed');
    return this.db;
  }
}
