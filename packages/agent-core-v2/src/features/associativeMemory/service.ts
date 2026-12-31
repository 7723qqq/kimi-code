import { writeFile } from 'node:fs/promises';

import { join } from 'pathe';
import { ulid } from 'ulid';

import { createDecorator, type LiveRef, ref } from '#/_base/di/instantiation';
import { Disposable, toDisposable } from '#/_base/di/lifecycle';
import { ScopeActivation, registerScopedService } from '#/_base/di/scope';
import { ILogService } from '#/_base/log/log';
import { IAgentContextMemoryService } from '#/agent/contextMemory/contextMemory';
import { latestUserPromptText } from '#/agent/contextMemory/conversationTime';
import { alreadyRendered, markRendered } from '#/agent/injection/renderedLines';
import { IBootstrapService } from '#/app/bootstrap/bootstrap';
import { IConfigService } from '#/app/config/config';
import { IFlagService } from '#/app/flag/flag';
import {
  isPromptPredictionEnabled,
  PROMPT_PREDICTION_DEFAULT_CLIENT_KINDS,
} from '#/features/promptPrediction/configSection';
import { legacyProjectIdFromCwd, projectIdFromCwd } from '#/app/memory/memoryPaths';
import { IMemoryStore } from '#/app/memory/memoryStore';
import { LifecycleScope } from '#/app/scopes';
import { IAgentReminderService } from '#/features/reminder/reminderService';
import { ISessionContext } from '#/session/sessionContext/sessionContext';

import { accessibility } from './accessibility';
import { activate } from './activate';
import { recentActivity } from './activity';
import type { AuditEntry } from './audit';
import { appendAudit, auditPath, readAudit, type AuditKind } from './audit';
import { clusterIncremental, coocClusterThreshold } from './cluster';
import {
  applyWriteRules,
  codeAllowsEmbeddings,
  filterRecallItems,
  orderConflictGroups,
} from './code';
import { DEFAULT_CODE } from './code/defaults';
import { loadCodeFile } from './code/load';
import {
  approveProposal as approveProposalInStore,
  proposeRule as proposeRuleInStore,
} from './code/proposals';
import {
  applyDecay,
  applyMotivatedForgetting,
  applySleepDownscale,
  pruneCooccurrences,
  pruneEdges,
  restoreCaptured,
} from './decay';
import { noteFingerprint, noteTerms } from './dedupe';
import {
  createHttpEmbeddingsClient,
  EMBEDDINGS_MODEL_ENV,
  resolveEmbeddingsOptions,
  resolveEmbeddingsReranker,
  resolveInterferenceThreshold,
  type EmbeddingsClient,
} from './embeddings';
import { createHttpEdgeCoProcessorClient } from '#/features/edgeCoProcessor/client';
import { EDGE_LLM_ENABLED_ENV, resolveEdgeCoProcessorOptions } from '#/features/edgeCoProcessor/config';
import {
  getInProcessEdgeNativeRuntime,
  type InProcessEdgeNativeRuntime,
} from '#/features/edgeCoProcessor/nativeRuntime';
import type { IEdgeCoProcessorClient } from '#/features/edgeCoProcessor/types';
import { CuePrefetch } from './cuePrefetch';
import { proposeConceptLabelWithEdge, shouldSupersedeWithEdge } from './edgeHooks';
import { encodeAtoms } from './encode';
import { resolveEnergyReranker } from './energyReranker';
import { ASSOCIATIVE_MEMORY_FLAG_ID } from './flag';
import { classifyGating } from './gating';
import { updateConfidence } from './metacognition';
import { ASSOCIATIVE_MEMORY_PARAMS } from './params';
import { distillProcedures } from './procedure';
import { MEMORY_DATA_BOUNDARY, renderRecall } from './render';
import { interleave, rankByNeedGain } from './scheduler';
import { collectSchemaLinks } from './schema';
import { AssociativeMemoryStore, isLiveAtom } from './store';
import { compareByText } from './terms';
import { hebbianConnect, sharesContentTerm } from './train';
import type {
  AssociativeMemoryExport,
  AssociativeMemoryList,
  AssociativeMemoryStats,
  Atom,
  Concept,
  Cooccurrence,
  Edge,
  HardRule,
  ListOptions,
  MemoryCode,
  MemoryScopeSelector,
  NoteRecord,
  RecallQuery,
  RecallReranker,
  RecallResult,
  RecallTraceNode,
  ReconsolidateResult,
  ReplayResult,
  WriteResult,
  RecallDrop,
  RecallItem,
  MemorySource,
} from './types';
import { averageDense, computeDf, cosine } from './vector';
import { WorkingBuffer } from './workingBuffer';

export interface IAssociativeMemoryService {
  readonly _serviceBrand: undefined;
  writeNote(text: string, scope?: MemoryScopeSelector, source?: MemorySource): Promise<WriteResult>;
  recall(query: RecallQuery): Promise<RecallResult>;
  prefetchCue(cue: string, signal?: AbortSignal): Promise<void>;
  pin(id: string): Promise<void>;
  forget(id: string): Promise<void>;
  list(options: ListOptions): Promise<AssociativeMemoryList>;
  export(scope?: MemoryScopeSelector): Promise<AssociativeMemoryExport>;
  replay(limit?: number): Promise<ReplayResult>;
  reconsolidate(
    targetId: string | undefined,
    text: string,
    scope?: MemoryScopeSelector,
  ): Promise<ReconsolidateResult>;
  audit(limit?: number): Promise<readonly AuditEntry[]>;
  proposeRule(rule: unknown): Promise<void>;
  approveProposal(index: number): Promise<HardRule>;
  labelConcept(id: string, label: string): Promise<void>;
  stats(scope?: MemoryScopeSelector): Promise<AssociativeMemoryStats>;
  rebuild(scope?: MemoryScopeSelector): Promise<void>;
  explain(query: RecallQuery): Promise<{
    readonly trace: readonly RecallTraceNode[];
    readonly dropped: readonly RecallDrop[];
  }>;
  signalBlock(message: string): Promise<string>;
  codeBlock(): Promise<string>;
}

export const IAssociativeMemoryService = createDecorator<IAssociativeMemoryService>(
  'associativeMemoryService',
);

const storeRootName = 'associative-memory';
const codeFileName = 'code.md';
const globalScopeKey = 'global';
const RECONSOLIDATE_THRESHOLD = 0.5;
const EMBEDDINGS_RETRY_MS = 60_000;
const DENSE_BACKFILL_BATCH = 32;
const MAINTAIN_INTERVAL_MS = 6 * 60 * 60 * 1000;
const MAINTAIN_EVERY_WRITES = 8;
const CONFIDENCE_RATE = 0.2;
const COOC_CONTEXT_LIMIT = 24;
const ACTIVATION_COOC_LIMIT = 8;
const AUDIT_ID_LIMIT = 50;
const CONSOLIDATION_POOL = 16;
const CONSOLIDATION_PAIR_BUDGET = 96;
const MAX_ATOMS = 4000;
const AUDIT_TEXT_LIMIT = 400;

function mostRecent(atoms: readonly Atom[], limit: number): readonly Atom[] {
  const kept: Atom[] = [];
  for (const atom of atoms) {
    let index = kept.length;
    while (index > 0) {
      const previous = kept[index - 1]!;
      const newer =
        atom.lastActivatedAt > previous.lastActivatedAt ||
        (atom.lastActivatedAt === previous.lastActivatedAt && compareByText(atom, previous) < 0);
      if (!newer) break;
      index -= 1;
    }
    if (index >= limit) continue;
    kept.splice(index, 0, atom);
    if (kept.length > limit) kept.pop();
  }
  return kept;
}
const MAX_NOTES = 8000;
const stores = new Map<string, StoreHandle>();

interface StoreHandle {
  readonly key: string;
  readonly pending: Promise<AssociativeMemoryStore>;
  resolved?: AssociativeMemoryStore;
  refs: number;
}

function acquireStore(
  key: string,
  open: () => Promise<AssociativeMemoryStore>,
): StoreHandle {
  let handle = stores.get(key);
  if (handle === undefined) {
    const created: StoreHandle = {
      key,
      pending: open().then((store) => {
        created.resolved = store;
        return store;
      }),
      refs: 0,
    };
    handle = created;
    stores.set(key, created);
    created.pending.catch(() => {
      if (stores.get(key) === created) stores.delete(key);
    });
  }
  handle.refs += 1;
  return handle;
}

function closeStoreHandle(handle: StoreHandle): void {
  if (handle.resolved !== undefined) {
    handle.resolved.closeSync();
    return;
  }
  void handle.pending.then(
    (store) => store.closeSync(),
    () => undefined,
  );
}

function releaseStore(handle: StoreHandle): void {
  handle.refs = Math.max(0, handle.refs - 1);
  if (handle.refs > 0) return;
  if (stores.get(handle.key) === handle) stores.delete(handle.key);
  closeStoreHandle(handle);
}

