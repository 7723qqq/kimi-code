import { computed, reactive, toRaw, type ComputedRef } from 'vue';
import { isDaemonApiError, isSessionOccupiedError, WORKTREE_UNSUPPORTED_CODE } from '@moonshot-ai/app-core/api';
import type { AppMessage, AppMessageContent, AppSession, AppWorkspace, AppWorktreeHeldPrompt, AppWorktreeSetup, PromptDelivery, SessionWorktreeAction, SessionWorktreeRetryInput } from '@moonshot-ai/app-core/api';
import { markSwarmPending, markThinkingPending, markTowerPending, skillIdentity, defaultSkillPath, isSessionWorktreeSettingUp, sessionWorktreeBlocksSend, sessionWorktreeHoldsPrompts } from '@moonshot-ai/app-core/lib';
import type { SessionUrlMode } from '@moonshot-ai/app-core/lib';
import { offsetAttachmentLinkIndices, parseComposerSnapshot } from '@moonshot-ai/app-composer/model';
import { buildPromptContent, buildPromptMetadata, promptFromSentContent } from '../lib/browserReferenceSubmission';
import { prepareMergedPromptSnapshots } from '../lib/composerMessageSnapshot';
import { hasUnresolvedSessionReferences, resolveSessionReferences } from '../lib/sessionReferences';
import { getKimiWebApi, t } from './deps';
import { markDraftPromotion } from './draftPromotion';
import { newPromptId } from './promptId';
import { createSendFailureNotifier, PromptFailedError } from './sendFailure';
import { retryWhileOccupied } from './sessionOccupancy';
import { sideChatDrafts } from './sideChatDrafts';
import { submitWithNetworkRetry } from './submitRetry';
import type { ChatGateVerdict } from '../lib/chatGate';
import { consumeSessionIntent, track, type SessionCreatedSource } from '../contracts';
import { useNewSessionEnvironment } from '../composables/useNewSessionEnvironment';
import { useWarningActions } from '../composables/useWarningActions';
import { modeStore } from '../stores/mode';
import { modelsStore } from '../stores/models';
import { modelSwitchConfirmStore } from '../stores/modelSwitchConfirm';
import { permissionsStore } from '../stores/permissions';
import { chainSteer, isCurrentSteerChain, localQueueId, promptStore } from '../stores/prompt';
import { sessionListStore } from '../stores/sessionList';
import { sessionRatingStore } from '../stores/sessionRating';
import { sessionRuntimeStore } from '../stores/sessionRuntime';
import { sessionsStore } from '../stores/sessions';
import { warningsStore } from '../stores/warnings';
import { workspacesStore } from '../stores/workspaces';
import type { UseModelProviderState, PersistSessionProfilePatch } from './useModelProviderState';
import type { UseSideChat, SideChatTarget } from './useSideChat';
import type { ActivityState } from '@moonshot-ai/app-core/client/types';
import type {
  ExtendedState,
  PromptAttachment,
  PromptEnvelope,
  PromptEnvelopeContent,
  PromptSkillActivation,
  QueuedPrompt,
  SendOutcome,
} from './types';

const MAX_QUEUE_FLUSH_FAILURES = 3;
const COMPACT_RETRY_DELAY_MS = 1000;
const PROMPT_NOT_FOUND_CODE = 40402;
const WORKSPACE_NOT_FOUND_CODE = 40410;
const VALIDATION_FAILED_CODE = 40001;

function sameSetup(a: AppWorktreeSetup | undefined, b: AppWorktreeSetup | undefined): boolean {
  return a?.purpose === b?.purpose && a?.startedAt === b?.startedAt;
}

export interface PromptPipelineDeps {
  sideChat: UseSideChat;
  modelProvider: UseModelProviderState;
  activity: ComputedRef<ActivityState>;
  nextOptimisticMsgId: () => string;
  persistSessionProfile: (
    patch: PersistSessionProfilePatch,
    sessionId?: string,
    preserveDraftThinking?: boolean,
  ) => Promise<boolean>;
  whenSessionProfileSettled: (sid: string) => Promise<boolean>;
  mapSendAuthFailure?: (err: unknown, sid?: string) => Promise<ChatGateVerdict | null>;
  isMainTurnRunning?: (sessionId: string) => boolean;
  hasUnechoedPrompt?: (sessionId: string) => boolean;
  transcriptHasPrompt?: (sessionId: string, promptId: string) => boolean;
  isCompacting?: (sessionId: string) => boolean;
  isQueueHeld?: (sessionId: string) => boolean;
  isMainWaitForWaiting?: (sessionId: string) => boolean;
  promptIdToAbort?: (sessionId: string) => string | undefined;
  lastAgentTurnId?: (sessionId: string) => string | undefined;
  selectSession: (
    sessionId: string,
    opts?: {
      urlMode?: SessionUrlMode;
      skipTrack?: boolean;
      skipStatusRefresh?: boolean;
      source?: SessionCreatedSource;
    },
  ) => Promise<void>;
  upsertSessionSorted: (session: AppSession) => void;
  watchDraftEntry: () => () => boolean;
}

