import { stripAttachmentLinks, type ComposerDocumentSnapshot } from '@moonshot-ai/app-composer/model';
import { browserReferenceText, buildPromptContent, buildPromptMetadata } from '../lib/browserReferenceSubmission';
import { hasUnresolvedSessionReferences, resolveSessionReferences, withSessionReferences } from '../lib/sessionReferences';

import { computed, watch, type ComputedRef } from 'vue';
import { DaemonApiError, isSessionOccupiedError } from '@moonshot-ai/app-core/api';
import type { AddProviderInput, AppCatalogProvider, AppMessage, AppModel, AppProvider, AppProviderDetail, AppSession, DeleteProviderResult, FetchProviderModelsInput, FetchProviderModelsResult, ImportCatalogProviderInput, ImportCustomRegistryInput, KimiWebApi, ManagedQuotaResult, OAuthLoginStartResult, OAuthRegion, ProviderRefreshResult, QuotaResetCardActionOptions, QuotaResetCardEligibilityResult, QuotaResetCardsQuery, QuotaResetCardsResult, QuotaResetCardUseResult, ThinkingLevel, UpdateProviderInput } from '@moonshot-ai/app-core/api';
import { fetchProviderModels as fetchProviderModelsWithApi, logError, logWarn, providerDisplayName } from '@moonshot-ai/app-core/lib';
import { attachmentsToContent } from './attachmentsToContent';
import { newPromptId } from './promptId';
import {
  defaultThinkingLevelFor,
  levelDeclaredBy,
  markThinkingPending,
  thinkingLevelForModelSwitch,
  thinkingLevelFromConfig,
} from '@moonshot-ai/app-core/lib';
import type { ActivityState } from '@moonshot-ai/app-core/client/types';
import type { ExtendedState, PromptAttachment } from './types';
import type { ChatGateVerdict } from '../lib/chatGate';
import { hostsStore } from '../stores/hosts';
import { modelsStore } from '../stores/models';
import type { AuthCheckResult } from '../stores/auth';
import { promptStore } from '../stores/prompt';
import { sessionRuntimeStore } from '../stores/sessionRuntime';
import { createSendFailureNotifier } from './sendFailure';
import { retryWhileOccupied } from './sessionOccupancy';
import { submitWithNetworkRetry } from './submitRetry';
import { getDeviceApi, t } from './deps';

const PROFILE_PERSIST_FAILED = new Error('profile persist failed');

export interface PersistSessionProfilePatch {
  model?: string;
  permissionMode?: string;
  planMode?: boolean;
  specMode?: boolean;
  swarmMode?: boolean;
  helloWorldMode?: boolean | { enabled: boolean; trigger?: 'manual' | 'task'; task?: string };
  towerMode?: boolean;
  towerBase?: string;
  goalObjective?: string;
  goalControl?: 'pause' | 'resume' | 'cancel';
  thinking?: string;
}

export interface UseModelProviderStateDeps {
  api: KimiWebApi;
  pushOperationFailure: (
    operation: string,
    err: unknown,
    opts?: { title?: string; message?: string; sessionId?: string },
  ) => void;
  persistSessionProfile: (
    patch: PersistSessionProfilePatch,
    sessionId?: string,
    preserveDraftThinking?: boolean,
  ) => Promise<boolean>;
  whenSessionProfileSettled: (sid: string) => Promise<boolean>;
  savePlanModeToStorage: () => void;
  saveTowerModeToStorage: () => void;
  activity: ComputedRef<ActivityState>;
  updateSession: (id: string, update: (session: AppSession) => AppSession) => void;
  loadConfig: () => Promise<'committed' | 'superseded' | 'failed'>;
  checkAuth: () => Promise<AuthCheckResult>;
  mapSendAuthFailure?: (err: unknown, sid?: string) => Promise<ChatGateVerdict | null>;
}