function closeStoreForRename(key: string): Promise<void> {
  const handle = stores.get(key);
  if (handle === undefined) return Promise.resolve();
  stores.delete(key);
  handle.refs = 0;
  if (handle.resolved !== undefined) {
    handle.resolved.closeSync();
    return Promise.resolve();
  }
  return handle.pending.then(
    (store) => store.closeSync(),
    () => undefined,
  );
}

const noteShapes = new WeakMap<NoteRecord, { fingerprint: string; terms: readonly string[] }>();

function noteShape(note: NoteRecord): { fingerprint: string; terms: readonly string[] } {
  const cached = noteShapes.get(note);
  if (cached !== undefined) return cached;
  const shape = { fingerprint: noteFingerprint(note.text), terms: noteTerms(note.text) };
  noteShapes.set(note, shape);
  return shape;
}

export class AssociativeMemoryService extends Disposable implements IAssociativeMemoryService {
  declare readonly _serviceBrand: undefined;

  private code: MemoryCode = DEFAULT_CODE;
  private codeLoaded = false;
  private codeMtimeMs = 0;
  private queue: Promise<unknown> = Promise.resolve();
  private migratedProjectScope = false;
  private legacyMemoryImported = false;
  private legacyImportPromise: Promise<void> | undefined;
  private readonly importedLegacyPaths = new Set<string>();
  private readonly cuePrefetch: CuePrefetch;
  private nativeEmbeddings: InProcessEdgeNativeRuntime | undefined;
  private embeddingsClient: EmbeddingsClient | undefined;
  private embeddingsResolved = false;
  private embeddingsResolvedAt = 0;
  private embeddingsBlockedLogged = false;
  private edgeClient: IEdgeCoProcessorClient | undefined;
  private edgeResolved = false;
  private edgeResolvedAt = 0;
  private readonly labelingInFlight = new Set<string>();
  private embeddingReranker: RecallReranker | null | undefined = undefined;
  private embeddingRerankerWarned = false;
  private lastMaintainedAt = 0;
  private lastWriteText: string | undefined;
  private lastRecallCue: string | undefined;
  private lastGatingMode = 'retrieve';
  private writesSinceMaintain = 0;
  private readonly storeHandles = new Map<string, StoreHandle>();
  private readonly storePending = new Map<string, Promise<AssociativeMemoryStore>>();
  private lastRecallIds: readonly string[] = [];
  private previousRecallIds: readonly string[] = [];
  private readonly working = new WorkingBuffer(24, 6 * 60 * 60 * 1000);

  constructor(
    @IBootstrapService private readonly bootstrap: IBootstrapService,
    @IFlagService private readonly flags: IFlagService,
    @ILogService private readonly log: ILogService,
    @IAgentReminderService private readonly reminders: IAgentReminderService,
    @IAgentContextMemoryService private readonly contextMemory: IAgentContextMemoryService,
    @ISessionContext private readonly session: ISessionContext,
    @IMemoryStore private readonly memoryStore: IMemoryStore,
    @ref(IConfigService) private readonly config?: LiveRef<IConfigService>,
  ) {
    super();
    this.cuePrefetch = this._register(
      new CuePrefetch(
        flags,
        () => this.now(),
        () => this.ensureCode(),
        () => {
          const cfg = this.config?.current;
          if (cfg === undefined) {
            return (
              this.bootstrap.clientKind === undefined ||
              PROMPT_PREDICTION_DEFAULT_CLIENT_KINDS.has(this.bootstrap.clientKind)
            );
          }
          return isPromptPredictionEnabled(cfg, this.bootstrap);
        },
      ),
    );
    this.reminders.register('associative_memory_signal', ({ isNewTurn }) => {
      if (!isNewTurn) return;
      try {
        return this.signalBlock(this.lastUserText());
      } catch {
        return;
      }
    });
    this._register(
      toDisposable(() => {
        for (const handle of this.storeHandles.values()) releaseStore(handle);
        this.storeHandles.clear();
        this.storePending.clear();
      }),
    );
  }

  protected now(): number {
    return Date.now();
  }

  private async importLegacyMemory(): Promise<void> {
    if (this.legacyMemoryImported) return;
    if (!this.enabled()) return;
    this.legacyImportPromise ??= this.runImportLegacyMemory().finally(() => {
      this.legacyImportPromise = undefined;
    });
    await this.legacyImportPromise;
  }

  private async runImportLegacyMemory(): Promise<void> {
    if (this.legacyMemoryImported) return;
    let paths: readonly string[];
    try {
      paths = await this.memoryStore.list();
    } catch (error) {
      this.log.warn('associativeMemory.importLegacy.failed', { error });
      return;
    }
    const cwd = this.session.cwd || this.bootstrap.cwd;
    const allowedProjectIds = new Set<string>([
      this.projectKey(),
      legacyProjectIdFromCwd(cwd),
      legacyProjectIdFromCwd(this.bootstrap.cwd),
      projectIdFromCwd(this.bootstrap.cwd),
    ]);
    let failed = 0;
    for (const path of paths) {
      if (this.importedLegacyPaths.has(path)) continue;
      try {
        const entry = await this.memoryStore.get(path);
        if (entry === undefined) {
          this.importedLegacyPaths.add(path);
          continue;
        }
        if (entry.scope === 'project' && entry.scopeId.length > 0 && !allowedProjectIds.has(entry.scopeId)) {
          this.importedLegacyPaths.add(path);
          continue;
        }
        if (entry.scope === 'session' && entry.scopeId.length > 0 && entry.scopeId !== this.session.sessionId) {
          this.importedLegacyPaths.add(path);
          continue;
        }
        await this.writeNoteInner(entry.body, entry.scope === 'global' ? 'global' : 'project', 'legacy');
        this.importedLegacyPaths.add(path);
      } catch (error) {
        failed += 1;
        this.log.warn('associativeMemory.importLegacy.entryFailed', { path, error });
      }
    }
    if (failed === 0) this.legacyMemoryImported = true;
    this.memoryStore.setReadOnly(true);
  }

  async writeNote(
    text: string,
    scope: MemoryScopeSelector = 'project',
    source: MemorySource = 'user',
  ): Promise<WriteResult> {
    if (!this.enabled() || text.trim().length === 0) {
      return { noteId: '', atomIds: [], blockedByCode: false, scope, decision: 'noop' };
    }
    await this.importLegacyMemory();
    return this.writeNoteInner(text, scope, source);
  }

  private async writeNoteInner(
    text: string,
    scope: MemoryScopeSelector = 'project',
    source: MemorySource = 'user',
  ): Promise<WriteResult> {
    if (!this.enabled() || text.trim().length === 0) {
      return { noteId: '', atomIds: [], blockedByCode: false, scope, decision: 'noop' };
    }
    const code = await this.ensureCode();
    const gate = applyWriteRules(text, code.rules);
    if (!gate.allowed) {
      const gating = classifyGating({
        sameCueRepeated: false,
        unstableRecall: false,
        newScopeOrTopic: false,
        positiveFeedback: false,
      });
      await this.recordAudit('write_blocked', {
        scope,
        rules: gate.matches.map((rule) => rule.id),
        gating: gating.mode,
      });
      return { noteId: '', atomIds: [], blockedByCode: true, scope, decision: 'blocked' };
    }
    const store = await this.ensureStore(
      scope === 'global' ? globalScopeKey : await this.projectScopeKey(),
    );
    const now = this.now();
    const scopeKey = store.scopeKey;
    const gating = classifyGating({
      sameCueRepeated:
        this.lastWriteText !== undefined &&
        noteFingerprint(this.lastWriteText) === noteFingerprint(text),
      unstableRecall: this.lastRecallIds.length === 0 && store.listNotes().length > 0,
      newScopeOrTopic: store.listNotes().length === 0,
      positiveFeedback: false,
    });
    this.lastWriteText = text;

    const candidate = this.findMergeCandidate(store, text);
    if (candidate !== undefined) {
      this.reinforceNote(store, candidate.note, now);
      await this.recordAudit('write_noop', {
        scope,
        noteId: candidate.note.id,
        discarded: text.slice(0, AUDIT_TEXT_LIMIT),
        gating: gating.mode,
      });
      return {
        noteId: candidate.note.id,
        atomIds: [],
        blockedByCode: false,
        scope,
        decision: 'noop',
      };
    }

    const note: NoteRecord = {
      id: `note_${ulid()}`,
      scopeKey,
      text,
      createdAt: now,
      source,
    };
    await store.putNote(note);
    const atomIds = await this.enqueue(() => this.trainNote(store, note));
    await this.recordAudit('write_allowed', {
      scope,
      noteId: note.id,
      atoms: atomIds.length,
      gating: gating.mode,
    });
    return {
      noteId: note.id,
      atomIds: [...atomIds],
      blockedByCode: false,
      scope,
      decision: 'added',
    };
  }

