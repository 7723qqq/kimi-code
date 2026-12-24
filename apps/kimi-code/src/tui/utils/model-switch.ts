import {
  effectiveModelAlias,
  type KimiConfig,
  type ModelAlias,
  type ThinkingEffort,
} from '@moonshot-ai/kimi-code-sdk/lite';

import { t } from '#/i18n';

import type { SlashCommandHost } from '../commands/dispatch';
import { defaultThinkingEffortFor, modelDisplayName } from '../components/dialogs/model-selector';
import type { AppState, ModelSwitchPersistence } from '../types';
import { formatErrorMessage } from './event-payload';
import {
  baseEffortOf,
  effortLabel,
  isProEffort,
  proEffortOf,
  supportsProEffort,
} from './thinking-label';
import {
  persistentFromConfig,
  thinkingEffortFromConfig,
  thinkingEffortToConfig,
} from './thinking-config';

/** True once the conversation has at least one user message: a switch from
 * then on resends the accumulated context, losing the cache. Shell-command
 * echoes are also 'user' transcript entries but carry an empty `bullet`, so
 * they're excluded. */
export const MODEL_SWITCH_CACHE_WARNING = t('tui.messages.configModelCachedWarning');

export function hasConversationHistory(host: SlashCommandHost): boolean {
  return host.state.transcriptEntries.some((entry) => entry.kind === 'user' && entry.bullet !== '');
}

export function effectiveModelForHost(host: SlashCommandHost, model: ModelAlias): ModelAlias {
  const providerType = host.state.appState.availableProviders[model.provider]?.type;
  // Flat models (no named provider, e.g. inline base_url served by a v2
  // backend) have no provider entry to look up; their own protocol declaration
  // plays the provider-identity role, mirroring the resolver.
  return effectiveModelAlias(model, providerType ?? model.protocol);
}

/**
 * The model and thinking effort `config` gives the first lazily created
 * session when it binds `alias`, for the session-less footer and the create
 * call alike.
 */
export function lazyModelSelection(
  config: KimiConfig,
  alias: string | undefined,
): Partial<AppState> {
  // A default that disappeared from config (edited externally) clears the
  // previously hydrated value instead of passing a stale explicit model to the
  // first lazy-created session.
  const patch: Partial<AppState> =
    alias === undefined ? { model: '', maxContextTokens: 0 } : { model: alias };
  const raw = alias === undefined ? undefined : config.models?.[alias];
  if (raw?.maxContextSize !== undefined) {
    patch.maxContextTokens = raw.maxContextSize;
  }
  const effort = thinkingEffortFromConfig(config.thinking);
  patch.persistent = persistentFromConfig(config.thinking);
  if (effort !== undefined) {
    patch.thinkingEffort = effort;
  } else if (raw !== undefined) {
    // No concrete effort configured: mirror the engine, which resolves the
    // model's default effort at createSession time.
    const providerType = config.providers?.[raw.provider]?.type;
    patch.thinkingEffort = defaultThinkingEffortFor(
      effectiveModelAlias(raw, providerType ?? raw.protocol),
    );
  }
  return patch;
}

export type { ModelSwitchPersistence } from '../types';

export function hasUnavailableSessionModel(
  host: Pick<SlashCommandHost, 'session' | 'state' | 'showError'>,
): boolean {
  if (host.session === undefined) return false;
  const { model, availableModels } = host.state.appState;
  if (model.trim().length === 0 || availableModels[model] !== undefined) return false;
  host.showError(
    `Model "${model}" is not configured in config.toml. Use /model to select an available model.`,
  );
  return true;
}

function currentTurnSentRequest(host: SlashCommandHost): boolean {
  const { turnId, step } = host.streamingUI.getTurnContext();
  return turnId !== undefined && step > 0;
}