function buildPromptPipeline(rawState: ExtendedState, deps: PromptPipelineDeps, modern: boolean) {
  const {
    sideChat,
    modelProvider,
    activity,
    nextOptimisticMsgId,
    persistSessionProfile,
    mapSendAuthFailure,
    isMainTurnRunning,
    hasUnechoedPrompt,
    transcriptHasPrompt,
    isCompacting,
    isMainWaitForWaiting,
    promptIdToAbort,
    lastAgentTurnId,
    selectSession,
    upsertSessionSorted,
    watchDraftEntry,
  } = deps;
  const { pushOperationFailure } = useWarningActions();
  const pushSendFailure = createSendFailureNotifier({
    pushOperationFailure,
    mapSendAuthFailure,
  });
  const modernRuntime = (): boolean => {
    if (!modern) return false;
    try {
      const api = getKimiWebApi();
      return typeof api.abortQueuedPrompt === 'function' && typeof api.moveQueuedPrompt === 'function';
    } catch {
      return false;
    }
  };
  const pendingSubmitBySession = new Map<string, { promise: Promise<void>; resolve: () => void }>();
  const unsentPrompts = new Map<string, { stopped: boolean }>();
  const importedHeldFailures = new Set<string>();
  const sentToWorktreeHold = new Map<string, { promptId: string; prompt: PromptEnvelope }>();
  const worktreeWaitersBySession = new Map<string, Array<(ready: boolean) => void>>();

  function sessionOf(sid: string): AppSession | undefined {
    return sessionsStore().sessions.find((session) => session.id === sid);
  }

  function worktreeHoldsPrompts(sid: string): boolean {
    return sessionWorktreeHoldsPrompts(sessionOf(sid));
  }

  function worktreeBlocksSend(sid: string): boolean {
    return sessionWorktreeBlocksSend(sessionOf(sid));
  }

  function pendingHeldPrompt(sid: string): AppWorktreeHeldPrompt | undefined {
    const held = sessionOf(sid)?.worktree?.heldPrompt;
    return held?.failure === undefined ? held : undefined;
  }

  function worktreeGated(sid: string): boolean {
    return worktreeHoldsPrompts(sid) || worktreeBlocksSend(sid) || pendingHeldPrompt(sid) !== undefined;
  }

  function queueHeld(sid: string, ignoreModelSwitchHold = false): boolean {
    return worktreeGated(sid) || (!ignoreModelSwitchHold && deps.isQueueHeld?.(sid) === true);
  }

  function takeOptimisticMessage(sid: string, promptId: string): AppMessage | undefined {
    const message = (promptStore().optimisticMessagesBySession[sid] ?? []).find(
      (candidate) => candidate.metadata?.['kimiWeb.promptId'] === promptId,
    );
    if (message !== undefined) promptStore().removeOptimisticMessage(sid, message.id);
    return message;
  }

  function heldPromptSnapshot(held: AppWorktreeHeldPrompt): PromptEnvelope['snapshot'] {
    return held.metadata?.['kimi_code_composer'] as PromptEnvelope['snapshot'];
  }

  function heldPromptMessage(sid: string, held: AppWorktreeHeldPrompt): AppMessage {
    const snapshot = heldPromptSnapshot(held);
    const metadata = {
      'kimiWeb.promptId': held.promptId,
      ...(snapshot === undefined ? {} : { 'kimiWeb.composerSnapshot': snapshot }),
    };
    if (held.kind === 'prompt') return buildOptimisticUserMessage(sid, nextOptimisticMsgId(), held.content, held.skills ?? [], metadata);
    const skill = held.skill ?? { name: '' };
    return buildOptimisticUserMessage(
      sid,
      nextOptimisticMsgId(),
      [{ type: 'text', text: `/${skill.name}${skill.args ? ` ${skill.args}` : ''}` }, ...held.content],
      [],
      {
        ...metadata,
        origin: { kind: 'skill_activation', trigger: 'user-slash', skillName: skill.name, skillPath: skill.path, skillArgs: skill.args },
      },
    );
  }

  function showHeldPrompt(sid: string, held: AppWorktreeHeldPrompt): void {
    const shown = promptStore().heldFirstPromptBySession[sid];
    if (shown?.metadata?.['kimiWeb.promptId'] === held.promptId) return;
    promptStore().holdFirstPrompt(sid, takeOptimisticMessage(sid, held.promptId) ?? heldPromptMessage(sid, held));
  }

  function heldPromptEnvelope(sid: string, held: AppWorktreeHeldPrompt): PromptEnvelope {
    const sent = sentToWorktreeHold.get(sid);
    if (sent?.promptId === held.promptId) return sent.prompt;
    const snapshot = heldPromptSnapshot(held);
    const restored = promptFromSentContent(held.content, sid, snapshot);
    const attachments = restored.attachments;
    if (held.kind === 'skill' && held.skill !== undefined) {
      const { name, path, args } = held.skill;
      return {
        text: `/${name}${args ? ` ${args}` : ''}`,
        snapshot,
        attachments,
        skills: [{ name, ...(path === undefined ? {} : { path }), ...(args === undefined ? {} : { args }) }],
      };
    }
    return { text: restored.text, snapshot, attachments, skills: held.skills ?? [] };
  }

  function importFailedHeldPrompt(sid: string, held: AppWorktreeHeldPrompt): void {
    const key = `${sid}\n${held.promptId}`;
    if (importedHeldFailures.has(key)) return;
    importedHeldFailures.add(key);
    takeOptimisticMessage(sid, held.promptId);
    const failure = new Error(held.failure?.msg ?? '');
    if (!(promptStore().queuedBySession[sid] ?? []).some((entry) => entry.id === held.promptId)) {
      promptStore().restoreQueueEntry(sid, { ...heldPromptEnvelope(sid, held), enqueuedAt: Date.now(), id: held.promptId });
      promptStore().noteQueueFlushFailure(sid, held.promptId, MAX_QUEUE_FLUSH_FAILURES);
    }
    pushSendFailure('sendPrompt', failure, sid);
  }

  function settleWorktreeWaiters(sid: string, ready: boolean): void {
    const waiters = worktreeWaitersBySession.get(sid);
    worktreeWaitersBySession.delete(sid);
    for (const resolve of waiters ?? []) resolve(ready);
  }

  function whenWorktreeSettles(sid: string): Promise<boolean> {
    return new Promise((resolve) => {
      worktreeWaitersBySession.set(sid, [...(worktreeWaitersBySession.get(sid) ?? []), resolve]);
    });
  }

  function syncWorktreeHold(sid: string): void {
    const session = sessionOf(sid);
    if (session === undefined) {
      sentToWorktreeHold.delete(sid);
      promptStore().releaseHeldFirstPrompt(sid);
      settleWorktreeWaiters(sid, false);
      return;
    }
    const held = session.worktree?.heldPrompt;
    if (held !== undefined && held.failure === undefined) {
      if (!transcriptHasPrompt?.(sid, held.promptId)) {
        showHeldPrompt(sid, held);
        return;
      }
      const worktree = { ...session.worktree! };
      delete worktree.heldPrompt;
      sessionsStore().updateSession(sid, (current) => ({ ...current, worktree }));
    }
    const shown = promptStore().releaseHeldFirstPrompt(sid);
    if (held?.failure !== undefined) importFailedHeldPrompt(sid, held);
    else if (held === undefined && shown !== undefined && !worktreeHoldsPrompts(sid)) promptStore().addOptimisticMessage(sid, shown);
    sentToWorktreeHold.delete(sid);
    if (worktreeHoldsPrompts(sid) || worktreeBlocksSend(sid)) return;
    if (held?.failure === undefined) resumeQueueIfIdle(sid);
    settleWorktreeWaiters(sid, true);
  }

  async function activateSkill(
    ...[skillName, args, attachments, sessionId, opts]: Parameters<UseModelProviderState['activateSkill']>
  ): Promise<boolean> {
    const sid = sessionId ?? sessionsStore().activeSessionId;
    if (sid !== undefined && worktreeBlocksSend(sid)) return false;
    if (sid !== undefined && worktreeGated(sid) && !(await whenWorktreeSettles(sid))) return false;
    if (sid !== undefined && deps.isQueueHeld?.(sid) === true) {
      promptStore().enqueueForSession(sid, {
        text: `/${skillName}${args ? ` ${args}` : ''}`,
        snapshot: opts?.snapshot,
        attachments: attachments ?? [],
        skills: [{
          name: skillName,
          ...(opts?.skillPath === undefined ? {} : { path: opts.skillPath }),
          ...(args === undefined ? {} : { args }),
        }],
      });
      return true;
    }
    if (!modernRuntime() && opts === undefined) {
      return modelProvider.activateSkill(skillName, args, attachments, sid);
    }
    return modelProvider.activateSkill(skillName, args, attachments, sid, opts);
  }

  async function runSessionWorktreeAction(
    sid: string,
    action: SessionWorktreeAction,
    input?: SessionWorktreeRetryInput,
  ): Promise<boolean> {
    try {
      const before = sessionOf(sid)?.worktree?.setup;
      const api = getKimiWebApi();
      const session = await (input === undefined
        ? api.sessionWorktreeAction(sid, action)
        : api.sessionWorktreeAction(sid, action, input));
      const live = sessionOf(sid)?.worktree?.setup;
      const reply = session.worktree?.setup;
      const unchanged = sameSetup(before, live) && before?.status === live?.status;
      const finishesLiveSetup = live?.status === 'running' && sameSetup(live, reply) && reply?.status !== 'running';
      if (unchanged || finishesLiveSetup) {
        sessionsStore().updateSession(sid, (current) => ({ ...current, cwd: session.cwd, worktree: session.worktree }));
        syncWorktreeHold(sid);
      }
      return true;
    } catch (error) {
      pushOperationFailure('sessionWorktree', error, { sessionId: sid });
      return false;
    }
  }

  function createPromptEnvelope(input: PromptEnvelopeContent): PromptEnvelope {
    return {
      text: input.text,
      snapshot: input.snapshot === undefined ? undefined : structuredClone(input.snapshot),
      attachments: [...(input.attachments ?? [])],
      skills: [...(input.skills ?? [])],
    };
  }

  function queuedPromptEnvelope(entry: {
    text: string;
    snapshot?: PromptEnvelope['snapshot'];
    attachments?: PromptAttachment[];
    skills?: PromptSkillActivation[];
  }): PromptEnvelope {
    return {
      text: entry.text,
      snapshot: entry.snapshot === undefined ? undefined : toRaw(entry.snapshot),
      attachments: entry.attachments ?? [],
      skills: entry.skills ?? [],
    };
  }

  async function createSessionInWorkspace(
    ws: AppWorkspace,
    model: string | undefined,
    opts?: { local?: boolean },
  ): Promise<{ session: AppSession; workspaceId: string | undefined }> {
    const api = getKimiWebApi();
    const worktree = opts?.local === true ? undefined : useNewSessionEnvironment().worktreeRequest(ws.id);
    const request = worktree === undefined ? { cwd: ws.root, model } : { cwd: ws.root, model, worktree };
    const workspaceId = ws.id === ws.root ? undefined : ws.id;
    const rootIsListed = workspacesStore().workspaces.some((w) => w.id === ws.id);
    const cwd = workspaceId === undefined || rootIsListed ? ws.root : undefined;
    let session: AppSession;
    try {
      try {
        session = await api.createSession({ ...request, cwd, workspaceId });
      } catch (error) {
        if (!isDaemonApiError(error) || error.code !== WORKSPACE_NOT_FOUND_CODE) throw error;
        session = await api.createSession({ ...request, workspaceId: undefined });
      }
    } catch (error) {
      if (
        worktree !== undefined &&
        isDaemonApiError(error) &&
        (error.code === VALIDATION_FAILED_CODE || error.code === WORKTREE_UNSUPPORTED_CODE)
      ) {
        void useNewSessionEnvironment().refreshBranches(ws.id);
      }
      throw error;
    }
    return { session, workspaceId: session.workspaceId };
  }

  async function createDraftSession(workspaceId: string, opts?: { local?: boolean }): Promise<string | null> {
    const ws = workspacesStore().mergedWorkspaces.find((w) => w.id === workspaceId);
    if (!ws) return null;
    const stillOnStartingDraft = watchDraftEntry();
    const sessionSource = consumeSessionIntent('sidebar');
    const draftThinking = modeStore().thinking;
    const draftThinkingExplicit = modeStore().draftThinkingExplicit;
    const draftPermission = permissionsStore().forDraftPrompt();
    const draftPick = modelsStore().resolveSendModel(null, { includeDraft: true }) ?? undefined;
    const { session: createdSession, workspaceId: workspaceIdForCreate } =
      await createSessionInWorkspace(ws, draftPick, opts);
    const known = sessionOf(createdSession.id);
    const session =
      known?.worktree !== undefined &&
      !sessionWorktreeHoldsPrompts(known) &&
      sessionWorktreeHoldsPrompts(createdSession)
        ? { ...createdSession, cwd: known.cwd, worktree: known.worktree }
        : createdSession;
    modelsStore().setDraftModel(null);
    const sid = session.id;
    sessionListStore().notePoolInsert(sid);
    upsertSessionSorted(session.model === '' && draftPick !== undefined ? { ...session, model: draftPick } : session);
    const draftThinkingWrite = draftThinkingExplicit ? draftThinking : undefined;
    if (draftThinkingWrite !== undefined) {
      modeStore().thinkingBySession = { ...modeStore().thinkingBySession, [sid]: draftThinkingWrite };
      markThinkingPending(
        rawState.pendingThinkingBySession === undefined ? modeStore() : rawState,
        sid,
      );
    }
    markDraftPromotion({ workspaceId, sessionId: sid });
    modeStore().draftThinkingExplicit = false;
    workspacesStore().selectWorkspace(session.workspaceId ?? workspaceIdForCreate ?? workspaceId);
    const isWorktree = session.worktree !== undefined && session.worktree.setup.status !== 'local';
    track('session_created', {
      kind: 'new',
      source: sessionSource,
      is_worktree: isWorktree,
      ...(isWorktree ? { worktree_origin: 'product' } : {}),
    });
    await selectSession(session.id, {
      urlMode: stillOnStartingDraft() ? 'replace' : 'push',
      skipTrack: true,
      skipStatusRefresh: true,
    });
    permissionsStore().materializeDraft(sid, draftPermission);
    const { swarmMode, towerMode, towerBase } = modeStore().draftModes;
    if (modeStore().draftModes.planMode) {
      modeStore().planArmedBySession = { ...modeStore().planArmedBySession, [sid]: true };
      modeStore().savePlanModeToStorage();
    }
    if (swarmMode) {
      modeStore().swarmModeBySession = { ...modeStore().swarmModeBySession, [sid]: true };
      modeStore().saveSwarmModeToStorage();
      markSwarmPending({ pendingSwarmBySession: modeStore().pendingSwarmBySession }, sid);
    }
    if (towerMode) {
      modeStore().towerModeBySession = { ...modeStore().towerModeBySession, [sid]: true };
      modeStore().saveTowerModeToStorage();
      markTowerPending({ pendingTowerBySession: modeStore().pendingTowerBySession }, sid);
    }
    const draftSettings: PersistSessionProfilePatch = {
      thinking: draftThinkingWrite,
      permissionMode: draftPermission,
      swarmMode: swarmMode || undefined,
      towerMode: towerMode || undefined,
      towerBase: towerMode ? towerBase : undefined,
    };
    if (Object.values(draftSettings).some((value) => value !== undefined)) {
      if (draftThinkingWrite === undefined) void persistSessionProfile(draftSettings, sid);
      else void persistSessionProfile(draftSettings, sid, true);
    }
    if (draftThinkingWrite !== undefined && draftPick !== undefined && session.model !== draftPick) {
      void modelProvider.normalizeDraftSessionModel(sid, draftPick);
    }
    if (modeStore().draftModes.goalMode) {
      modeStore().goalModeBySession = { ...modeStore().goalModeBySession, [sid]: true };
      modeStore().saveGoalModeToStorage();
    }
    modeStore().draftModes.planMode = false;
    modeStore().draftModes.swarmMode = false;
    modeStore().draftModes.towerMode = false;
    modeStore().draftModes.towerBase = undefined;
    modeStore().draftModes.goalMode = false;
    return sid;
  }

  async function startSessionAndSendPrompt(
    workspaceId: string,
    prompt: PromptEnvelope,
  ): Promise<{ sessionId: string | null; promptRejected: boolean; promptStopped?: boolean; concurrent?: boolean }> {
    if (!promptStore().tryBeginStartingFirstPrompt(workspaceId)) {
      return { sessionId: null, promptRejected: false, concurrent: true };
    }
    let createdId: string | null = null;
    try {
      const sid = await createDraftSession(workspaceId);
      if (!sid) return { sessionId: null, promptRejected: false };
      createdId = sid;
      const outcome = await submitPromptInternal(sid, prompt, { throughWorktreeHold: true });
      return {
        sessionId: sid,
        promptRejected: outcome === 'rejected',
        ...(outcome === 'stopped' ? { promptStopped: true } : {}),
      };
    } catch (error) {
      pushOperationFailure('startSessionAndSendPrompt', error);
      return { sessionId: createdId, promptRejected: false };
    } finally {
      promptStore().endStartingFirstPrompt(workspaceId);
    }
  }

  async function startSessionAndActivateSkill(
    workspaceId: string,
    skillName: string,
    args?: string,
    attachments?: PromptAttachment[],
    snapshot?: PromptEnvelope['snapshot'],
    skillPath?: string,
  ): Promise<{ sessionId: string | null; activated: boolean }> {
    if (!promptStore().tryBeginStartingFirstPrompt(workspaceId)) return { sessionId: null, activated: false };
    const savedSnapshot = snapshot === undefined ? undefined : structuredClone(snapshot);
    let createdId: string | null = null;
    try {
      const sid = await createDraftSession(workspaceId);
      if (!sid) return { sessionId: null, activated: false };
      createdId = sid;
      const activated = await modelProvider.activateSkill(skillName, args, attachments, sid, { snapshot: savedSnapshot, skillPath });
      return { sessionId: sid, activated };
    } catch (error) {
      pushOperationFailure('startSessionAndActivateSkill', error);
      return { sessionId: createdId, activated: false };
    } finally {
      promptStore().endStartingFirstPrompt(workspaceId);
    }
  }

  async function startSessionAndOpenSideChat(
    workspaceId: string,
    prompt?: string | PromptEnvelopeContent,
  ): Promise<{ sessionId: string; target: SideChatTarget | null; sent: boolean } | null> {
    if (prompt !== undefined && typeof prompt !== 'string') prompt = structuredClone(prompt);
    if (!promptStore().tryBeginStartingFirstPrompt(workspaceId)) return null;
    let createdId: string | null = null;
    try {
      const sid = await createDraftSession(workspaceId, { local: true });
      if (!sid) return null;
      createdId = sid;
      const result = await sideChat.openSideChatOn(sid, prompt);
      if (result.target && !result.sent && typeof prompt === 'string' && prompt) {
        sideChatDrafts.set(result.target.agentId, prompt);
      }
      return { sessionId: sid, target: result.target, sent: result.sent };
    } catch (error) {
      pushOperationFailure('startSessionAndOpenSideChat', error);
      return createdId ? { sessionId: createdId, target: null, sent: false } : null;
    } finally {
      promptStore().endStartingFirstPrompt(workspaceId);
    }
  }

  function buildOptimisticUserMessage(
    sid: string,
    tempId: string,
    content: AppMessageContent[],
    skills: PromptSkillActivation[],
    extraMetadata?: Record<string, unknown>,
  ): AppMessage {
    return {
      id: tempId,
      sessionId: sid,
      role: 'user',
      content,
      createdAt: new Date().toISOString(),
      metadata: {
        'kimiWeb.optimisticUserMessage': true,
        ...extraMetadata,
        ...(skills.length > 0
          ? {
              origin: {
                kind: 'user',
                skillActivations: skills.map((skill, index) => ({
                  activationId: `optimistic-${index}-${skill.name}`,
                  skillName: skill.name,
                  skillPath: skill.path,
                  skillArgs: skill.args,
                })),
              },
            }
          : {}),
      },
    };
  }

  function rollBackSubmit(sid: string, tempId: string): 'rejected' {
    promptStore().removeOptimisticMessage(sid, tempId);
    return 'rejected';
  }

  function mainBusy(sid: string): boolean {
    return (
      promptStore().inFlightBySession[sid] === true ||
      isMainTurnRunning?.(sid) === true ||
      hasUnechoedPrompt?.(sid) === true ||
      (modernRuntime() &&
        (promptStore().isContinueTurnStarting(sid) || isCompacting?.(sid) === true))
    );
  }

  async function settleSessionSettings(sid: string): Promise<boolean> {
    const current = sessionsStore().sessions.find((s) => s.id === sid)?.model;
    const sendable = modelsStore().resolveSendModel(current);
    if (sendable !== null && sendable !== current) {
      void modelProvider.setSessionModel(sid, sendable);
    }
    return deps.whenSessionProfileSettled(sid);
  }

  async function commitArmedPlanMode(sid: string): Promise<boolean> {
    if (!(modeStore().planArmedBySession[sid] ?? false)) return true;
    modeStore().planArmedBySession = { ...modeStore().planArmedBySession, [sid]: false };
    modeStore().savePlanModeToStorage();
    if (modeStore().planModeBySession[sid] ?? false) return true;
    if (!(await persistSessionProfile({ planMode: true, towerMode: false }, sid))) return false;
    modeStore().planModeBySession = { ...modeStore().planModeBySession, [sid]: true };
    modeStore().towerModeBySession = { ...modeStore().towerModeBySession, [sid]: false };
    modeStore().saveTowerModeToStorage();
    return true;
  }

  const submitsInFlightBySession = new Map<string, number>();
  const reorderChainBySession = new Map<string, Promise<void>>();

  function beginSubmitFlight(sid: string): {
    sessionGenAtEntry: number;
    endFlight: () => void;
  } {
    let resolveSubmitReady!: () => void;
    const submitReady = {
      promise: new Promise<void>((resolve) => {
        resolveSubmitReady = resolve;
      }),
      resolve: () =>{  resolveSubmitReady(); },
    };
    pendingSubmitBySession.set(sid, submitReady);
    const sessionGenAtEntry = permissionsStore().sessionTeardownGenFor(sid);
    permissionsStore().noteSubmitPrepStart(sid);
    submitsInFlightBySession.set(sid, (submitsInFlightBySession.get(sid) ?? 0) + 1);
    promptStore().setInFlight(sid, true);
    return {
      sessionGenAtEntry,
      endFlight: () => {
        submitReady.resolve();
        if (pendingSubmitBySession.get(sid) === submitReady) pendingSubmitBySession.delete(sid);
        const remaining = (submitsInFlightBySession.get(sid) ?? 1) - 1;
        if (remaining > 0) submitsInFlightBySession.set(sid, remaining);
        else {
          submitsInFlightBySession.delete(sid);
          promptStore().setInFlight(sid, false);
        }
        permissionsStore().noteSubmitPrepEnd(sid);
      },
    };
  }

  const sentEnvelopes = new WeakMap<AppMessageContent[], QueuedPrompt>();

  function queuedOnServer(sid: string, promptId: string): boolean {
    return (promptStore().queueBySession[sid] ?? []).some((entry) => entry.promptId === promptId);
  }

  async function submitPromptInternal(
    sid: string,
    prompt: PromptEnvelope,
    opts?: {
      recoverConflicts?: boolean;
      throughWorktreeHold?: boolean;
      delivery?: PromptDelivery;
      editText?: string;
      followTowerMode?: boolean;
      replay?: QueuedPrompt['replay'];
      restoreCurrent?: () => boolean;
    },
  ): Promise<SendOutcome> {
    if (opts?.throughWorktreeHold === true ? worktreeBlocksSend(sid) : queueHeld(sid)) return 'rejected';
    const busyBeforeSubmit = sessionsStore().activeSessionId === sid && activity.value !== 'idle';
    const { sessionGenAtEntry, endFlight } = beginSubmitFlight(sid);
    const { text, skills } = prompt;
    let delivery: PromptDelivery = opts?.delivery ?? 'queue';
    const tempId = nextOptimisticMsgId();
    const replay = toRaw(opts?.replay);
    const promptId = (replay && restoreIds.get(replay)) ?? newPromptId();
    const unsent = { stopped: false };
    unsentPrompts.set(promptId, unsent);
    let outcome: SendOutcome | null = null;
    const withdraw = (): SendOutcome => {
      rollBackSubmit(sid, tempId);
      outcome = unsent.stopped ? 'ok' : 'rejected';
      return outcome;
    };
    const optimistic = () => promptStore().optimisticMessagesBySession[sid]?.find((message) => message.id === tempId);
    const noteAnswered = () => {
      const metadata = optimistic()?.metadata;
      promptStore().patchOptimisticMessage(sid, tempId, {
        'kimiWeb.unanswered': undefined,
        'kimiWeb.missingFromQueue': undefined,
      });
      return metadata;
    };
    const markDelivery = (steered: boolean) =>
      steered
        ? { 'kimiWeb.steered': true, 'kimiWeb.steerPhase': 'sending' }
        : { 'kimiWeb.steered': undefined, 'kimiWeb.steerPhase': undefined };
    try {
      const api = getKimiWebApi();
      if (!replay && hasUnresolvedSessionReferences(text)) await resolveSessionReferences(text);
      const content = replay?.content ?? buildPromptContent(prompt);
      if (content.length === 0 && (!replay || skills.length === 0)) return 'rejected';

      const promptMetadata = replay ? replay.clientMetadata : buildPromptMetadata(prompt);
      const metadata =
        opts?.editText === undefined
          ? promptMetadata
          : { ...promptMetadata, edit_text: opts.editText };
      sentEnvelopes.set(toRaw(content), {
        ...prompt,
        editText: opts?.editText,
        replay: { content, clientMetadata: metadata },
      });
      const expectQueued =
        opts?.throughWorktreeHold !== true &&
        delivery !== 'steer' &&
        (busyBeforeSubmit ||
          (submitsInFlightBySession.get(sid) ?? 0) > 1 ||
          promptStore().isContinueTurnStarting(sid) ||
          isMainTurnRunning?.(sid) === true ||
          isCompacting?.(sid) === true ||
          promptStore().pendingCompactionBySession[sid] !== undefined ||
          hasUnechoedPrompt?.(sid) === true ||
          (promptStore().queueBySession[sid]?.length ?? 0) > 0);
      promptStore().addOptimisticMessage(sid, buildOptimisticUserMessage(sid, tempId, content, skills, {
        'kimiWeb.promptId': promptId,
        'kimiWeb.queued': expectQueued ? true : undefined,
        'kimiWeb.unanswered': true,
        ...markDelivery(delivery === 'steer'),
        ...(prompt.snapshot === undefined ? {} : { 'kimiWeb.composerSnapshot': prompt.snapshot }),
        ...(metadata === undefined ? {} : { 'kimiWeb.clientMetadata': metadata }),
      }));

      if (!replay && !(await commitArmedPlanMode(sid))) return withdraw();

      if (!replay && (modeStore().goalModeBySession[sid] ?? false) && text) {
        if (!(await persistSessionProfile({ goalObjective: text.trim(), planMode: false, towerMode: false }, sid))) return withdraw();
        modeStore().planModeBySession = { ...modeStore().planModeBySession, [sid]: false };
        if (modeStore().towerModeBySession[sid]) {
          modeStore().towerModeBySession = { ...modeStore().towerModeBySession, [sid]: false };
          modeStore().saveTowerModeToStorage();
        }
        modeStore().goalModeBySession = { ...modeStore().goalModeBySession, [sid]: false };
        modeStore().saveGoalModeToStorage();
      }

      if (!(await settleSessionSettings(sid))) return withdraw();
      if (opts?.followTowerMode === true) {
        delivery = deliveryForSend(sid);
        promptStore().patchOptimisticMessage(sid, tempId, {
          ...markDelivery(delivery === 'steer'),
          ...(delivery === 'steer' ? { 'kimiWeb.queued': undefined } : {}),
        });
      }

      const request = {
        promptId,
        content,
        metadata,
        skills: skills.length > 0 ? skills : undefined,
        ...(modernRuntime() || delivery !== 'queue' ? { delivery } : {}),
      };
      const attempt = () => submitWithNetworkRetry(async () => {
        if (permissionsStore().sessionTeardownGenFor(sid) !== sessionGenAtEntry) return null;
        if (unsent.stopped || opts?.restoreCurrent?.() === false) return null;
        unsentPrompts.delete(promptId);
        if (replay) restoreIds.set(replay, promptId);
        return api.submitPrompt(sid, request);
      });
      const result = opts?.recoverConflicts === true
        ? await retryWhileOccupied(sid, attempt)
        : await attempt();
      if (result === null) return withdraw();
      if (replay) restoreIds.delete(replay);
      if (result.status === 'failed') throw new PromptFailedError(promptId);
      if (result.aborted === true) {
        rollBackSubmit(sid, tempId);
        outcome = 'stopped';
        return outcome;
      }
      const pending = noteAnswered();
      if (opts?.throughWorktreeHold === true) {
        sentToWorktreeHold.set(sid, { promptId, prompt });
        outcome = 'ok';
        return outcome;
      }

      if (result.acceptedAs === 'queue') {
        if (pending?.['kimiWeb.missingFromQueue'] === true) {
          promptStore().removeOptimisticMessage(sid, tempId);
        } else if (pending && pending['kimiWeb.queueSteer'] !== true) {
          promptStore().patchOptimisticMessage(sid, tempId, {
            'kimiWeb.queued': true,
            ...(pending['kimiWeb.queued'] !== true ? { 'kimiWeb.shownBeforeQueued': true } : {}),
            ...markDelivery(false),
          });
        }
        outcome = 'queued';
        return outcome;
      }
      if (result.acceptedAs === 'steer') {
        promptStore().patchOptimisticMessage(sid, tempId, {
          'kimiWeb.queued': undefined,
          'kimiWeb.steered': true,
          'kimiWeb.steerPhase': 'accepted',
        });
      } else {
        promptStore().patchOptimisticMessage(sid, tempId, {
          'kimiWeb.queued': undefined,
          ...markDelivery(false),
        });
      }
      outcome = 'ok';
      return outcome;
    } catch (error) {
      if (!opts?.throughWorktreeHold && transcriptHasPrompt?.(sid, promptId) === true) {
        promptStore().removeOptimisticMessage(sid, tempId);
        outcome = 'ok';
        return outcome;
      }
      const optimisticMeta = optimistic()?.metadata;
      if (!opts?.throughWorktreeHold && (
        queuedOnServer(sid, promptId) ||
        optimisticMeta?.['kimiWeb.dequeued'] === true ||
        optimisticMeta?.['kimiWeb.queueSteer'] === true
      )) {
        const pending = noteAnswered();
        if (pending?.['kimiWeb.queueSteer'] !== true) {
          promptStore().patchOptimisticMessage(sid, tempId, {
            'kimiWeb.queued': true,
            ...markDelivery(false),
          });
        }
        outcome = 'queued';
        return outcome;
      }
      const withdrawn = withdraw();
      if (withdrawn === 'ok') return withdrawn;
      const dismissedOccupied = opts?.recoverConflicts === true && isSessionOccupiedError(error);
      if (!dismissedOccupied) pushSendFailure(delivery === 'steer' ? 'steer' : 'sendPrompt', error, sid);
      return withdrawn;
    } finally {
      unsentPrompts.delete(promptId);
      endFlight();
      if (outcome === 'ok' || outcome === 'stopped') resumeQueueIfIdle(sid);
    }
  }

  function promptBacklog(sid: string, ignoreModelSwitchHold = false): 'busy' | 'lined-up' | 'clear' {
    if (
      activity.value !== 'idle' ||
      promptStore().inFlightBySession[sid] ||
      promptStore().isContinueTurnStarting(sid) ||
      isCompacting?.(sid) === true ||
      promptStore().pendingCompactionBySession[sid] !== undefined ||
      queueHeld(sid, ignoreModelSwitchHold) ||
      (promptStore().queueBySession[sid]?.length ?? 0) > 0
    ) {
      return 'busy';
    }
    if (
      promptStore().isCompactFlushHeld(sid) ||
      (promptStore().queuedBySession[sid]?.length ?? 0) > 0 ||
      promptStore().isSteerInFlight(sid)
    ) {
      return 'lined-up';
    }
    return 'clear';
  }

  function steersIntoRunningTurn(sid: string): boolean {
    return modeStore().towerModeBySession?.[sid] ?? false;
  }

  function deliveryForSend(sid: string): PromptDelivery {
    if (!steersIntoRunningTurn(sid)) return 'queue';
    return isMainWaitForWaiting?.(sid) === true ? 'queue' : 'steer';
  }

  function profileWritePending(sid: string): boolean {
    return sessionRuntimeStore().profileWriteChainBySid.has(sid);
  }

  function wouldEnqueuePrompt(sid?: string): boolean {
    const target = sid ?? sessionsStore().activeSessionId;
    if (target === undefined) return false;
    if (queueHeld(target)) return true;
    return promptBacklog(target) !== 'clear' && deliveryForSend(target) === 'queue';
  }

  function wouldSteerPrompt(sid?: string): boolean {
    const target = sid ?? sessionsStore().activeSessionId;
    if (target === undefined || queueHeld(target)) return false;
    return promptBacklog(target) !== 'clear' && deliveryForSend(target) === 'steer';
  }

  async function sendPrompt(
    prompt: PromptEnvelope,
    editText?: string,
    opts?: { recoverConflicts?: boolean; forceQueue?: boolean },
  ): Promise<SendOutcome> {
    const sid = sessionsStore().activeSessionId;
    if (!sid) return 'rejected';

    if (modernRuntime()) {
      if (worktreeBlocksSend(sid)) return 'rejected';
      if (
        queueHeld(sid) ||
        promptStore().isCompactFlushHeld(sid) ||
        (promptStore().queuedBySession[sid]?.length ?? 0) > 0
      ) {
        enqueue(prompt, editText);
        if (promptBacklog(sid) === 'lined-up') flushQueueHead(sid);
        return 'queued';
      }
      const delivery = opts?.forceQueue === true ? 'queue' : deliveryForSend(sid);
      return submitPromptInternal(sid, prompt, {
        ...opts,
        delivery,
        editText,
        followTowerMode: opts?.forceQueue !== true,
      });
    }

    if (worktreeBlocksSend(sid)) return 'rejected';
    if (worktreeGated(sid)) {
      enqueue(prompt, editText);
      return 'queued';
    }

    const backlog = promptBacklog(sid);
    if (backlog !== 'clear') {
      if (!opts?.forceQueue && steersIntoRunningTurn(sid)) {
        const joinedWrite = profileWritePending(sid) ? deps.whenSessionProfileSettled(sid) : undefined;
        const outcome = await chainSteer(sid, async () => {
          if (joinedWrite !== undefined || profileWritePending(sid)) {
            const settled =
              (joinedWrite === undefined || (await joinedWrite)) &&
              (!profileWritePending(sid) || (await deps.whenSessionProfileSettled(sid)));
            if (!settled || sessionsStore().activeSessionId !== sid) return 'rejected' as const;
          }
          return steersIntoRunningTurn(sid) ?  steerPromptNow(sid, prompt, editText) : ('requeue' as const);
        });
        if (outcome === 'requeue') {
          promptStore().enqueueForSession(sid, prompt, editText);
          resumeQueueIfIdle(sid);
          return 'queued';
        }
        return outcome === 'noop' ? 'rejected' : outcome;
      }
      enqueue(prompt, editText);
      if (backlog === 'lined-up') flushQueueHead(sid);
      return 'queued';
    }

    return submitPromptInternal(sid, prompt, {
      ...opts,
      delivery: opts?.forceQueue === true ? 'queue' : deliveryForSend(sid),
      editText,
      followTowerMode: opts?.forceQueue !== true,
    });
  }

  async function runSteerIntoTurn(
    sid: string,
    prompt: PromptEnvelope,
    direct = false,
  ): Promise<SendOutcome> {
    const { skills } = prompt;
    promptStore().noteSteerStart(sid);
    try {
      if (!mainBusy(sid) && activity.value === 'idle' && isMainWaitForWaiting?.(sid) !== true) {
        return await submitPromptInternal(sid, prompt, { delivery: 'steer' });
      }
      if (hasUnresolvedSessionReferences(prompt.text)) await resolveSessionReferences(prompt.text);

      const content = buildPromptContent(prompt);
      const tempId = nextOptimisticMsgId();
      const promptId = newPromptId();
      const optimisticMsg = buildOptimisticUserMessage(sid, tempId, content, skills, {
        'kimiWeb.steered': true,
        'kimiWeb.steerPhase': 'sending',
        'kimiWeb.promptId': promptId,
        ...(prompt.snapshot === undefined ? {} : { 'kimiWeb.composerSnapshot': prompt.snapshot }),
      });
      promptStore().addOptimisticMessage(sid, optimisticMsg);

      const sessionGenAtEntry = permissionsStore().sessionTeardownGenFor(sid);
      permissionsStore().noteSubmitPrepStart(sid);
      let steerOutcome: SendOutcome | null = null;
      try {
        const api = getKimiWebApi();
        if (
          !(await settleSessionSettings(sid)) ||
          permissionsStore().sessionTeardownGenFor(sid) !== sessionGenAtEntry
        ) {
          promptStore().removeOptimisticMessage(sid, tempId);
          steerOutcome = 'rejected';
          return steerOutcome;
        }
        const request = {
          promptId,
          content,
          metadata: buildPromptMetadata(prompt),
          skills: skills.length > 0 ? skills : undefined,
          delivery: 'steer' as const,
        };
        const result = await submitWithNetworkRetry(() => direct ? api.steerPrompt(sid, request) : api.submitPrompt(sid, request));
        if (result.status === 'failed') throw new PromptFailedError(promptId);

        if (result.acceptedAs === 'steer' || direct) {
          promptStore().patchOptimisticMessage(sid, tempId, {
            'kimiWeb.queued': undefined,
            'kimiWeb.steered': true,
            'kimiWeb.steerPhase': 'accepted',
          });
          steerOutcome = 'ok';
          return steerOutcome;
        }
        if (result.acceptedAs !== 'queue' && result.status !== 'queued') {
          promptStore().patchOptimisticMessage(sid, tempId, {
            'kimiWeb.queued': undefined,
            'kimiWeb.steered': true,
            'kimiWeb.steerPhase': 'accepted',
          });
          steerOutcome = 'ok';
          return steerOutcome;
        }

        try {
          const steerResult = await api.steerPrompts(sid, [promptId]);
          if (!steerResult.steered || !steerResult.promptIds.includes(promptId)) {
            promptStore().patchOptimisticMessage(sid, tempId, { 'kimiWeb.steered': undefined, 'kimiWeb.steerPhase': undefined });
          } else {
            promptStore().patchOptimisticMessage(sid, tempId, { 'kimiWeb.steerPhase': 'accepted', 'kimiWeb.queued': undefined });
          }
        } catch (error) {
          if (isDaemonApiError(error) && error.code === 40402) {
            promptStore().patchOptimisticMessage(sid, tempId, { 'kimiWeb.steered': undefined });
          }
        }
        steerOutcome = 'ok';
        return steerOutcome;
      } catch (error) {
        if (transcriptHasPrompt?.(sid, promptId) === true) {
          promptStore().removeOptimisticMessage(sid, tempId);
          steerOutcome = 'ok';
          return steerOutcome;
        }
        if (queuedOnServer(sid, promptId)) {
          promptStore().patchOptimisticMessage(sid, tempId, {
            'kimiWeb.queued': true,
            'kimiWeb.steered': undefined,
            'kimiWeb.steerPhase': undefined,
          });
          steerOutcome = 'queued';
          return steerOutcome;
        }
        promptStore().removeOptimisticMessage(sid, tempId);
        pushSendFailure('steer', error, sid);
        steerOutcome = 'rejected';
        return steerOutcome;
      } finally {
        permissionsStore().noteSubmitPrepEnd(sid);
      }
    } finally {
      promptStore().noteSteerSettled(sid);
    }
  }

  function resumeQueueIfIdle(sid: string): void {
    if (promptStore().isSteerInFlight(sid) || mainBusy(sid)) return;
    flushQueueHead(sid);
  }

  async function steerPrompt(
    prompt: PromptEnvelope,
    editText?: string,
    targetSid?: string,
  ): Promise<SendOutcome | 'noop'> {
    const sid = targetSid ?? sessionsStore().activeSessionId;
    if (!sid) return modernRuntime() ? 'rejected' : 'noop';
    if (modernRuntime()) {
      if (worktreeBlocksSend(sid)) return 'rejected';
      if (queueHeld(sid)) {
        promptStore().enqueueForSession(sid, prompt, editText);
        return 'queued';
      }
      if ((promptStore().queuedBySession[sid]?.length ?? 0) > 0) {
        return chainSteer(sid, () => steerPromptNow(sid, prompt, editText));
      }
      return submitPromptInternal(sid, prompt, { delivery: 'steer', editText });
    }
    if (queueHeld(sid)) {
      promptStore().enqueueForSession(sid, prompt, editText);
      return 'queued';
    }
    return chainSteer(sid, () => steerPromptNow(sid, prompt, editText));
  }

  async function steerPromptDirect(prompt: PromptEnvelope, targetSid?: string): Promise<'ok' | 'rejected' | 'noop'> {
    const sid = targetSid ?? sessionsStore().activeSessionId;
    if (!sid) return 'noop';
    const chained = chainSteer(sid, async () => {
      await pendingSubmitBySession.get(sid)?.promise;
      const outcome = await runSteerIntoTurn(sid, prompt, true);
      return outcome;
    });
    const raw = await chained;
    const outcome: 'ok' | 'rejected' = raw === 'rejected' ? 'rejected' : 'ok';
    if (outcome !== 'ok' && isCurrentSteerChain(sid, chained)) resumeQueueIfIdle(sid);
    return outcome;
  }

  async function steerPromptNow(
    sid: string,
    livePrompt: PromptEnvelope,
    liveEditText?: string,
  ): Promise<SendOutcome | 'noop'> {
    const entries = promptStore().queuedBySession[sid] ?? [];
    const barrierIndex = entries.findIndex((entry) => entry.kind === 'compact');
    const queue = barrierIndex >= 0 ? entries.slice(0, barrierIndex) : entries;
    let liveQueued = false;
    if (barrierIndex >= 0) {
      promptStore().enqueueForSession(sid, livePrompt, liveEditText);
      liveQueued = true;
    }
    const live = barrierIndex >= 0 ? undefined : livePrompt;
    const prepared = prepareMergedPromptSnapshots([
      ...queue.map(queuedPromptEnvelope),
      ...(live === undefined ? [] : [live]),
    ]);
    const preparedLive = live === undefined ? undefined : prepared.prompts.at(-1);
    const parts: string[] = [];
    const mergedAttachments: PromptAttachment[] = [];
    let mergedFileCount = 0;
    let mergedMediaCount = 0;
    for (const q of prepared.prompts.slice(0, queue.length)) {
      const trimmed = q.text.trim();
      if (trimmed) parts.push(offsetAttachmentLinkIndices(trimmed, mergedFileCount, mergedMediaCount));
      if (q.attachments?.length) {
        mergedAttachments.push(...q.attachments);
        mergedFileCount += q.attachments.filter((a) => a.kind === 'file').length;
        mergedMediaCount += q.attachments.filter((a) => a.kind === 'image' || a.kind === 'video').length;
      }
    }
    const liveText = preparedLive?.text.trim() ?? '';
    if (liveText) parts.push(offsetAttachmentLinkIndices(liveText, mergedFileCount, mergedMediaCount));
    if (preparedLive !== undefined && preparedLive.attachments.length > 0) {
      mergedAttachments.push(...preparedLive.attachments);
    }
    if (parts.length === 0 && mergedAttachments.length === 0) return liveQueued ? 'queued' : 'noop';
    if (queue.length > 0) {
      const current = promptStore().queuedBySession[sid] ?? [];
      promptStore().setQueuedEntries(sid, barrierIndex >= 0 ? current.slice(barrierIndex) : []);
    }
    const merged = parts.join('\n\n');
    const mergedSkills: PromptSkillActivation[] = [];
    const seenSkills = new Set<string>();
    const availableSkills = modelsStore().skillsBySession[sid] ?? [];
    const mergeSkills = (entries: readonly PromptSkillActivation[]): void => {
      for (const skill of entries) {
        const normalized = { ...skill, path: skill.path ?? defaultSkillPath(availableSkills, skill.name) };
        const key = skillIdentity(normalized);
        if (seenSkills.has(key)) continue;
        seenSkills.add(key);
        mergedSkills.push(normalized);
      }
    };
    for (const q of queue) mergeSkills(q.skills ?? []);
    mergeSkills(live?.skills ?? []);

    const restoreQueue = (): void => {
      if (queue.length === 0) return;
      const current = promptStore().queuedBySession[sid] ?? [];
      promptStore().setQueuedEntries(sid, [...queue, ...current]);
    };

    const outcome = await runSteerIntoTurn(sid, {
      text: merged,
      snapshot: prepared.snapshot,
      attachments: mergedAttachments,
      skills: mergedSkills,
    });
    if (outcome === 'rejected') restoreQueue();
    if (outcome !== 'ok' && outcome !== 'queued') resumeQueueIfIdle(sid);
    return liveQueued ? 'queued' : outcome;
  }

  async function steerQueued(target: number | string): Promise<'ok' | 'rejected'> {
    const sid = sessionsStore().activeSessionId;
    if (!sid) return 'rejected';
    const store = promptStore();
    const item = queueTarget(sid, target);
    if (!item) return 'rejected';
    const { key, current } = item;
    if (item.source === 'local') {
      pendingQueueActions.add(key);
      try {
        const outcome = await chainSteer(sid, (): Promise<SendOutcome> => {
          if (!current()) return Promise.resolve('rejected');
          return steerQueuedNow(sid, item.id);
        });
        return outcome === 'rejected' ? 'rejected' : 'ok';
      } finally {
        pendingQueueActions.delete(key);
      }
    }
    const { id, input, pending } = item;
    const tempId = pending?.id ?? nextOptimisticMsgId();
    const sending = {
      'kimiWeb.steered': true,
      'kimiWeb.steerPhase': 'sending',
      'kimiWeb.queueSteer': true,
    };
    if (pending) store.patchOptimisticMessage(sid, tempId, sending);
    else {
      const snapshot = input.clientMetadata?.['kimi_code_composer'];
      store.addOptimisticMessage(sid, buildOptimisticUserMessage(sid, tempId, input.content, input.skills ?? [], {
        ...sending,
        'kimiWeb.promptId': id,
        ...(snapshot === undefined ? {} : { 'kimiWeb.composerSnapshot': snapshot }),
      }));
    }
    const rollback = () => {
      if (!pending) store.removeOptimisticMessage(sid, tempId);
      else store.patchOptimisticMessage(sid, tempId, {
        'kimiWeb.queueSteer': undefined,
        'kimiWeb.steered': undefined,
        'kimiWeb.steerPhase': undefined,
      });
    };
    try {
      const result = await getKimiWebApi().steerPrompts(sid, [id]);
      if (!current()) return 'rejected';
      if (result.steered && result.promptIds.includes(id)) {
        store.patchOptimisticMessage(sid, tempId, {
          'kimiWeb.queued': undefined,
          'kimiWeb.steerPhase': 'accepted',
        });
        store.dropQueueEntry(sid, id);
        return 'ok';
      }
      rollback();
      return 'rejected';
    } catch (error) {
      if (!current()) return 'rejected';
      if (transcriptHasPrompt?.(sid, id) === true) {
        discardQueuedPrompt(sid, id);
        return 'ok';
      }
      if (isDaemonApiError(error) && error.code === PROMPT_NOT_FOUND_CODE) {
        if (queuedOnServer(sid, id)) discardQueuedPrompt(sid, id);
        else rollback();
      } else {
        rollback();
        pushOperationFailure('steerQueued', error, { sessionId: sid });
      }
      return 'rejected';
    }
  }

  async function steerQueuedNow(sid: string, key: string): Promise<SendOutcome> {
    const current = promptStore().queuedBySession[sid] ?? [];
    const index = current.findIndex((entry) => localQueueId(entry) === key);
    const entry = index >= 0 ? current[index] : undefined;
    if (entry === undefined) return 'rejected';
    if (entry.kind === 'compact') return 'rejected';
    const attachments = entry.attachments ?? [];
    if (entry.text.trim().length === 0 && attachments.length === 0 && !entry.replay) return 'rejected';
    if (queueHeld(sid)) return 'queued';
    const generation = permissionsStore().sessionTeardownGenFor(sid);
    const useServerQueue = modernRuntime();
    promptStore().removeQueuedAt(sid, index);
    const envelope = queuedPromptEnvelope(entry);
    const outcome = useServerQueue
      ? await submitPromptInternal(sid, envelope, { delivery: 'steer', editText: entry.editText, replay: entry.replay })
      : await runSteerIntoTurn(sid, envelope);
    if (generation !== permissionsStore().sessionTeardownGenFor(sid)) return 'rejected';
    if (outcome === 'rejected' && sessionOf(sid)) {
      const remaining = promptStore().queuedBySession[sid] ?? [];
      const next = current.slice(index + 1).find((candidate) => remaining.includes(candidate));
      const restoreAt = next ? remaining.indexOf(next) : Math.min(index, remaining.length);
      promptStore().restoreQueueEntry(sid, entry, restoreAt);
    }
    if (!useServerQueue && outcome !== 'ok' && outcome !== 'queued') resumeQueueIfIdle(sid);
    return outcome;
  }

  async function uploadImage(file: Blob, name?: string, onProgress?: (loaded: number, total: number) => void, signal?: AbortSignal): Promise<{ fileId: string; name: string; mediaType: string } | null> {
    try {
      const api = getKimiWebApi();
      const hostId = workspacesStore().visibleWorkspace?.hostId;
      const result = await api.uploadFile({ file, name, hostId, onProgress, signal });
      return { fileId: result.id, name: result.name, mediaType: result.mediaType };
    } catch (error) {
      if (error instanceof DOMException && error.name === 'AbortError') return null;
      pushOperationFailure('uploadImage', error);
      return null;
    }
  }

  function enqueue(
    prompt: PromptEnvelope,
    editText?: string,
  ): void {
    const sid = sessionsStore().activeSessionId;
    if (!sid) return;
    promptStore().enqueueForSession(sid, prompt, editText);
  }

  function flushQueueHead(sid: string): void {
    if (queueHeld(sid)) return;
    if (promptStore().isSteerInFlight(sid)) return;
    if (promptStore().isCompactFlushHeld(sid)) return;
    const next = (promptStore().queuedBySession[sid] ?? [])[0];
    if (next === undefined) return;
    if (next.kind === 'compact') {
      flushCompactHead(sid, next);
      return;
    }
    const key = localQueueId(next);
    const exhausted = promptStore().queueFlushFailureFor(sid);
    if (exhausted?.key === key && exhausted.count >= MAX_QUEUE_FLUSH_FAILURES) return;
    promptStore().dropQueueHead(sid);
    void submitPromptInternal(sid, queuedPromptEnvelope(next), {
      delivery: 'queue',
      editText: next.editText,
      replay: next.replay,
    }).then((outcome) => {
      if (outcome !== 'rejected') {
        promptStore().clearQueueFlushFailure(sid);
        return;
      }
      if (!sessionsStore().sessions.some((s) => s.id === sid)) {
        promptStore().clearQueueFlushFailure(sid);
        return;
      }
      const previous = promptStore().queueFlushFailureFor(sid);
      const count = previous !== undefined && previous.key === key ? previous.count + 1 : 1;
      promptStore().noteQueueFlushFailure(sid, key, count);
      promptStore().restoreQueueEntry(sid, next);
    });
  }

  function flushCompactHead(sid: string, item: QueuedPrompt): void {
    if (promptStore().isCompactFlushHeld(sid) || isCompacting?.(sid) === true) return;
    const autoCompactedAt = promptStore().autoCompactedAt(sid);
    if (item.enqueuedAt !== undefined && autoCompactedAt !== undefined && autoCompactedAt >= item.enqueuedAt) {
      promptStore().dropQueueHead(sid);
      warningsStore().pushWarning({
        severity: 'info',
        title: t('commands.compactQueue.skippedAuto'),
      });
      flushQueueHead(sid);
      return;
    }
    promptStore().dropQueueHead(sid);
    promptStore().holdCompactFlush(sid);
    promptStore().beginCompactStart(sid);
    void getKimiWebApi()
      .compactSession(sid, item.instruction)
      .then(
        (result) => {
          if (result.acceptedAs === 'queue') {
            promptStore().settleCompactStart(sid);
            promptStore().setPendingCompaction(sid, {
              promptId: result.promptId,
              ...(item.instruction === undefined ? {} : { instruction: item.instruction }),
            });
            return;
          }
          promptStore().holdCompactStartGrace(sid);
        },
        (error) => {
          promptStore().settleCompactStart(sid);
          if (!promptStore().releaseCompactFlush(sid)) return;
          const retries = (item.compactRetries ?? 0) + 1;
          if (retries >= MAX_QUEUE_FLUSH_FAILURES) {
            modelSwitchConfirmStore().noteCompactionSettled(sid, 'request-failed');
            pushOperationFailure('compact', error, { sessionId: sid });
            flushQueueHead(sid);
            return;
          }
          promptStore().restoreQueueEntry(sid, { ...item, compactRetries: retries });
          setTimeout(() =>{  resumeQueueIfIdle(sid); }, COMPACT_RETRY_DELAY_MS);
        },
      );
  }

  function resumeAfterCompaction(sid: string): void {
    promptStore().releaseCompactFlush(sid);
    if (
      promptStore().isSteerInFlight(sid) ||
      promptStore().inFlightBySession[sid] === true ||
      isMainTurnRunning?.(sid) === true ||
      hasUnechoedPrompt?.(sid) === true
    ) {
      return;
    }
    flushQueueHead(sid);
  }

  function resumeAfterExhaustedHeadChanged(
    sid: string,
    previousHead: { id?: string; text: string } | undefined,
    nextHead: { id?: string; text: string } | undefined,
  ): void {
    if (previousHead === undefined) return;
    const previousKey = localQueueId(previousHead);
    const nextKey = nextHead === undefined ? undefined : localQueueId(nextHead);
    if (previousKey === nextKey) return;
    const failures = promptStore().queueFlushFailureFor(sid);
    if (failures?.key !== previousKey || failures.count < MAX_QUEUE_FLUSH_FAILURES) return;
    promptStore().clearQueueFlushFailure(sid);
    resumeQueueIfIdle(sid);
  }

  async function abortCurrentPrompt(): Promise<boolean> {
    const sid = sessionsStore().activeSessionId;
    if (!sid) return false;
    if (isSessionWorktreeSettingUp(sessionOf(sid))) return runSessionWorktreeAction(sid, 'cancel');
    const promptId = promptIdToAbort?.(sid);
    const api = getKimiWebApi();

    if (promptId !== undefined) {
      try {
        const unsent = unsentPrompts.get(promptId);
        if (unsent !== undefined) unsent.stopped = true;
        else if (!(await api.abortPrompt(sid, promptId)).aborted) return false;
        const pending = promptStore().optimisticMessagesBySession[sid] ?? [];
        promptStore().setOptimisticMessages(sid, pending.filter((msg) => msg.metadata?.['kimiWeb.promptId'] !== promptId));
        resumeQueueIfIdle(sid);
        return true;
      } catch (error) {
        if (!isDaemonApiError(error) || error.code !== PROMPT_NOT_FOUND_CODE) {
          pushOperationFailure('abortCurrentPrompt', error, { sessionId: sid });
        }
        return false;
      }
    }

    if (!mainBusy(sid)) return false;
    try {
      const result = await api.cancelSession(sid);
      return  result.cancelled;
    } catch (error) {
      pushOperationFailure('abortCurrentPrompt', error, { sessionId: sid });
      return false;
    }
  }

  async function cancelScheduledCompaction(targetSid?: string): Promise<boolean> {
    const sid = targetSid ?? sessionsStore().activeSessionId;
    if (!sid) return false;
    const pending = promptStore().pendingCompactionBySession[sid];
    if (pending === undefined) return false;
    try {
      const { aborted } = await getKimiWebApi().abortPrompt(sid, pending.promptId);
      if (aborted) promptStore().setPendingCompaction(sid, undefined);
      return aborted;
    } catch (error) {
      if (isDaemonApiError(error) && error.code === PROMPT_NOT_FOUND_CODE) {
        promptStore().setPendingCompaction(sid, undefined);
        return false;
      }
      pushOperationFailure('cancelScheduledCompaction', error, { sessionId: sid });
      return false;
    }
  }

  async function continueSession(targetSid?: string): Promise<'ok' | 'rejected' | 'noop'> {
    const sid = targetSid ?? sessionsStore().activeSessionId;
    if (!sid || mainBusy(sid) || promptBacklog(sid) !== 'clear') return 'noop';
    const { sessionGenAtEntry, endFlight } = beginSubmitFlight(sid);
    const turnIdBefore = lastAgentTurnId?.(sid);
    sessionRatingStore().endSession(sid);
    try {
      if (!(await commitArmedPlanMode(sid)) || !(await settleSessionSettings(sid))) return 'rejected';
      const api = getKimiWebApi();
      const result = await retryWhileOccupied(sid, async () => {
        if (permissionsStore().sessionTeardownGenFor(sid) !== sessionGenAtEntry) return null;
        return api.continueSession(sid);
      });
      if (result === null) return 'rejected';
      if (isMainTurnRunning?.(sid) !== true && lastAgentTurnId?.(sid) === turnIdBefore) {
        promptStore().beginContinueTurnStart(sid);
      }
      return 'ok';
    } catch (error) {
      if (!isSessionOccupiedError(error)) pushSendFailure('continueSession', error, sid);
      return 'rejected';
    } finally {
      endFlight();
    }
  }

  async function sendTowerPrompt(text: string, editText?: string): Promise<void> {
    const sid = sessionsStore().activeSessionId;
    if (!sid) {
      const wsId = workspacesStore().activeWorkspaceId;
      if (!wsId) return;
      await startSessionAndSendPrompt(wsId, createPromptEnvelope({ text }));
      return;
    }
    const busy = activity.value !== 'idle' || promptStore().inFlightBySession[sid] === true;
    if (busy && (modeStore().towerModeBySession?.[sid] ?? false)) {
      await steerPrompt(createPromptEnvelope({ text }));
      return;
    }
    await sendPrompt(createPromptEnvelope({ text }), editText);
  }

  const pendingQueueActions = new Set<string>();

  function queueTarget(sid: string, target: number | string) {
    const store = promptStore();
    const local = store.queuedBySession[sid] ?? [];
    if (typeof target === 'number') {
      const entry = local[target];
      if (!entry) return;
      target = localQueueId(entry);
    }
    const id = target;
    const generation = permissionsStore().sessionTeardownGenFor(sid);
    const key = `${sid}\n${generation}\n${id}`;
    if (pendingQueueActions.has(key) || transcriptHasPrompt?.(sid, id)) return;
    const current = () => generation === permissionsStore().sessionTeardownGenFor(sid);
    const pending = store.optimisticMessagesBySession[sid]?.findLast(
      (message) => message.metadata?.['kimiWeb.promptId'] === id,
    );
    if (pending?.metadata?.['kimiWeb.steered'] === true) return;
    const input = store.queueBySession[sid]?.find((entry) => entry.promptId === id);
    if (input) return { source: 'server', id, key, current, input, pending } as const;
    if (pending) return;
    const index = local.findIndex((entry) => localQueueId(entry) === id);
    if (index >= 0) return { source: 'local', id, key, current, index } as const;
    return;
  }

  function discardQueuedPrompt(sid: string, id: string): void {
    const store = promptStore();
    store.dropQueueEntry(sid, id);
    const messages = store.optimisticMessagesBySession[sid];
    if (messages) store.setOptimisticMessages(sid, messages.filter((m) => m.metadata?.['kimiWeb.promptId'] !== id));
  }

  function serverQueuePrompt(
    sid: string,
    { input, pending }: Extract<ReturnType<typeof queueTarget>, { source: 'server' }>,
  ): QueuedPrompt {
    const sent = pending && sentEnvelopes.get(toRaw(pending.content));
    if (sent) return sent;
    const { content, skills, clientMetadata } = toRaw(input);
    const snapshot = parseComposerSnapshot(clientMetadata?.['kimi_code_composer'] ?? pending?.metadata?.['kimiWeb.composerSnapshot']) ?? undefined;
    const editText = clientMetadata?.['edit_text'];
    return {
      ...promptFromSentContent(content, sid, snapshot),
      snapshot,
      editText: typeof editText === 'string' ? editText : undefined,
      skills: skills ?? [],
      replay: { content, clientMetadata },
    };
  }

  async function unqueue(target: number | string, reason: 'withdraw' | 'edit' = 'withdraw'): Promise<boolean> {
    const sid = sessionsStore().activeSessionId;
    if (!sid) return false;
    const item = queueTarget(sid, target);
    if (!item) return false;
    const store = promptStore();
    if (item.source === 'local') {
      const entry = store.queuedBySession[sid]?.[item.index];
      if (!entry) return false;
      const removed = store.removeQueuedAt(sid, item.index);
      if (!removed) return false;
      if (reason === 'withdraw') store.rememberWithdrawal(sid, item.id, toRaw(entry), true);
      resumeAfterExhaustedHeadChanged(sid, removed.previousHead, removed.nextHead);
      return true;
    }
    const { id, key, current } = item;
    pendingQueueActions.add(key);
    try {
      const saved = reason === 'withdraw' ? serverQueuePrompt(sid, item) : undefined;
      const { aborted } = await getKimiWebApi().abortQueuedPrompt(sid, 'main', id);
      if (!current() || !aborted || transcriptHasPrompt?.(sid, id)) return false;
      discardQueuedPrompt(sid, id);
      if (saved) store.rememberWithdrawal(sid, id, saved);
      return true;
    } catch (error) {
      if (!current()) return false;
      if (isDaemonApiError(error) && error.code === PROMPT_NOT_FOUND_CODE) {
        if (queuedOnServer(sid, id)) discardQueuedPrompt(sid, id);
        return false;
      }
      pushOperationFailure('unqueue', error, { sessionId: sid });
      return false;
    } finally {
      pendingQueueActions.delete(key);
    }
  }

  const withdrawn = computed(() => {
    const sid = sessionsStore().activeSessionId;
    if (!sid) return [];
    return promptStore().withdrawnForSession(sid).map(({ id, prompt }) => {
      const display = prompt.replay?.clientMetadata?.['display_text'];
      const text = typeof display === 'string' && display ? display : prompt.editText || prompt.text;
      return {
        sessionId: sid,
        id,
        text: text || (prompt.skills ?? []).map((s) => `/${s.name} ${s.args ?? ''}`.trim()).join('\n'),
        attachmentCount: prompt.replay?.content.filter((part) => part.type !== 'text').length ?? prompt.attachments?.length ?? 0,
      };
    });
  });

  const restoring = reactive(new Set<string>());
  const restoreIds = new WeakMap<NonNullable<QueuedPrompt['replay']>, string>();

  function restorable(sid: string, id: string) {
    if (sessionsStore().activeSessionId !== sid || !sessionOf(sid) || worktreeBlocksSend(sid)) return;
    const store = promptStore();
    const row = store.withdrawnForSession(sid).find((candidate) => candidate.id === id);
    if (!row || transcriptHasPrompt?.(sid, id) || queuedOnServer(sid, id)) return;
    const local = store.queuedBySession[sid] ?? [];
    if (local.some((entry) => localQueueId(entry) === id)) return;
    if (row.prompt.kind === 'compact' && (store.hasQueuedCompact(sid) || isCompacting?.(sid) || store.pendingCompactionBySession[sid])) return;
    if (!local.length && !store.queueBySession[sid]?.length && !isMainTurnRunning?.(sid) && !isCompacting?.(sid)) return;
    return row;
  }

  function canRestoreWithdrawn(sid: string, id: string): boolean {
    return !restoring.has(sid) && restorable(sid, id) !== undefined;
  }

  async function restoreWithdrawn(sid: string, id: string): Promise<boolean> {
    const row = restorable(sid, id);
    if (!row || restoring.has(sid)) return false;
    const store = promptStore();
    const { prompt } = row;
    const previousId = prompt.replay && restoreIds.get(toRaw(prompt.replay));
    if (previousId && (queuedOnServer(sid, previousId) || transcriptHasPrompt?.(sid, previousId))) {
      store.clearWithdrawn(sid, id);
      return true;
    }
    const useLocalQueue = () =>
      row.local || !modernRuntime() || queueHeld(sid) || store.isCompactFlushHeld(sid) ||
      Boolean(store.queuedBySession[sid]?.length);
    restoring.add(sid);
    try {
      if (prompt.kind === 'compact') {
        store.enqueueCompactForSession(sid, prompt.instruction);
      } else if (useLocalQueue()) {
        store.enqueueForSession(sid, prompt, prompt.editText);
      } else {
        const outcome = await submitPromptInternal(sid, queuedPromptEnvelope(prompt), {
          delivery: 'queue',
          editText: prompt.editText,
          replay: prompt.replay,
          restoreCurrent: () => restorable(sid, id) === row && !useLocalQueue(),
        });
        if (outcome === 'rejected' || outcome === 'stopped') return false;
      }
      if (store.withdrawnForSession(sid).includes(row)) store.clearWithdrawn(sid, id);
      return true;
    } finally {
      restoring.delete(sid);
    }
  }

  function clearWithdrawn(sid: string): void {
    if (sessionsStore().activeSessionId === sid && !restoring.has(sid)) promptStore().clearWithdrawn(sid);
  }

  async function reorderQueue(
    from: number | string,
    to: number | string | undefined,
  ): Promise<void> {
    const sid = sessionsStore().activeSessionId;
    if (sid === undefined) return;
    if (typeof from === 'number' && typeof to === 'number') {
      const moved = promptStore().moveQueued(sid, from, to);
      if (moved === null) return;
      resumeAfterExhaustedHeadChanged(sid, moved.previousHead, moved.nextHead);
      return;
    }
    if (typeof from !== 'string' || typeof to === 'number' || from === to) return;
    const item = queueTarget(sid, from);
    const before = to === undefined ? undefined : queueTarget(sid, to);
    if (!item || (to !== undefined && before?.source !== item.source)) return;
    if (item.source === 'local') {
      const targetIndex = before?.source === 'local' ? before.index : (promptStore().queuedBySession[sid]?.length ?? 0);
      const localTo = item.index < targetIndex ? targetIndex - 1 : targetIndex;
      const moved = promptStore().moveQueued(sid, item.index, localTo);
      if (moved !== null) resumeAfterExhaustedHeadChanged(sid, moved.previousHead, moved.nextHead);
      return;
    }
    const finish = promptStore().beginQueueMove(sid, from, to);
    if (!finish) return;
    const { current } = item;
    const previous = reorderChainBySession.get(sid) ?? Promise.resolve();
    const move = (async (): Promise<void> => {
      await previous.catch((error) => {
        void error;
      });
      let accepted = false;
      try {
        if (!current() || queueTarget(sid, from)?.source !== 'server') return;
        if (to !== undefined && queueTarget(sid, to)?.source !== 'server') return;
        await getKimiWebApi().moveQueuedPrompt(sid, 'main', from, to);
        accepted = current();
      } catch (error) {
        if (current() && (!isDaemonApiError(error) || error.code !== PROMPT_NOT_FOUND_CODE)) {
          pushOperationFailure('reorderQueue', error, { sessionId: sid });
        }
      } finally {
        finish(accepted);
      }
    })();
    reorderChainBySession.set(sid, move);
    try {
      await move;
    } finally {
      if (reorderChainBySession.get(sid) === move) reorderChainBySession.delete(sid);
    }
  }

  return {
    createPromptEnvelope,
    createDraftSession,
    startSessionAndSendPrompt,
    startSessionAndActivateSkill,
    startSessionAndOpenSideChat,
    buildOptimisticUserMessage,
    submitPromptInternal,
    promptBacklog,
    wouldEnqueuePrompt,
    wouldSteerPrompt,
    sendPrompt,
    sendTowerPrompt,
    runSteerIntoTurn,
    resumeQueueIfIdle,
    steerPrompt,
    steerPromptDirect,
    steerPromptNow,
    steerQueued,
    steerQueuedNow,
    uploadImage,
    enqueue,
    flushQueueHead,
    resumeAfterCompaction,
    resumeAfterExhaustedHeadChanged,
    abortCurrentPrompt,
    cancelScheduledCompaction,
    continueSession,
    unqueue,
    withdrawn,
    canRestoreWithdrawn,
    restoreWithdrawn,
    clearWithdrawn,
    reorderQueue,
    syncWorktreeHold,
    runSessionWorktreeAction,
    activateSkill,
  };
}

export function usePromptPipeline(rawState: ExtendedState, deps: PromptPipelineDeps) {
  return buildPromptPipeline(rawState, deps, false);
}

export function createPromptPipeline(deps: PromptPipelineDeps) {
  return buildPromptPipeline(reactive({}) as ExtendedState, deps, true);
}

export type UsePromptPipeline = ReturnType<typeof createPromptPipeline>;