  private async recordActivationCooccurrence(
    stores: readonly AssociativeMemoryStore[],
    items: readonly RecallItem[],
    now: number,
  ): Promise<void> {
    const ids = items
      .filter((item) => item.kind === 'atom')
      .slice(0, ACTIVATION_COOC_LIMIT)
      .map((item) => item.id);
    if (ids.length < 2) return;
    for (const store of stores) {
      const owned = ids.filter((id) => isLiveAtom(store.getAtom(id)));
      if (owned.length < 2) continue;
      const threshold = coocClusterThreshold(ASSOCIATIVE_MEMORY_PARAMS);
      let crossed = false;
      store.runInTransaction(() => {
        for (let left = 0; left < owned.length; left += 1) {
          for (let right = left + 1; right < owned.length; right += 1) {
            if (this.observePair(store, owned[left]!, owned[right]!, now) === threshold) crossed = true;
          }
        }
      });
      if (crossed) await this.refreshConcepts(store, now);
    }
  }

  private async applyClusterResult(
    store: AssociativeMemoryStore,
    cluster: ReturnType<typeof clusterIncremental>,
  ): Promise<void> {
    const nextConceptIds = new Set(cluster.concepts.map((concept) => concept.id));
    const nextEdgeIds = new Set(cluster.edges.map((edge) => edge.id));
    store.runInTransaction(() => {
      for (const existing of store.listConcepts()) {
        if (!nextConceptIds.has(existing.id)) void store.deleteConcept(existing.id);
      }
      for (const edge of store.listEdges()) {
        if (edge.kind === 'concept' && !nextEdgeIds.has(edge.id)) void store.deleteEdge(edge.id);
      }
      for (const concept of cluster.concepts) void store.putConcept(concept);
      for (const edge of cluster.edges) void store.putEdge(edge);
    });
    const candidates = cluster.concepts
      .filter(
        (concept) =>
          concept.labelSource === 'deterministic_v1' && !this.labelingInFlight.has(concept.id),
      )
      .slice(0, 2);
    if (candidates.length > 0) {
      for (const concept of candidates) {
        void this.labelConceptWithEdge(store, concept);
      }
    }
  }

  private async labelConceptWithEdge(
    store: AssociativeMemoryStore,
    concept: Concept,
  ): Promise<void> {
    const edgeOpts = resolveEdgeCoProcessorOptions(this.bootstrap);
    if (edgeOpts === undefined) return;
    if (edgeOpts.mode === 'sidecar') {
      try {
        const health = await fetch(`${edgeOpts.baseUrl}/health`, {
          signal: AbortSignal.timeout(250),
        });
        if (!health.ok) return;
        const payload = (await health.json()) as { readonly upstreamRunning?: boolean };
        if (payload.upstreamRunning === false) return;
      } catch {
        return;
      }
    }
    const edge = this.ensureEdgeClient();
    if (edge === undefined) return;
    this.labelingInFlight.add(concept.id);
    try {
      const texts = concept.atomIds
        .map((atomId) => store.getAtom(atomId)?.text)
        .filter((text): text is string => text !== undefined && text.length > 0);
      const proposed = await proposeConceptLabelWithEdge(edge, texts);
      if (proposed !== undefined) {
        await this.labelConcept(concept.id, proposed);
      }
    } catch (error) {
      this.backoffEdgeClient();
      this.log.warn('associative memory edge concept labeling failed', { error });
    } finally {
      this.labelingInFlight.delete(concept.id);
    }
  }

  private async persistSchemaLinks(
    stores: readonly AssociativeMemoryStore[],
    trace: readonly RecallTraceNode[],
    now: number,
  ): Promise<void> {
    for (const link of collectSchemaLinks(trace, ASSOCIATIVE_MEMORY_PARAMS)) {
      const id = `${link.from}?${link.to}`;
      for (const store of stores) {
        if (!isLiveAtom(store.getAtom(link.from)) || !isLiveAtom(store.getAtom(link.to))) continue;
        const existing = store.getEdge(id);
        await store.putEdge({
          id,
          from: link.from,
          to: link.to,
          kind: 'schema',
          weight: 1 / link.hops,
          strengthenCount: (existing?.strengthenCount ?? 0) + 1,
          validFrom: existing?.validFrom ?? now,
          validUntil: undefined,
          createdAt: existing?.createdAt ?? now,
          lastUsedAt: now,
        });
        break;
      }
    }
  }

  private async touchInjected(
    stores: readonly AssociativeMemoryStore[],
    items: readonly RecallItem[],
    now: number,
  ): Promise<void> {
    const ids = items
      .filter((item) => item.kind === 'atom')
      .slice(0, ACTIVATION_COOC_LIMIT)
      .map((item) => item.id);
    if (ids.length === 0) return;
    for (const store of stores) {
      for (const id of ids) {
        const atom = store.getAtom(id);
        if (atom === undefined) continue;
        await store.putAtom({ ...atom, lastActivatedAt: now });
      }
    }
  }

  private reinforceRecalled(
    stores: readonly AssociativeMemoryStore[],
    items: readonly { readonly id: string }[],
    now: number,
  ): void {
    const recalled = new Set(items.map((item) => item.id));
    if (recalled.size === 0) return;
    for (const store of stores) {
      store.runInTransaction(() => {
        for (const edge of store.listEdges()) {
          if (edge.kind === 'supersede' || edge.kind === 'inhibits') continue;
          if (!recalled.has(edge.from) || !recalled.has(edge.to)) continue;
          const strengthenCount = edge.strengthenCount + 1;
          void store.putEdge({
            ...edge,
            weight: Math.min(
              ASSOCIATIVE_MEMORY_PARAMS.maxEdgeWeight,
              edge.weight + ASSOCIATIVE_MEMORY_PARAMS.baseLearningRate / strengthenCount,
            ),
            strengthenCount,
            lastUsedAt: now,
          });
        }
        for (const id of recalled) {
          const atom = store.getAtom(id);
          if (isLiveAtom(atom)) void store.putAtom({ ...atom, lastActivatedAt: now });
        }
      });
    }
  }

  private findMergeCandidate(
    store: AssociativeMemoryStore,
    text: string,
  ): { readonly note: NoteRecord } | undefined {
    const fingerprint = noteFingerprint(text);
    for (const note of store.listNotes()) {
      if (noteShape(note).fingerprint === fingerprint) return { note };
    }
    return undefined;
  }

  private reinforceNote(store: AssociativeMemoryStore, note: NoteRecord, now: number): void {
    store.runInTransaction(() => {
      for (const atom of store.listLiveAtoms()) {
        if (atom.noteId !== note.id) continue;
        void store.putAtom({ ...atom, lastActivatedAt: now });
      }
    });
  }

  private detachAtomLinks(
    store: AssociativeMemoryStore,
    doomed: ReadonlySet<string>,
    keepHistory = false,
  ): void {
    const detached = new Set(doomed);
    for (const procedure of store.listProcedures()) {
      if (!procedure.stepIds.some((id) => doomed.has(id))) continue;
      detached.add(procedure.id);
      void store.deleteProcedure(procedure.id);
    }
    for (const concept of store.listConcepts()) {
      if (!concept.atomIds.some((id) => doomed.has(id))) continue;
      detached.add(concept.id);
      void store.deleteConcept(concept.id);
    }
    for (const edge of store.listEdges()) {
      if (keepHistory && (edge.kind === 'supersede' || edge.kind === 'inhibits')) continue;
      if (detached.has(edge.from) || detached.has(edge.to)) void store.deleteEdge(edge.id);
    }
    for (const cooc of store.listCooccurrences()) {
      if (doomed.has(cooc.a) || doomed.has(cooc.b)) void store.deleteCooccurrence(cooc.key);
    }
  }

  private retireAtoms(
    store: AssociativeMemoryStore,
    doomed: ReadonlySet<string>,
    now: number,
  ): void {
    store.runInTransaction(() => {
      this.detachAtomLinks(store, doomed);
      for (const id of doomed) {
        const atom = store.getAtom(id);
        if (!isLiveAtom(atom)) continue;
        void store.putAtom({ ...atom, suppressed: true, validUntil: now });
      }
    });
  }

  private async forgetDerived(store: AssociativeMemoryStore, id: string): Promise<void> {
    for (const edge of store.listEdges()) {
      if (edge.from === id || edge.to === id) await store.deleteEdge(edge.id);
    }
    await store.deleteConcept(id);
    await store.deleteProcedure(id);
  }

  async prefetchCue(cue: string, signal?: AbortSignal): Promise<void> {
    if (this.embeddingsResolved && this.embeddingsClient === undefined &&
      this.now() - this.embeddingsResolvedAt < EMBEDDINGS_RETRY_MS) return;
    try {
      await this.cuePrefetch.prepare(cue, signal);
    } catch {
      this.log.debug('associative memory cue prefetch unavailable');
    }
  }