export async function performModelSwitch(
  host: SlashCommandHost,
  alias: string,
  effort: ThinkingEffort,
  persist: ModelSwitchPersistence,
  options?: { readonly appliesNextTurn?: boolean },
): Promise<boolean> {
  let session = host.session;
  if (session === undefined) {
    // A first prompt may still be inside lazy creation: wait it out so the
    // switch lands on the new session instead of being overwritten by its
    // assembly.
    await host.waitForSessionAssembly();
    session = host.session;
  }
  const phase = host.state.appState.streamingPhase;
  const appliesNextTurn =
    options?.appliesNextTurn ??
    (host.state.appState.isCompacting ||
      phase === 'shell' ||
      (phase !== 'idle' && currentTurnSentRequest(host)));

  const prevModel = host.state.appState.model;
  const prevEffort = host.state.appState.thinkingEffort;
  const prevPersistent = host.state.appState.persistent ?? false;
  const persistent = isProEffort(effort);
  const baseEffort = baseEffortOf(effort) as ThinkingEffort;
  const modelChanged = alias !== prevModel;
  const effortChanged = baseEffort !== prevEffort;
  const persistentChanged = persistent !== prevPersistent;
  const runtimeChanged = modelChanged || effortChanged || persistentChanged;
  let effectiveAlias = alias;
  let effectiveEffort = baseEffort;
  let effectivePersistent = persistent;

  try {
    if (session === undefined && runtimeChanged) {
      await host.authFlow.activateModelAfterLogin(alias, baseEffort, persistent);
    } else if (session !== undefined) {
      if (alias !== prevModel) {
        await session.setModel(alias);
      }
      if (effortChanged) {
        await session.setThinking(baseEffort);
      }
      if (persistentChanged) {
        await session.setPersistent(persistent);
      }
      const status = await session.getStatus();
      effectiveAlias = status.model ?? alias;
      effectiveEffort = status.thinkingEffort;
      effectivePersistent = status.persistent ?? persistent;
    }
  } catch (error) {
    const msg = formatErrorMessage(error);
    host.showError(t('tui.statusMessages.switchModelFailed', { msg }));
    return false;
  }

  if (session === undefined) {
    effectiveAlias = host.state.appState.model;
    effectiveEffort = host.state.appState.thinkingEffort;
    effectivePersistent = host.state.appState.persistent ?? false;
  }
  const effectiveModelChanged = effectiveAlias !== prevModel;
  const effectiveEffortChanged =
    effectiveEffort !== prevEffort || effectivePersistent !== prevPersistent;
  const displayName = modelDisplayName(
    effectiveAlias,
    host.state.appState.availableModels[effectiveAlias],
  );
  host.setAppState({
    model: effectiveAlias,
    thinkingEffort: effectiveEffort,
    persistent: effectivePersistent,
  });
  if (session === undefined && runtimeChanged) {
    if (effectiveModelChanged) {
      host.track('model_switch', { model: effectiveAlias });
    }
    if (effectiveEffortChanged) {
      host.track('thinking_toggle', {
        enabled: effectiveEffort !== 'off',
        effort: effectiveEffort,
        from: prevEffort,
      });
    }
  }

  const saveDefault = persist !== 'session';
  let persisted = false;
  if (saveDefault) {
    try {
      persisted = await persistModelSelection(
        host,
        effectiveAlias,
        effectiveEffort,
        effectivePersistent,
      );
    } catch (error) {
      const msg = formatErrorMessage(error);
      host.showError(t('tui.messages.configModelSwitchedSaveFailed', { name: displayName, msg }));
      return false;
    }
  }

  const effortText =
    effectivePersistent && supportsProEffort(effectiveEffort)
      ? effortLabel(proEffortOf(effectiveEffort))
      : effectiveEffort;
  let status: string;
  if (effectiveModelChanged) {
    status = saveDefault
      ? t('tui.messages.configModelSwitched', { name: displayName, effort: effortText })
      : t('tui.messages.configModelSwitchedSession', {
          name: displayName,
          effort: effortText,
        });
  } else if (effectiveEffortChanged) {
    status = saveDefault
      ? t('tui.messages.configThinkingSet', { effort: effortText })
      : t('tui.messages.configThinkingSetSession', { effort: effortText });
  } else if (saveDefault && persisted) {
    status = t('tui.messages.configModelSavedDefault', {
      name: displayName,
      effort: effortText,
    });
  } else {
    status = t('tui.messages.configModelAlreadyUsing', {
      name: displayName,
      effort: effortText,
    });
  }
  if (appliesNextTurn && (effectiveModelChanged || effectiveEffortChanged)) {
    status += ` ${t('tui.messages.configModelSwitchNextTurn')}`;
  }
  host.showStatus(status, 'success');
  return true;
}

async function persistModelSelection(
  host: SlashCommandHost,
  alias: string,
  effort: ThinkingEffort,
  persistent: boolean,
): Promise<boolean> {
  const config = await host.harness.getConfig({ reload: true });
  const model = host.state.appState.availableModels[alias];
  const thinking = {
    ...thinkingEffortToConfig(
      effort,
      model === undefined ? undefined : effectiveModelForHost(host, model),
    ),
    ...(persistent || config.thinking?.persistent === true ? { persistent } : {}),
  };

  if (
    config.defaultModel === alias &&
    config.thinking?.enabled === thinking.enabled &&
    (thinking.effort === undefined || config.thinking?.effort === thinking.effort) &&
    (config.thinking?.persistent ?? false) === (thinking.persistent ?? false)
  ) {
    return false;
  }
  await host.harness.setConfig({
    defaultModel: alias,
    thinking,
  });
  return true;
}