export function useModelProviderState(
  rawState: ExtendedState,
  deps: UseModelProviderStateDeps,
) {
  const {
    api,
    pushOperationFailure,
    persistSessionProfile,
    whenSessionProfileSettled,
    savePlanModeToStorage,
    saveTowerModeToStorage,
    activity,
    updateSession,
    loadConfig,
    checkAuth,
    mapSendAuthFailure,
  } = deps;

  const pushSendFailure = createSendFailureNotifier({ pushOperationFailure, mapSendAuthFailure });

  const store = modelsStore();

  function modelById(modelId: string | null | undefined): AppModel | undefined {
    if (modelId === undefined || modelId === null || modelId.length === 0) return undefined;
    return (
      store.activeModels.find((m) => m.id === modelId) ??
      store.activeModels.find((m) => m.model === modelId)
    );
  }

  function canonicalModelId(modelId: string | null | undefined): string | undefined {
    return modelById(modelId)?.id ?? modelId ?? undefined;
  }

  function currentModelId(): string | undefined {
    const activeSession = rawState.activeSessionId
      ? rawState.sessions.find((s) => s.id === rawState.activeSessionId)
      : undefined;
    const rawModel =
      activeSession === undefined
        ? store.draftModel ?? store.activeDefaultModel
        : rawState.unavailableModelBySession?.[activeSession.id] !== undefined
          ? null
          : activeSession.model || store.activeDefaultModel;
    return canonicalModelId(rawModel);
  }

  function thinkingLevelForModelId(modelId: string | undefined): ThinkingLevel | undefined {
    if (modelId === undefined) return undefined;
    const model = modelById(modelId);
    return model === undefined ? undefined : defaultThinkingLevelFor(model);
  }

  function thinkingLevelForSession(
    sessionId: string | null | undefined,
    model: AppModel,
  ): ThinkingLevel {
    const sessionLevel =
      sessionId === null || sessionId === undefined
        ? undefined
        : rawState.thinkingBySession[sessionId];
    if (sessionLevel !== undefined) {
      return levelDeclaredBy(model, sessionLevel) ? sessionLevel : defaultThinkingLevelFor(model);
    }
    return thinkingLevelFromConfig(rawState.config?.thinking, model) ?? defaultThinkingLevelFor(model);
  }

  function thinkingLevelForSessionId(
    sessionId: string | null | undefined,
    modelId: string | undefined,
  ): ThinkingLevel | undefined {
    if (modelId === undefined) return undefined;
    const model = modelById(modelId);
    return model === undefined ? undefined : thinkingLevelForSession(sessionId, model);
  }

  function resolveThinkingForPrompt(
    sessionId: string | null | undefined,
    modelId: string | undefined,
  ): ThinkingLevel | undefined {
    if (
      sessionId !== null &&
      sessionId !== undefined &&
      rawState.thinkingBySession[sessionId] === undefined
    ) {
      return undefined;
    }
    return thinkingLevelForSessionId(sessionId, modelId) ?? rawState.thinking;
  }

  function applyThinkingLevel(level: ThinkingLevel | undefined): ThinkingLevel | undefined {
    rawState.thinking = level;
    const sid = rawState.activeSessionId;
    if (level !== undefined && sid !== null && sid !== undefined) {
      rawState.thinkingBySession = { ...rawState.thinkingBySession, [sid]: level };
      markThinkingPending(rawState, sid);
    } else if (sid === null || sid === undefined) {
      rawState.draftThinkingExplicit = level !== undefined;
    }
    return level;
  }

  function resolveActiveThinking(): void {
    const sid = rawState.activeSessionId;
    const model = modelById(currentModelId());
    if (sid === null || sid === undefined) {
      if (rawState.draftThinkingExplicit) {
        if (model === undefined) return;
        if (rawState.thinking !== undefined && levelDeclaredBy(model, rawState.thinking)) return;
        rawState.draftThinkingExplicit = false;
      }
    } else if (rawState.draftThinkingExplicit) {
      rawState.draftThinkingExplicit = false;
    }
    if (model === undefined) return;
    rawState.thinking = thinkingLevelForSession(sid, model);
  }

  watch(
    [
      () => rawState.activeSessionId,
      () => currentModelId(),
      () => {
        const sid = rawState.activeSessionId;
        return sid === null || sid === undefined ? undefined : rawState.thinkingBySession[sid];
      },
      () => rawState.config?.thinking,
    ],
    resolveActiveThinking,
  );

  watch(
    () => store.activeModels,
    () => {
      const sid = rawState.activeSessionId;
      if (sid !== null && sid !== undefined && rawState.thinkingBySession[sid] !== undefined) {
        resolveActiveThinking();
      }
    },
  );

  async function loadModels(onError?: (error: unknown) => void): Promise<boolean> {
    try {
      store.setModels(await api.listModels());
      resolveActiveThinking();
      return true;
    } catch (error) {
      onError?.(error);
      pushOperationFailure('loadModels', error);
      return false;
    }
  }

  async function loadProviders(): Promise<void> {
    try {
      store.setProviders(await api.listProviders());
    } catch (error) {
      pushOperationFailure('loadProviders', error);
    }
  }

  function writeSessionModel(
    sid: string,
    modelId: string,
    nextThinking: ThinkingLevel | undefined,
    preserveDraftThinking = false,
  ): Promise<boolean> {
    updateSession(sid, (s) => ({ ...s, model: modelId }));
    sessionRuntimeStore().markModelPending(sid);
    if (nextThinking !== undefined) {
      rawState.thinkingBySession = { ...rawState.thinkingBySession, [sid]: nextThinking };
      markThinkingPending(rawState, sid);
    }
    const persisted = preserveDraftThinking
      ? persistSessionProfile({ model: modelId, thinking: nextThinking }, sid, true)
      : persistSessionProfile({ model: modelId, thinking: nextThinking }, sid);
    void persisted.then((ok) => {
      if (!ok) return null;
      const nextUnavailable = { ...rawState.unavailableModelBySession };
      delete nextUnavailable[sid];
      rawState.unavailableModelBySession = nextUnavailable;
      return null;
    });
    return persisted;
  }

  function declaredThinkingForSwitch(
    model: AppModel | undefined,
    level: ThinkingLevel | undefined,
  ): ThinkingLevel | undefined {
    if (model === undefined || level === undefined) return level;
    if (levelDeclaredBy(model, level)) return level;
    const fallback = defaultThinkingLevelFor(model);
    return levelDeclaredBy(model, fallback) ? fallback : 'off';
  }

  function targetModelForSwitch(
    modelId: string,
    sessionId: string | null | undefined,
  ): AppModel | undefined {
    const target = modelById(modelId);
    if (target !== undefined) return target;
    pushOperationFailure('modelSwitch', new Error(`model "${modelId}" is not in the model list`), {
      ...(sessionId ? { sessionId } : {}),
      message: t('model.switchModelUnavailable', { model: modelId }),
    });
    return undefined;
  }

  async function setModel(modelId: string): Promise<boolean> {
    const sid = rawState.activeSessionId;
    const targetModel = targetModelForSwitch(modelId, sid);
    if (targetModel === undefined) return false;
    const targetModelId = targetModel.id;
    const previousModelId = currentModelId();
    const prevThinking = rawState.thinking;
    const isSwitch = previousModelId !== targetModelId;
    const nextThinking = declaredThinkingForSwitch(
      targetModel,
      thinkingLevelForModelSwitch(targetModel, prevThinking, isSwitch),
    );
    if (!sid) {
      store.setDraftModel(modelId);
      rawState.thinking = nextThinking;
      if (isSwitch) rawState.draftThinkingExplicit = targetModel !== undefined;
      store.noteRecentModel(targetModelId, previousModelId);
      return true;
    }
    if (nextThinking !== prevThinking) rawState.thinking = nextThinking;
    const switched = await writeSessionModel(sid, modelId, nextThinking === prevThinking ? undefined : nextThinking);
    if (switched) store.noteRecentModel(targetModelId, previousModelId);
    return switched;
  }

  async function setSessionModel(sessionId: string, modelId: string, thinking?: ThinkingLevel): Promise<boolean> {
    const sessionEntry = rawState.sessions.find((s) => s.id === sessionId);
    if (sessionEntry === undefined) return false;
    const targetModel = targetModelForSwitch(modelId, sessionId);
    if (targetModel === undefined) return false;
    const targetModelId = targetModel.id;
    const previousModelId = canonicalModelId(sessionEntry.model || store.activeDefaultModel);
    const prevThinking = rawState.thinkingBySession[sessionId];
    const isSwitch = previousModelId !== targetModelId;
    const nextThinking = declaredThinkingForSwitch(
      targetModel,
      thinking ?? thinkingLevelForModelSwitch(targetModel, prevThinking, isSwitch),
    );
    const switched = await writeSessionModel(
      sessionId,
      modelId,
      nextThinking === prevThinking ? undefined : nextThinking,
    );
    if (switched) store.noteRecentModel(targetModelId, previousModelId);
    return switched;
  }

  function normalizeDraftSessionModel(sessionId: string, modelId: string): Promise<boolean> {
    return writeSessionModel(sessionId, modelId, rawState.thinkingBySession[sessionId], true);
  }

  async function activateSkill(
    skillName: string,
    args?: string,
    attachments?: PromptAttachment[],
    sessionId?: string,
    opts?: { snapshot?: ComposerDocumentSnapshot; skillPath?: string },
  ): Promise<boolean> {
    const sid = sessionId ?? rawState.activeSessionId;
    if (!sid) return false;
    const guarded = activity.value === 'idle' && !promptStore().inFlightBySession[sid];
    if (guarded) promptStore().setInFlight(sid, true);
    if (args !== undefined && hasUnresolvedSessionReferences(args)) await resolveSessionReferences(args);
    const snapshot = opts?.snapshot === undefined ? undefined : structuredClone(opts.snapshot);
    const activationArgs = snapshot === undefined
      ? (args === undefined ? undefined : stripAttachmentLinks(args))
      : stripAttachmentLinks(browserReferenceText(args ?? '', snapshot)) || undefined;
    const tempId = `msg_skill_opt_${Date.now().toString(36)}`;
    const promptId = newPromptId();

    if (guarded) {
      const optimisticMsg: AppMessage = {
        id: tempId,
        sessionId: sid,
        role: 'user',
        content: [
          { type: 'text', text: `/${skillName}${args ? ` ${args}` : ''}` },
          ...attachmentsToContent(attachments),
        ],
        createdAt: new Date().toISOString(),
        metadata: {
          ...(snapshot === undefined ? {} : { 'kimiWeb.composerSnapshot': snapshot }),
          'kimiWeb.optimisticUserMessage': true,
          'kimiWeb.promptId': promptId,
          origin: {
            kind: 'skill_activation',
            trigger: 'user-slash',
            skillName,
            skillPath: opts?.skillPath,
            skillArgs: activationArgs,
          },
        },
      };
      promptStore().addOptimisticMessage(sid, optimisticMsg);
    }

    try {
      if (rawState.planArmedBySession[sid] ?? false) {
        const persisted = await persistSessionProfile({ planMode: true, towerMode: false }, sid);
        if (!persisted) throw PROFILE_PERSIST_FAILED;
        rawState.planArmedBySession = { ...rawState.planArmedBySession, [sid]: false };
        savePlanModeToStorage();
        rawState.planModeBySession = { ...rawState.planModeBySession, [sid]: true };
        rawState.towerModeBySession = { ...rawState.towerModeBySession, [sid]: false };
        saveTowerModeToStorage();
      }
      if (!(await whenSessionProfileSettled(sid))) throw PROFILE_PERSIST_FAILED;
      await retryWhileOccupied(sid, async () => {
        if (snapshot === undefined) {
          const parts = attachmentsToContent(attachments);
          await submitWithNetworkRetry(() => api.activateSkill(sid, skillName, activationArgs, parts, { skillPath: opts?.skillPath, promptId }));
        } else {
          const prompt = { text: '', attachments: attachments ?? [], snapshot };
          const parts = buildPromptContent(prompt);
          const metadata = buildPromptMetadata(prompt);
          await submitWithNetworkRetry(() => api.activateSkill(sid, skillName, activationArgs, parts, { metadata, skillPath: opts?.skillPath, promptId }));
        }
      });
      return true;
    } catch (error) {
      if (guarded) promptStore().removeOptimisticMessage(sid, tempId);
      if (error !== PROFILE_PERSIST_FAILED && !isSessionOccupiedError(error)) {
        pushSendFailure('activateSkill', error, sid);
      }
      return false;
    } finally {
      if (guarded) promptStore().setInFlight(sid, false);
    }
  }

  async function getProvider(id: string): Promise<AppProviderDetail> {
    return api.getProvider(id);
  }

  async function addProvider(input: AddProviderInput): Promise<string | null> {
    try {
      await api.addProvider(input);
      forgetRefreshFailures();
      await Promise.all([loadProviders(), loadModels(), loadConfig()]);
      await checkAuth();
      return null;
    } catch (error) {
      logError('[kimi-code] operation failed: addProvider', error);
      return error instanceof Error ? error.message : String(error);
    }
  }

  async function updateProvider(id: string, input: UpdateProviderInput): Promise<string | null> {
    try {
      await api.updateProvider(id, input);
      forgetRefreshFailures();
      await Promise.all([loadProviders(), loadModels(), loadConfig()]);
      await checkAuth();
      return null;
    } catch (error) {
      logError('[kimi-code] operation failed: updateProvider', error);
      return error instanceof Error ? error.message : String(error);
    }
  }

  async function deleteProvider(id: string): Promise<DeleteProviderResult | null> {
    try {
      const result = await api.deleteProvider(id);
      forgetRefreshFailures();
      await Promise.all([loadProviders(), loadModels(), loadConfig()]);
      await checkAuth();
      return result;
    } catch (error) {
      pushOperationFailure('deleteProvider', error);
      return null;
    }
  }

  const refreshFailureSignatures = new Map<string, string>();

  function forgetRefreshFailures(): void {
    refreshFailureSignatures.clear();
  }

  function notifyProviderRefreshFailures(
    operation: 'refreshProvider' | 'refreshAllProviders',
    result: ProviderRefreshResult,
    coveredProviderIds: readonly string[],
    hostId?: string,
  ): void {
    const keyFor = (providerId: string): string => `${hostId ?? ''}:${providerId}`;
    const failedByProvider = new Map(
      result.failed.map((failure) => [failure.provider, failure.reason]),
    );
    for (const id of coveredProviderIds) {
      if (!failedByProvider.has(id)) refreshFailureSignatures.delete(keyFor(id));
    }
    for (const [provider, reason] of failedByProvider) {
      const key = keyFor(provider);
      if (refreshFailureSignatures.get(key) === reason) continue;
      refreshFailureSignatures.set(key, reason);
      pushOperationFailure(operation, reason, {
        title: t('warnings.providerRefreshFailedTitle'),
        message: t('warnings.providerRefreshFailedMessage', {
          provider: providerDisplayName(provider, t, store.providers),
          reason,
        }),
      });
    }
  }

  function notifyRetiredDefault(
    operation: 'refreshProvider' | 'refreshAllProviders',
    result: ProviderRefreshResult,
  ): void {
    const retired = result.retiredDefault;
    if (retired === undefined) return;
    const toName = modelLabel(retired.to);
    pushOperationFailure(operation, retired.to, {
      title: t('warnings.modelMigrationRetiredTitle'),
      message: t('warnings.modelMigrationRetiredMessage', {
        from: retired.fromDisplayName,
        to: toName,
      }),
    });
  }

  function modelLabel(modelId: string): string {
    const match = store.activeModels.find(
      (model) =>
        model.id === modelId ||
        model.model === modelId ||
        `${model.provider}/${model.model}` === modelId,
    );
    return match?.displayName ?? match?.id ?? modelId;
  }

  async function refreshProvider(id: string): Promise<ProviderRefreshResult | null> {
    try {
      const result = await api.refreshProvider(id);
      notifyProviderRefreshFailures('refreshProvider', result, [id]);
      notifyRetiredDefault('refreshProvider', result);
      await Promise.all([loadProviders(), loadModels(), loadConfig()]);
      await checkAuth();
      return result;
    } catch (error) {
      pushOperationFailure('refreshProvider', error);
      return null;
    }
  }

  async function refreshAllProviders(): Promise<ProviderRefreshResult | null> {
    const hostId = store.activeHostId;
    if (hostId !== undefined) {
      if (hostsStore().hostFor(hostId)?.status !== 'ready') return null;
      try {
        const result = await getDeviceApi(hostId).refreshAllProviders();
        notifyProviderRefreshFailures(
          'refreshAllProviders',
          result,
          [
            ...result.changed.map((change) => change.providerId),
            ...result.unchanged,
            ...result.failed.map((failure) => failure.provider),
          ],
          hostId,
        );
        notifyRetiredDefault('refreshAllProviders', result);
        await Promise.all([modelsStore().loadHostCatalog(hostId), hostsStore().loadAccount(hostId)]);
        return result;
      } catch (error) {
        pushOperationFailure('refreshAllProviders', error);
        return null;
      }
    }
    try {
      const result = await api.refreshAllProviders();
      notifyProviderRefreshFailures('refreshAllProviders', result, [
        ...result.changed.map((change) => change.providerId),
        ...result.unchanged,
        ...result.failed.map((failure) => failure.provider),
      ]);
      notifyRetiredDefault('refreshAllProviders', result);
      await Promise.all([loadProviders(), loadModels(), loadConfig()]);
      await checkAuth();
      return result;
    } catch (error) {
      pushOperationFailure('refreshAllProviders', error);
      return null;
    }
  }

  async function refreshOAuthProviderModels(): Promise<{
    ok: boolean;
    failed: ProviderRefreshResult['failed'];
    changed: ProviderRefreshResult['changed'];
  }> {
    try {
      const result = await api.refreshOAuthProviderModels();
      if (result.failed.length > 0) {
        return { ok: false, failed: result.failed, changed: result.changed };
      }
      const catalogOk = await loadModels();
      const configOk = (await loadConfig()) !== 'failed';
      const authResult = await checkAuth();
      return {
        ok: catalogOk && configOk && authResult === 'proceed',
        failed: result.failed,
        changed: result.changed,
      };
    } catch {
      return { ok: false, failed: [], changed: [] };
    }
  }

  async function loadCatalogProviders(): Promise<
    | { kind: 'ok'; items: AppCatalogProvider[] }
    | { kind: 'unsupported' }
    | { kind: 'error' }
  > {
    try {
      const items = await api.listCatalogProviders();
      return { kind: 'ok', items };
    } catch (error) {
      if (error instanceof DaemonApiError && error.code === undefined) {
        return { kind: 'unsupported' };
      }
      logError('[kimi-code] operation failed: loadCatalogProviders', error);
      return { kind: 'error' };
    }
  }

  async function importCatalogProvider(
    input: ImportCatalogProviderInput,
  ): Promise<string | null> {
    try {
      await api.importCatalogProvider(input);
      forgetRefreshFailures();
      await Promise.all([loadProviders(), loadModels(), loadConfig()]);
      await checkAuth();
      return null;
    } catch (error) {
      logError('[kimi-code] operation failed: importCatalogProvider', error);
      return error instanceof Error ? error.message : String(error);
    }
  }

  async function fetchProviderModels(
    input: FetchProviderModelsInput,
  ): Promise<FetchProviderModelsResult> {
    return fetchProviderModelsWithApi({ ...input, api });
  }

  async function importCustomRegistry(
    input: ImportCustomRegistryInput,
  ): Promise<{ providers: AppProvider[]; modelsImported: number } | string> {
    try {
      const result = await api.importCustomRegistry(input);
      forgetRefreshFailures();
      await Promise.all([loadProviders(), loadModels(), loadConfig()]);
      await checkAuth();
      return result;
    } catch (error) {
      logError('[kimi-code] operation failed: importCustomRegistry', error);
      return error instanceof Error ? error.message : String(error);
    }
  }

  async function startOAuthLogin(region?: OAuthRegion): Promise<OAuthLoginStartResult | { error: string }> {
    try {
      return await api.startOAuthLogin(region);
    } catch (error) {
      return { error: error instanceof Error ? error.message : String(error) };
    }
  }

  async function getOAuthRegion(): Promise<OAuthRegion | null> {
    return api.getOAuthRegion();
  }

  async function pollOAuthLogin(): Promise<{
    flowId: string;
    status: 'pending' | 'authenticated' | 'denied' | 'expired' | 'cancelled';
    resolvedAt?: string;
    errorMessage?: string;
  } | null> {
    try {
      return await api.pollOAuthLogin();
    } catch (error) {
      logWarn('[kimi-code] pollOAuthLogin failed', error);
      return null;
    }
  }

  async function cancelOAuthLogin(): Promise<void> {
    try {
      await api.cancelOAuthLogin();
    } catch {}
  }

  async function getUsage(): Promise<ManagedQuotaResult> {
    try {
      return await api.getUsage();
    } catch (error) {
      return { kind: 'error', message: error instanceof Error ? error.message : String(error) };
    }
  }

  async function listQuotaResetCards(query?: QuotaResetCardsQuery): Promise<QuotaResetCardsResult> {
    try {
      return await api.listQuotaResetCards(query);
    } catch (err) {
      return { kind: 'error', message: err instanceof Error ? err.message : String(err) };
    }
  }

  async function getQuotaResetCardEligibility(
    cardId: string,
    options?: QuotaResetCardActionOptions,
  ): Promise<QuotaResetCardEligibilityResult> {
    try {
      return await api.getQuotaResetCardEligibility(cardId, options);
    } catch (err) {
      return { kind: 'error', message: err instanceof Error ? err.message : String(err) };
    }
  }

  async function useQuotaResetCard(
    cardId: string,
    options?: QuotaResetCardActionOptions,
  ): Promise<QuotaResetCardUseResult> {
    try {
      return await api.useQuotaResetCard(cardId, options);
    } catch (err) {
      return { kind: 'error', message: err instanceof Error ? err.message : String(err) };
    }
  }

  function setThinking(level: ThinkingLevel): void {
    const next = applyThinkingLevel(level);
    void persistSessionProfile({ thinking: next });
  }

  return {
    models: computed(() => store.activeModels),
    recentModelIds: computed(() => store.recentModelIds),
    providers: computed(() => store.providers),
    draftModel: computed(() => store.draftModel),
    skillsBySession: computed(() => store.skillsBySession),
    skillsByWorkspace: computed(() => store.skillsByWorkspace),
    skillsFetchedBySession: computed(() => store.skillsFetchedBySession),
    skillsFetchedByWorkspace: computed(() => store.skillsFetchedByWorkspace),
    loadSkillsForSession: store.loadSkillsForSession,
    loadSkillsForWorkspace: store.loadSkillsForWorkspace,
    invalidateSkillsForSession: store.invalidateSkillsForSession,
    invalidateSkillsForWorkspace: store.invalidateSkillsForWorkspace,
    loadModels,
    loadProviders,
    setModel,
    setSessionModel,
    normalizeDraftSessionModel,
    thinkingLevelForModelId,
    thinkingLevelForSessionId,
    resolveThinkingForPrompt,
    activateSkill,
    addProvider,
    updateProvider,
    deleteProvider,
    getProvider,
    loadCatalogProviders,
    importCatalogProvider,
    importCustomRegistry,
    fetchProviderModels,
    refreshProvider,
    refreshAllProviders,
    refreshOAuthProviderModels,
    startOAuthLogin,
    pollOAuthLogin,
    cancelOAuthLogin,
    getOAuthRegion,
    getUsage,
    listQuotaResetCards,
    getQuotaResetCardEligibility,
    useQuotaResetCard,
    setThinking,
  };
}

export type UseModelProviderState = ReturnType<typeof useModelProviderState>;