  async recall(query: RecallQuery): Promise<RecallResult> {
    if (!this.enabled()) {
      this.cuePrefetch.clear();
      return { items: [], trace: [] };
    }
    await this.importLegacyMemory();
    const code = await this.ensureCode();
    const scoped = await this.storesFor(query.scope);
    await this.maybeMaintain(scoped);
    const gating = classifyGating({
      sameCueRepeated: this.lastRecallCue === query.cue,
      unstableRecall:
        this.previousRecallIds.length > 0 &&
        (this.previousRecallIds.length !== this.lastRecallIds.length ||
          this.previousRecallIds.some((id, index) => id !== this.lastRecallIds[index])),
      newScopeOrTopic: false,
      positiveFeedback: false,
    });
    this.lastRecallCue = query.cue;
    this.lastGatingMode = gating.mode;
    let cueDense: readonly number[] | undefined;
    let embeddings: EmbeddingsClient | undefined;
    try {
      embeddings = await this.ensureEmbeddings();
      const prepared = this.cuePrefetch.take(query.cue, this.nativeEmbeddings);
      if (embeddings !== undefined) cueDense = prepared ?? (await embeddings.embed([query.cue]))[0];
    } catch (error) {
      this.backoffEmbeddings();
      this.log.warn('associative memory cue embedding failed; using sparse matching', { error });
    }
    if (embeddings !== undefined && cueDense !== undefined) {
      try {
        const client = embeddings;
        const dimension = cueDense.length;
        await this.enqueue(() => this.backfillDenseVectors(client, scoped, dimension));
      } catch (error) {
        this.backoffEmbeddings();
        this.log.warn('associative memory dense vector backfill failed', { error });
      }
    }
    const reranker = this.resolveEmbeddingReranker(cueDense);
    const result = activate(
      query,
      scoped.flatMap((store) => store.listAtoms()),
      scoped.flatMap((store) => store.listLiveConcepts()),
      scoped.flatMap((store) => store.listEdges()),
      ASSOCIATIVE_MEMORY_PARAMS,
      this.now(),
      scoped.flatMap((store) => store.listLiveProcedures()),
      cueDense,
      reranker,
    );
    await this.persistSchemaLinks(scoped, result.trace, this.now());
    const ruled = filterRecallItems(result.items, code.rules);
    const items = orderConflictGroups(ruled.kept, code.rules);
    this.previousRecallIds = this.lastRecallIds;
    this.lastRecallIds = items.map((item) => item.id);
    if (query.reinforce === true) {
      this.reinforceRecalled(scoped, items, this.now());
      await this.recordActivationCooccurrence(scoped, items, this.now());
    }
    if (ruled.dropped.length > 0) {
      await this.recordAudit('recall_filtered', { removed: ruled.dropped.length });
    }
    return { items, trace: result.trace, dropped: ruled.dropped };
  }

  async signalBlock(message: string): Promise<string> {
    if (!this.enabled() || message.trim().length === 0) return '';
    try {
      const result = await this.recall({
        cue: message,
        limit: ASSOCIATIVE_MEMORY_PARAMS.topK,
        maxTokens: ASSOCIATIVE_MEMORY_PARAMS.injectionMaxTokens,
        includeHistory: false,
        scope: 'all',
      });
      const sessionKey = this.session.sessionId;
      const injectedAt = this.now();
      this.working.touch(message, injectedAt);
      const sources = new Map<string, MemorySource>();
      for (const store of await this.storesFor('all')) {
        for (const note of store.listNotes()) sources.set(note.id, note.source);
      }
      const injectable = new Set<MemorySource>(['user', 'legacy']);
      const trusted = result.items.filter((item) => {
        const source = sources.get(item.noteId);
        return source !== undefined && injectable.has(source);
      });
      if (trusted.length !== result.items.length) {
        await this.recordAudit('injection_filtered', {
          removed: result.items.length - trusted.length,
        });
      }
      const fresh = trusted.filter((item) => !alreadyRendered(sessionKey, item.text));
      if (fresh.length === 0) {
        const silent = this.working.reactivate(message, injectedAt);
        if (silent.length === 0) return '';
        return `${MEMORY_DATA_BOUNDARY}\n[short-term context]\n${silent
          .slice(0, 3)
          .map((item) => `- ${item.text}`)
          .join('\n')}`;
      }
      markRendered(
        sessionKey,
        fresh.map((item) => item.text),
      );
      const injectedStores = await this.storesFor('all');
      await this.touchInjected(injectedStores, fresh, injectedAt);
      await this.recordActivationCooccurrence(injectedStores, fresh, injectedAt);
      return renderRecall(
        { items: fresh, trace: result.trace },
        ASSOCIATIVE_MEMORY_PARAMS.injectionMaxTokens,
      );
    } catch (error) {
      this.log.warn('associative memory signal block failed', { error });
      return '';
    }
  }

  async pin(id: string): Promise<void> {
    if (!this.enabled()) return;
    for (const store of await this.storesFor('all')) {
      const atom = store.getAtom(id);
      if (atom !== undefined) {
        await store.putAtom({
          ...atom,
          pinned: true,
          baseWeight: atom.baseWeight + 1,
          confidence: updateConfidence(atom.confidence, true, CONFIDENCE_RATE),
        });
        await this.recordAudit('pin', { id });
        return;
      }
    }
    for (const store of await this.storesFor('all')) {
      const procedure = store.getProcedure(id);
      if (procedure !== undefined) {
        await store.putProcedure({ ...procedure, pinned: true });
        await this.recordAudit('pin', { id });
        return;
      }
    }
    for (const store of await this.storesFor('all')) {
      const concept = store.getConcept(id);
      if (concept !== undefined) {
        await store.putConcept({ ...concept, pinned: true });
        await this.recordAudit('pin', { id });
        return;
      }
    }
  }

  async forget(id: string): Promise<void> {
    if (!this.enabled()) return;
    for (const store of await this.storesFor('all')) {
      const atom = store.getAtom(id);
      if (atom === undefined) continue;
      store.runInTransaction(() => {
        this.detachAtomLinks(store, new Set([id]));
        void store.putAtom({
          ...atom,
          isDeleted: true,
          suppressed: true,
          confidence: updateConfidence(atom.confidence, false, CONFIDENCE_RATE),
        });
      });
      this.working.clear();
      await this.recordAudit('forget', { id });
      return;
    }
    for (const store of await this.storesFor('all')) {
      const procedure = store.getProcedure(id);
      if (procedure === undefined) continue;
      await this.forgetDerived(store, id);
      await this.recordAudit('forget', { id });
      return;
    }
    for (const store of await this.storesFor('all')) {
      const concept = store.getConcept(id);
      if (concept === undefined) continue;
      await this.forgetDerived(store, id);
      await this.recordAudit('forget', { id });
      return;
    }
  }

  async stats(scope: MemoryScopeSelector = 'all'): Promise<AssociativeMemoryStats> {
    if (!this.enabled()) {
      return {
        atoms: 0,
        concepts: 0,
        procedures: 0,
        edges: 0,
        notes: 0,
        suppressed: 0,
        pinned: 0,
        meanConfidence: 0,
        workingItems: 0,
        sourceCounts: { user: 0, tool: 0, external: 0, legacy: 0 },
        gatingMode: this.lastGatingMode,
      };
    }
    try {
      const scoped = await this.storesFor(scope);
      const atoms = scoped.flatMap((store) => store.listAtoms()).filter((atom) => !atom.isDeleted);
      const concepts = scoped.flatMap((store) => store.listConcepts());
      const sourceCounts: Record<MemorySource, number> = {
        user: 0,
        tool: 0,
        external: 0,
        legacy: 0,
      };
      for (const store of scoped) {
        for (const note of store.listNotes()) sourceCounts[note.source ?? 'legacy'] += 1;
      }
      return {
        atoms: atoms.length,
        concepts: concepts.length,
        edges: scoped.reduce((sum, store) => sum + store.listEdges().length, 0),
        notes: scoped.reduce((sum, store) => sum + store.listNotes().length, 0),
        procedures: scoped.reduce((sum, store) => sum + store.listProcedures().length, 0),
        suppressed:
          atoms.filter((atom) => atom.suppressed).length +
          concepts.filter((concept) => concept.suppressed).length,
        pinned:
          atoms.filter((atom) => atom.pinned).length +
          concepts.filter((concept) => concept.pinned).length,
        meanConfidence:
          atoms.length === 0
            ? 0
            : atoms.reduce((sum, atom) => sum + atom.confidence, 0) / atoms.length,
        workingItems: this.working.snapshot(this.now()).size,
        sourceCounts,
        gatingMode: this.lastGatingMode,
      };
    } catch (error) {
      this.log.warn('associative memory stats failed', { error });
      return {
        atoms: 0,
        concepts: 0,
        procedures: 0,
        edges: 0,
        notes: 0,
        suppressed: 0,
        pinned: 0,
        meanConfidence: 0,
        workingItems: 0,
        sourceCounts: { user: 0, tool: 0, external: 0, legacy: 0 },
        gatingMode: this.lastGatingMode,
      };
    }
  }

  async list(options: ListOptions): Promise<AssociativeMemoryList> {
    if (!this.enabled()) return { atoms: [], concepts: [], procedures: [] };
    await this.importLegacyMemory();
    const scoped = await this.storesFor(options.scope);
    const limit = options.limit ?? ASSOCIATIVE_MEMORY_PARAMS.listLimit;
    const atoms =
      options.kind === 'concept' || options.kind === 'procedure'
        ? []
        : scoped
            .flatMap((store) => store.listAtoms())
            .filter((atom) => !atom.isDeleted && atom.supersededBy === undefined)
            .toSorted((a, b) => b.lastActivatedAt - a.lastActivatedAt)
            .slice(0, limit);
    const concepts =
      options.kind === 'atom' || options.kind === 'procedure'
        ? []
        : scoped
            .flatMap((store) => store.listLiveConcepts())
            .toSorted((a, b) => b.lastActivatedAt - a.lastActivatedAt)
            .slice(0, limit);
    const procedures =
      options.kind === 'atom' || options.kind === 'concept'
        ? []
        : scoped
            .flatMap((store) => store.listLiveProcedures())
            .toSorted((a, b) => b.lastActivatedAt - a.lastActivatedAt)
            .slice(0, limit);
    return { atoms, concepts, procedures };
  }

  async export(scope: MemoryScopeSelector = 'all'): Promise<AssociativeMemoryExport> {
    if (!this.enabled()) return { path: '', atoms: 0, concepts: 0, notes: 0 };
    const scoped = await this.storesFor(scope);
    const atoms = scoped.flatMap((store) => store.listAtoms());
    const concepts = scoped.flatMap((store) => store.listConcepts());
    const notes = scoped.flatMap((store) => store.listNotes());
    const edges = scoped.flatMap((store) => store.listEdges());
    const procedures = scoped.flatMap((store) => store.listProcedures());
    const audit = await this.audit(200);
    const path = join(this.session.cwd || this.bootstrap.cwd, 'memory-export.json');
    await writeFile(
      path,
      `${JSON.stringify({
        exportedAt: new Date(this.now()).toISOString(),
        atoms,
        concepts,
        procedures,
        edges,
        notes,
        audit,
      })}\n`,
      'utf8',
    );
    return { path, atoms: atoms.length, concepts: concepts.length, notes: notes.length };
  }

  async replay(limit = 10): Promise<ReplayResult> {
    if (!this.enabled()) return { replayed: 0 };
    const store = await this.ensureStore(await this.projectScopeKey());
    const now = this.now();
    const edges = store.listEdges();
    const ranked = rankByNeedGain(
      store.listAtoms().filter((atom) =>
        !atom.isDeleted && atom.supersededBy === undefined && atom.replayPriority > 0,
      ),
      (atom) => accessibility(atom, edges, now, ASSOCIATIVE_MEMORY_PARAMS),
      (atom) => atom.replayPriority,
      (left, right) => compareByText(left, right),
    );
    const candidates = interleave(ranked, limit, ASSOCIATIVE_MEMORY_PARAMS.replayStrata);
    if (candidates.length === 0) return { replayed: 0 };
    const selected = new Map(candidates.filter(isLiveAtom).map((atom) => [atom.id, atom]));
    const neighbors = new Map<string, readonly Atom[]>();
    for (const edge of edges) {
      if (!selected.has(edge.from) || !selected.has(edge.to)) continue;
      neighbors.set(edge.from, [...(neighbors.get(edge.from) ?? []), selected.get(edge.to)!]);
    }
    const activity = recentActivity(edges, now, ASSOCIATIVE_MEMORY_PARAMS.contextWindowMs);
    for (const atom of candidates) {
      const related = neighbors.get(atom.id) ?? [];
      if (related.length === 0) continue;
      const sourceEdges = store.edgesFrom(new Set([atom.id]));
      const beforeById = new Map(sourceEdges.map((edge) => [edge.id, edge]));
      const trained = hebbianConnect(
        [atom],
        related,
        sourceEdges,
        ASSOCIATIVE_MEMORY_PARAMS,
        activity,
        now,
      );
      store.runInTransaction(() => {
        for (const id of trained.deleted) void store.deleteEdge(id);
        for (const edge of trained.edges) {
          if (beforeById.get(edge.id) !== edge) void store.putEdge(edge);
        }
      });
    }
    store.runInTransaction(() => {
      for (const atom of candidates) {
        void store.putAtom({
          ...atom,
          replayPriority: Math.max(0, atom.replayPriority - 1),
          lastActivatedAt: now,
        });
      }
    });
    await this.recordAudit('replay', { replayed: candidates.length });
    return { replayed: candidates.length };
  }

  async proposeRule(rule: unknown): Promise<void> {
    if (!this.enabled()) return;
    await proposeRuleInStore(this.bootstrap.homeDir, storeRootName, rule);
    await this.recordAudit('code_proposed');
  }

  async approveProposal(index: number): Promise<HardRule> {
    if (!this.enabled()) throw new Error('associative memory is disabled');
    const rule = await approveProposalInStore(
      this.bootstrap.homeDir,
      storeRootName,
      index,
      DEFAULT_CODE,
    );
    this.codeLoaded = false;
    await this.ensureCode();
    await this.recordAudit('code_approved', { index, id: rule.id });
    return rule;
  }

  async labelConcept(id: string, label: string): Promise<void> {
    if (!this.enabled()) return;
    for (const store of await this.storesFor('all')) {
      const concept = store.getConcept(id);
      if (concept !== undefined) {
        await store.putConcept({ ...concept, label, labelSource: 'llm' });
        await this.recordAudit('label', { id });
        return;
      }
    }
  }

  async audit(limit = 20): Promise<readonly AuditEntry[]> {
    return readAudit(auditPath(this.bootstrap.storeDir, storeRootName), limit);
  }

  private async checkCorrection(
    target: Atom,
    candidate: Atom,
    evidence: string,
    embeddings: EmbeddingsClient | undefined,
  ): Promise<boolean | undefined> {
    const similarity = cosine(candidate.vector, target.vector);
    if (
      !Number.isFinite(similarity) ||
      similarity <= ASSOCIATIVE_MEMORY_PARAMS.reconsolidateNovelThreshold ||
      !sharesContentTerm(candidate, target) ||
      noteFingerprint(candidate.text) === noteFingerprint(target.text)
    ) {
      return false;
    }
    const threshold = resolveInterferenceThreshold(this.bootstrap);
    if (threshold !== undefined) {
      if (embeddings?.rerank === undefined) return undefined;
      try {
        const [score] = await embeddings.rerank(target.text, [candidate.text]);
        if (score === undefined || !Number.isFinite(score)) return undefined;
        if (score < threshold) return false;
      } catch (error) {
        this.log.warn('associative memory interference rerank failed', { error });
        return undefined;
      }
    }
    const options = resolveEdgeCoProcessorOptions(this.bootstrap);
    if (options === undefined) {
      const enabled = this.bootstrap.getEnv(EDGE_LLM_ENABLED_ENV)?.trim();
      if (enabled && /^(1|true|yes)$/i.test(enabled)) return undefined;
      return similarity > RECONSOLIDATE_THRESHOLD &&
        similarity < ASSOCIATIVE_MEMORY_PARAMS.reconsolidateMergeThreshold;
    }
    if (options.mode === 'native' && getInProcessEdgeNativeRuntime() === undefined) return undefined;
    try {
      const edge = this.ensureEdgeClient();
      if (edge === undefined) return undefined;
      return await shouldSupersedeWithEdge(edge, target.text, evidence);
    } catch (error) {
      this.backoffEdgeClient();
      this.log.warn('associative memory edge reconsolidation check failed', { error });
      return undefined;
    }
  }

  async reconsolidate(
    targetId: string | undefined,
    text: string,
    scope: MemoryScopeSelector = 'all',
  ): Promise<ReconsolidateResult> {
    const skipped = { noteId: '', atomIds: [], superseded: false };
    if (!this.enabled() || text.trim().length === 0) return skipped;
    const id = targetId ?? this.lastRecallIds[0];
    const code = await this.ensureCode();
    const gate = applyWriteRules(text, code.rules);
    if (!gate.allowed) {
      await this.recordAudit('write_blocked', { reason: gate.matches.map((rule) => rule.id) });
      return skipped;
    }
    const targetStore = await this.findAtomStore(id, scope);
    if (targetStore === undefined) return skipped;
    const { store, atom: target } = targetStore;
    const now = this.now();
    const atoms = store.listLiveAtoms();
    const df = computeDf(atoms);
    const noteId = `note_${ulid()}`;
    const encoded = encodeAtoms(
      { id: noteId, scopeKey: target.scopeKey, text },
      df,
      atoms.length,
      now,
      ASSOCIATIVE_MEMORY_PARAMS,
    );
    let newAtoms = encoded;
    let embeddings: EmbeddingsClient | undefined;
    try {
      embeddings = await this.ensureEmbeddings();
      if (embeddings !== undefined && newAtoms.length > 0) {
        const vectors = await embeddings.embed(newAtoms.map((atom) => atom.text));
        newAtoms = newAtoms.map((atom, index) => ({ ...atom, denseVector: vectors[index] }));
      }
    } catch (error) {
      embeddings = undefined;
      this.backoffEmbeddings();
      this.log.warn('associative memory embeddings failed during reconsolidation', { error });
    }
    const candidate = newAtoms[0];
    if (candidate === undefined) return skipped;
    const decision = await this.checkCorrection(target, candidate, text, embeddings);
    if (decision !== true) {
      await this.recordAudit('reconsolidate', {
        targetId: target.id,
        newAtomIds: [],
        outcome: decision === false ? 'retained' : 'abstained',
      });
      return skipped;
    }
    const current = store.getAtom(target.id);
    if (!this.enabled() || !isLiveAtom(current) || current.pinned || current.text !== target.text) {
      return skipped;
    }
    const trained = hebbianConnect(
      newAtoms,
      [current, ...this.neighborsOf(store, target.id)],
      [],
      ASSOCIATIVE_MEMORY_PARAMS,
      new Map(),
      now,
      (atom, existing) => atom.id === candidate.id && existing.id === current.id,
    );
    store.runInTransaction(() => {
      void store.putNote({
        id: noteId,
        scopeKey: current.scopeKey,
        text,
        createdAt: now,
        source: 'tool',
      });
      this.detachAtomLinks(store, new Set([current.id]), true);
      void store.putAtom({
        ...current,
        validUntil: now,
        suppressed: true,
        supersededBy: candidate.id,
        replayPriority: current.replayPriority + 1,
      });
      for (const atom of newAtoms) void store.putAtom(atom);
      for (const edge of trained.edges) void store.putEdge(edge);
    });
    this.working.clear();
    await this.recordAudit('supersede', { from: candidate.id, to: current.id });
    await this.maintain(store, now);
    const atomIds = newAtoms.map((atom) => atom.id);
    await this.recordAudit('reconsolidate', { targetId: current.id, newAtomIds: atomIds });
    return { noteId, atomIds, superseded: true };
  }

  private async findAtomStore(
    id: string | undefined,
    scope: MemoryScopeSelector,
  ): Promise<{ readonly store: AssociativeMemoryStore; readonly atom: Atom } | undefined> {
    if (id === undefined) return undefined;
    for (const store of await this.storesFor(scope)) {
      const atom = store.getAtom(id);
      if (isLiveAtom(atom) && !atom.pinned) return { store, atom };
    }
    return undefined;
  }

  private neighborsOf(store: AssociativeMemoryStore, id: string): readonly Atom[] {
    const neighbors: Atom[] = [];
    for (const edge of store.edgesFrom(new Set([id]))) {
      const target = store.getAtom(edge.to);
      if (isLiveAtom(target)) neighbors.push(target);
    }
    return neighbors;
  }

  private async recordAudit(
    kind: AuditKind,
    detail: Readonly<Record<string, unknown>> = {},
  ): Promise<void> {
    try {
      await appendAudit(auditPath(this.bootstrap.storeDir, storeRootName), {
        at: this.now(),
        kind,
        detail,
      });
    } catch (error) {
      this.log.warn('associative memory audit write failed', { error });
    }
  }

  async explain(query: RecallQuery): Promise<{
    readonly trace: readonly RecallTraceNode[];
    readonly dropped: readonly RecallDrop[];
  }> {
    const result = await this.recall(query);
    return { trace: [...result.trace], dropped: [...(result.dropped ?? [])] };
  }

  async codeBlock(): Promise<string> {
    if (!this.enabled()) return '';
    try {
      const code = await this.ensureCode();
      return code.guidance;
    } catch (error) {
      this.log.warn('associative memory code block failed', { error });
      return '';
    }
  }

  async rebuild(scope: MemoryScopeSelector = 'all'): Promise<void> {
    if (!this.enabled()) return;
    this.lastRecallIds = [];
    this.previousRecallIds = [];
    this.working.clear();
    this.cuePrefetch.clear();
    await this.ensureCode();
    for (const store of await this.storesFor(scope)) {
      await this.enqueue(async () => {
        const notes = store.listNotes();
        const history = store.listEdges().filter((edge) => {
          if (edge.kind !== 'supersede' && edge.kind !== 'inhibits') return false;
          const old = store.getAtom(edge.to);
          return old?.suppressed && !old.isDeleted;
        });
        store.runInTransaction(() => {
          void store.clearGraph({ preserveAtoms: true });
          for (const edge of history) void store.putEdge(edge);
        });
        const rebuilt = new Set<string>();
        for (const note of notes) {
          await this.trainNote(store, note, rebuilt);
          rebuilt.add(note.id);
        }
      });
    }
    await this.recordAudit('rebuild', { scope });
  }

  private async trainNote(
    store: AssociativeMemoryStore,
    note: NoteRecord,
    rebuilt?: ReadonlySet<string>,
  ): Promise<readonly string[]> {
    const now = this.now();
    const atoms = store.listLiveAtoms().filter((atom) => rebuilt === undefined || rebuilt.has(atom.noteId));
    const df = computeDf(atoms);
    let newAtoms = encodeAtoms(note, df, atoms.length, now, ASSOCIATIVE_MEMORY_PARAMS).filter(
      (atom) => {
        const old = store.getAtom(atom.id);
        return old === undefined || isLiveAtom(old);
      },
    );
    if (newAtoms.length === 0) return [];
    try {
      const embeddings = await this.ensureEmbeddings();
      if (embeddings !== undefined && newAtoms.length > 0) {
        const vectors = await embeddings.embed(newAtoms.map((atom) => atom.text));
        newAtoms = newAtoms.map((atom, index) => ({ ...atom, denseVector: vectors[index] }));
      }
    } catch (error) {
      this.backoffEmbeddings();
      this.log.warn('associative memory embeddings failed; storing sparse vectors only', { error });
    }
    newAtoms = newAtoms.flatMap((atom) => {
      const old = store.getAtom(atom.id);
      if (old === undefined) return [atom];
      if (!isLiveAtom(old)) return [];
      return [{ ...old, vector: atom.vector, terms: atom.terms, denseVector: atom.denseVector }];
    });
    if (newAtoms.length === 0) return [];
    const context = [
      ...atoms.filter(
        (atom) =>
          isLiveAtom(store.getAtom(atom.id)) &&
          now - atom.lastActivatedAt <= ASSOCIATIVE_MEMORY_PARAMS.contextWindowMs,
      ),
      ...newAtoms,
    ];
    const newIds = new Set(newAtoms.map((atom) => atom.id));
    const trained = hebbianConnect(
      newAtoms,
      context,
      store.edgesFrom(newIds),
      ASSOCIATIVE_MEMORY_PARAMS,
      recentActivity(store.listEdges(), now, ASSOCIATIVE_MEMORY_PARAMS.contextWindowMs),
      now,
      () => false,
    );
    store.runInTransaction(() => {
      for (const atom of newAtoms) void store.putAtom(atom);
      for (const id of trained.deleted) void store.deleteEdge(id);
      for (const edge of trained.edges) void store.putEdge(edge);
      this.updateCooccurrence(store, newAtoms, context);
    });
    await this.induceForgetting(store, newAtoms);
    this.refreshProcedures(store, now);
    const atomIds = newAtoms.map((atom) => atom.id);
    await store.putNote(note);
    this.writesSinceMaintain += 1;
    if (this.writesSinceMaintain >= MAINTAIN_EVERY_WRITES) {
      this.writesSinceMaintain = 0;
      await this.pruneAndEnforceBudgets(store);
    }
    if (now - this.lastMaintainedAt >= MAINTAIN_INTERVAL_MS) await this.maybeMaintain([store]);
    return atomIds;
  }

  private async maybeMaintain(stores: readonly AssociativeMemoryStore[]): Promise<void> {
    const now = this.now();
    if (now - this.lastMaintainedAt < MAINTAIN_INTERVAL_MS) return;
    this.lastMaintainedAt = now;
    for (const store of stores) await this.maintain(store, now);
  }

  private async pruneAndEnforceBudgets(store: AssociativeMemoryStore): Promise<void> {
    const edges = store.listEdges();
    const kept = new Set(pruneEdges(edges, ASSOCIATIVE_MEMORY_PARAMS).map((edge) => edge.id));
    for (const edge of edges) {
      if (!kept.has(edge.id)) await store.deleteEdge(edge.id);
    }
    await this.enforceBudgets(store, this.now());
    await this.refreshConcepts(store);
  }

  private async refreshConcepts(store: AssociativeMemoryStore, now = this.now()): Promise<void> {
    const cluster = clusterIncremental(
      store.listLiveAtoms(),
      store.listCooccurrences(),
      store.listLiveConcepts(),
      ASSOCIATIVE_MEMORY_PARAMS,
      now,
      store.listEdges(),
    );
    await this.applyClusterResult(store, cluster);
  }

  private refreshProcedures(store: AssociativeMemoryStore, now: number): void {
    const updates = distillProcedures(
      store.listNotes(),
      store.listLiveAtoms(),
      store.listLiveProcedures(),
      ASSOCIATIVE_MEMORY_PARAMS,
      now,
    );
    if (updates.procedures.length === 0) return;
    store.runInTransaction(() => {
      for (const procedure of updates.procedures) void store.putProcedure(procedure);
      for (const edge of updates.edges) void store.putEdge(edge);
    });
  }

  private async consolidate(store: AssociativeMemoryStore, now: number): Promise<void> {
    const pool = mostRecent(store.listLiveAtoms(), CONSOLIDATION_POOL);
    if (pool.length < 2) return;
    let touched = 0;
    store.runInTransaction(() => {
      for (let left = 0; left < pool.length && touched < CONSOLIDATION_PAIR_BUDGET; left += 1) {
        for (let right = left + 1; right < pool.length; right += 1) {
          if (touched >= CONSOLIDATION_PAIR_BUDGET) break;
          if (!sharesContentTerm(pool[left]!, pool[right]!)) continue;
          this.observePair(store, pool[left]!.id, pool[right]!.id, now);
          touched += 1;
        }
      }
    });
    if (touched === 0) return;
    await this.refreshConcepts(store, now);
    this.refreshProcedures(store, now);
    await this.recordAudit('consolidate', { scope: store.scopeKey, pairs: touched });
  }

  private async maintain(store: AssociativeMemoryStore, now: number): Promise<void> {
    const pinned = new Set<string>();
    for (const atom of store.listAtoms()) if (atom.pinned) pinned.add(atom.id);
    for (const concept of store.listConcepts()) if (concept.pinned) pinned.add(concept.id);
    const salienceOf = new Map(store.listAtoms().map((atom) => [atom.id, atom.baseWeight]));
    const neglected = new Set(
      store
        .listAtoms()
        .filter(
          (atom) => now - atom.lastActivatedAt > ASSOCIATIVE_MEMORY_PARAMS.motivatedForgettingMs,
        )
        .map((atom) => atom.id),
    );
    const edges = store.listEdges();
    const decayed = restoreCaptured(
      applySleepDownscale(
        applyDecay(
          edges,
          now,
          ASSOCIATIVE_MEMORY_PARAMS,
          pinned,
          0.5 + ASSOCIATIVE_MEMORY_PARAMS.conceptFormationRate,
          salienceOf,
        ),
        ASSOCIATIVE_MEMORY_PARAMS,
        pinned,
      ),
      ASSOCIATIVE_MEMORY_PARAMS,
    );
    const kept = new Map<string, Edge>();
    for (const edge of pruneEdges(
      applyMotivatedForgetting(decayed, neglected, ASSOCIATIVE_MEMORY_PARAMS),
      ASSOCIATIVE_MEMORY_PARAMS,
    )) {
      kept.set(edge.id, edge);
    }
    const coocs = store.listCooccurrences();
    const keptCoocs = new Set(
      pruneCooccurrences(
        coocs,
        now,
        ASSOCIATIVE_MEMORY_PARAMS,
        coocClusterThreshold(ASSOCIATIVE_MEMORY_PARAMS),
      ).map((cooc) => cooc.key),
    );
    store.runInTransaction(() => {
      for (const edge of edges) {
        if (edge.kind === 'supersede' || edge.kind === 'inhibits') continue;
        if (edge.kind === 'schema' && now - edge.lastUsedAt > ASSOCIATIVE_MEMORY_PARAMS.schemaTtlMs) {
          void store.deleteEdge(edge.id);
          continue;
        }
        const next = kept.get(edge.id);
        if (next === undefined) void store.deleteEdge(edge.id);
        else if (next !== edge) void store.putEdge(next);
      }
      for (const cooc of coocs) {
        if (!keptCoocs.has(cooc.key)) void store.deleteCooccurrence(cooc.key);
      }
    });
    await this.consolidate(store, now);
    await this.enforceBudgets(store, now);
  }

  private async enforceBudgets(store: AssociativeMemoryStore, now: number): Promise<void> {
    const live = store
      .listAtoms()
      .filter((atom) => !atom.suppressed && atom.validUntil === undefined);
    const maxAtoms = this.atomBudget();
    if (live.length > maxAtoms) {
      const incident = store.listEdges();
      const retired = live
        .filter((atom) => !atom.pinned)
        .map((atom) => ({
          atom,
          score: accessibility(atom, incident, now, ASSOCIATIVE_MEMORY_PARAMS),
        }))
        .toSorted((left, right) => left.score - right.score || compareByText(left.atom, right.atom))
        .slice(0, live.length - maxAtoms)
        .map((entry) => entry.atom);
      if (retired.length > 0) {
        const retiredIds = new Set(retired.map((atom) => atom.id));
        this.retireAtoms(store, retiredIds, this.now());
        await this.recordAudit('evict_atoms', {
          scope: store.scopeKey,
          count: retiredIds.size,
          ids: [...retiredIds].slice(0, AUDIT_ID_LIMIT),
        });
      }
    }
    const notes = store.listNotes();
    const maxNotes = this.noteBudget();
    if (notes.length <= maxNotes) return;
    const liveNotes = new Set(store.listAtoms().map((atom) => atom.noteId));
    const removable = notes
      .filter((note) => !liveNotes.has(note.id))
      .toSorted((a, b) => a.createdAt - b.createdAt)
      .slice(0, notes.length - maxNotes);
    for (const note of removable) await store.deleteNote(note.id);
    if (removable.length > 0) {
      await this.recordAudit('evict_notes', { scope: store.scopeKey, count: removable.length });
    }
  }

  private async induceForgetting(
    store: AssociativeMemoryStore,
    newAtoms: readonly Atom[],
  ): Promise<void> {
    if (newAtoms.length === 0) return;
    const activeIds = new Set(newAtoms.map((atom) => atom.id));
    const competing = new Set<string>();
    for (const atom of store.listAtoms()) {
      if (activeIds.has(atom.id)) continue;
      if (!newAtoms.some((candidate) => sharesContentTerm(candidate, atom))) continue;
      competing.add(atom.id);
    }
    if (competing.size === 0) return;
    const edges = store
      .listEdges()
      .filter((edge) => edge.kind === 'hebbian' && competing.has(edge.from))
      .toSorted((left, right) => right.weight - left.weight || (left.id < right.id ? -1 : 1))
      .slice(0, ASSOCIATIVE_MEMORY_PARAMS.interferenceMaxEdges);
    for (const edge of edges) {
      await store.putEdge({
        ...edge,
        weight: edge.weight * ASSOCIATIVE_MEMORY_PARAMS.interferenceForgetting,
      });
    }
  }

  private observePair(store: AssociativeMemoryStore, left: string, right: string, now: number): number {
    const [a, b] = left < right ? [left, right] : [right, left];
    const key = `${a}|${b}`;
    const count = (store.getCooccurrence(key)?.count ?? 0) + 1;
    const observation: Cooccurrence = { key, a, b, count, lastAt: now };
    void store.putCooccurrence(observation);
    return count;
  }

  private updateCooccurrence(
    store: AssociativeMemoryStore,
    newAtoms: readonly Atom[],
    context: readonly Atom[],
  ): void {
    const now = this.now();
    const window = mostRecent(context, COOC_CONTEXT_LIMIT);
    for (const a of newAtoms) {
      for (const b of window) {
        if (a.id !== b.id) this.observePair(store, a.id, b.id, now);
      }
    }
  }

  private async ensureStore(scopeKey: string): Promise<AssociativeMemoryStore> {
    const key = join(this.bootstrap.storeDir, storeRootName, scopeKey);
    let pending = this.storePending.get(key);
    if (pending === undefined) {
      const handle = acquireStore(key, () =>
        AssociativeMemoryStore.open(scopeKey, join(this.bootstrap.storeDir, storeRootName)),
      );
      pending = handle.pending;
      this.storePending.set(key, pending);
      this.storeHandles.set(key, handle);
      void pending.catch(() => {
        if (this.storePending.get(key) !== pending) return;
        this.storePending.delete(key);
        const acquired = this.storeHandles.get(key);
        if (acquired === undefined) return;
        this.storeHandles.delete(key);
        releaseStore(acquired);
      });
    }
    return pending;
  }

  private async storesFor(
    scope: MemoryScopeSelector | undefined,
  ): Promise<readonly AssociativeMemoryStore[]> {
    if (scope === 'global') return [await this.ensureStore(globalScopeKey)];
    if (scope === 'project') return [await this.ensureStore(await this.projectScopeKey())];
    return [
      await this.ensureStore(await this.projectScopeKey()),
      await this.ensureStore(globalScopeKey),
    ];
  }

  protected atomBudget(): number {
    return MAX_ATOMS;
  }

  protected noteBudget(): number {
    return MAX_NOTES;
  }

  private backoffEmbeddings(): void {
    this.embeddingsClient = undefined;
    this.embeddingsResolved = true;
    this.embeddingsResolvedAt = this.now();
  }

  private backoffEdgeClient(): void {
    this.edgeClient = undefined;
    this.edgeResolved = true;
    this.edgeResolvedAt = this.now();
  }

  private ensureEdgeClient(): IEdgeCoProcessorClient | undefined {
    if (this.edgeClient !== undefined) return this.edgeClient;
    const now = this.now();
    if (this.edgeResolved && now - this.edgeResolvedAt < EMBEDDINGS_RETRY_MS) {
      return undefined;
    }
    this.edgeResolved = true;
    this.edgeResolvedAt = now;
    const options = resolveEdgeCoProcessorOptions(this.bootstrap);
    if (options === undefined) return undefined;
    this.edgeClient = createHttpEdgeCoProcessorClient(options);
    return this.edgeClient;
  }

  private async ensureEmbeddings(): Promise<EmbeddingsClient | undefined> {
    const nativeRuntime = getInProcessEdgeNativeRuntime();
    if (this.nativeEmbeddings !== nativeRuntime) {
      this.nativeEmbeddings = nativeRuntime;
      this.embeddingsClient = undefined;
      this.embeddingsResolved = false;
    }
    if (this.embeddingsClient !== undefined) return this.embeddingsClient;
    const now = this.now();
    if (this.embeddingsResolved && now - this.embeddingsResolvedAt < EMBEDDINGS_RETRY_MS) {
      return undefined;
    }
    this.embeddingsResolved = true;
    this.embeddingsResolvedAt = now;
    const code = await this.ensureCode();
    if (!codeAllowsEmbeddings(code)) {
      if (!this.embeddingsBlockedLogged) {
        this.embeddingsBlockedLogged = true;
        await this.recordAudit('embeddings_blocked');
      }
      return undefined;
    }
    if (nativeRuntime !== undefined) {
      this.embeddingsClient = {
        embed: (texts) => nativeRuntime.embed(texts),
        rerank: (query, documents) => nativeRuntime.rerank(query, documents),
      };
      return this.embeddingsClient;
    }
    const options = resolveEmbeddingsOptions(this.bootstrap);
    if (options === undefined) return undefined;
    this.embeddingsClient = createHttpEmbeddingsClient(options);
    return this.embeddingsClient;
  }

  private async backfillDenseVectors(
    embeddings: EmbeddingsClient,
    stores: readonly AssociativeMemoryStore[],
    dimension: number,
  ): Promise<void> {
    for (const store of stores) {
      const stale = store
        .listLiveAtoms()
        .filter((atom) => atom.denseVector === undefined || atom.denseVector.length !== dimension)
        .slice(0, DENSE_BACKFILL_BATCH);
      if (stale.length === 0) continue;
      const texts = [...new Set(stale.map((atom) => atom.text))].filter((text) => text.length > 0);
      if (texts.length === 0) continue;
      const vectors = await embeddings.embed(texts);
      if (vectors.length !== texts.length) {
        throw new Error('embeddings response count mismatch during dense vector backfill');
      }
      const byText = new Map<string, readonly number[]>();
      for (let index = 0; index < texts.length; index += 1) {
        const vector = vectors[index];
        const text = texts[index];
        if (vector === undefined || text === undefined || vector.length !== dimension) {
          throw new Error('embeddings response dimension mismatch during dense vector backfill');
        }
        byText.set(text, vector);
      }
      for (const atom of stale) {
        const current = store.getAtom(atom.id);
        if (!isLiveAtom(current) || current.text !== atom.text) continue;
        const denseVector = byText.get(current.text);
        if (denseVector === undefined) continue;
        await store.putAtom({ ...current, denseVector });
      }
      for (const concept of store.listLiveConcepts()) {
        const memberVectors = concept.atomIds
          .map((id) => store.getAtom(id)?.denseVector)
          .filter(
            (vector): vector is readonly number[] =>
              vector !== undefined && vector.length === dimension,
          );
        const denseVector = averageDense(memberVectors);
        const current = concept.denseVector;
        if (denseVector === undefined && current === undefined) continue;
        if (
          denseVector !== undefined &&
          current !== undefined &&
          current.length === denseVector.length &&
          current.every((value, index) => value === denseVector[index])
        ) {
          continue;
        }
        await store.putConcept({ ...concept, denseVector });
      }
    }
  }

  private resolveEmbeddingReranker(
    cueDense: readonly number[] | undefined,
  ): RecallReranker | undefined {
    if (cueDense === undefined) return undefined;
    if (resolveEmbeddingsReranker(this.bootstrap) !== 'ebm') return undefined;
    if (this.embeddingReranker === undefined) {
      const modelName = this.bootstrap.getEnv(EMBEDDINGS_MODEL_ENV);
      this.embeddingReranker = resolveEnergyReranker(modelName, cueDense.length) ?? null;
      if (this.embeddingReranker === null && !this.embeddingRerankerWarned) {
        this.embeddingRerankerWarned = true;
        this.log.warn(
          'associative memory embeddings reranker disabled: unsupported model or dense vector dimension',
          { model: modelName, dimension: cueDense.length },
        );
      }
    }
    const reranker = this.embeddingReranker ?? undefined;
    if (reranker !== undefined && reranker.embeddingDimension !== cueDense.length) {
      if (!this.embeddingRerankerWarned) {
        this.embeddingRerankerWarned = true;
        this.log.warn(
          'associative memory embeddings reranker disabled: dense vector dimension changed',
          { dimension: cueDense.length },
        );
      }
      return undefined;
    }
    return reranker;
  }

  private async ensureCode(): Promise<MemoryCode> {
    const path = join(this.bootstrap.homeDir, storeRootName, codeFileName);
    const mtime = await fileMtimeMs(path);
    if (this.codeLoaded && mtime === this.codeMtimeMs) return this.code;
    const code = await loadCodeFile(path, DEFAULT_CODE);
    if (codeAllowsEmbeddings(this.code) !== codeAllowsEmbeddings(code)) {
      this.embeddingsClient = undefined;
      this.embeddingsResolved = false;
      this.cuePrefetch.clear();
    }
    this.code = code;
    this.codeLoaded = true;
    this.codeMtimeMs = mtime;
    return this.code;
  }

  private async projectScopeKey(): Promise<string> {
    const key = this.projectKey();
    if (this.migratedProjectScope) return key;
    this.migratedProjectScope = true;
    const cwd = this.session.cwd || this.bootstrap.cwd;
    const legacyKeys = new Set<string>([
      legacyProjectIdFromCwd(cwd),
      legacyProjectIdFromCwd(this.bootstrap.cwd),
      projectIdFromCwd(this.bootstrap.cwd),
    ]);
    legacyKeys.delete(key);
    for (const legacyKey of legacyKeys) await this.renameLegacyStore(legacyKey, key);
    return key;
  }

  private async renameLegacyStore(from: string, to: string): Promise<void> {
    const root = join(this.bootstrap.storeDir, storeRootName);
    const fromKey = join(root, from);
    const toKey = join(root, to);
    try {
      const { existsSync } = await import('node:fs');
      if (!existsSync(fromKey) || existsSync(toKey)) return;
      this.storePending.delete(fromKey);
      const owned = this.storeHandles.get(fromKey);
      if (owned !== undefined) {
        this.storeHandles.delete(fromKey);
        releaseStore(owned);
      }
      await closeStoreForRename(fromKey);
      const { rename } = await import('node:fs/promises');
      await rename(fromKey, toKey);
      this.log.debug('associative memory project scope migrated', { from, to });
    } catch (error) {
      this.log.warn('associative memory project scope migration failed', { from, to, error });
    }
  }

  private projectKey(): string {
    return projectIdFromCwd(this.session.cwd || this.bootstrap.cwd);
  }

  private enabled(): boolean {
    try {
      return this.flags.enabled(ASSOCIATIVE_MEMORY_FLAG_ID);
    } catch {
      return false;
    }
  }

  private lastUserText(): string {
    return latestUserPromptText(this.contextMemory.get());
  }

  private enqueue<T>(job: () => Promise<T>): Promise<T> {
    const next = this.queue.then(job, job);
    this.queue = next.catch(() => {});
    return next;
  }
}

async function fileMtimeMs(path: string): Promise<number> {
  try {
    const { stat } = await import('node:fs/promises');
    return (await stat(path)).mtimeMs;
  } catch {
    return 0;
  }
}

registerScopedService(
  LifecycleScope.Agent,
  IAssociativeMemoryService,
  AssociativeMemoryService,
  ScopeActivation.OnScopeCreated,
  'associativeMemory',
);
