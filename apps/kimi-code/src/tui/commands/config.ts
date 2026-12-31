import {
  ErrorCodes,
  isKimiError,
  type ExperimentalFeatureState,
  type KimiConfig,
  type ModelAlias,
  type PermissionMode,
  type Session,
  type ThinkingEffort,
} from '@moonshot-ai/kimi-code-sdk/lite';
import { resolveProviderWireCapabilities } from '@moonshot-ai/agent-core-v2';
import { isKittyProtocolActive, isViewportTUI, TuiDomScreen } from '@moonshot-ai/pi-tui';

import { DEFAULT_OAUTH_PROVIDER_NAME } from '#/constant/app';
import type { Locale } from '#/i18n';
import { getLocale, setLocale, t } from '#/i18n';
import type { ThemeName } from '#/tui/theme';
import { currentTheme, isBuiltInTheme, loadCustomThemeMerged } from '#/tui/theme';
import {
  matchModelSwitchRule,
  MODEL_SWITCH_CONFIRM_CONFIG_NAME,
  needsModelSwitchConfirmConfigRefresh,
  peekModelSwitchConfirmConfig,
  resolveModelSwitchHint,
  resolveModelSwitchWarning,
  type ModelSwitchAction,
  type ModelSwitchRule,
} from '#/utils/model-switch-confirm-config';
import {
  EFFORT_SWITCH_CONFIG_NAME,
  matchEffortSwitchRule,
  needsEffortSwitchConfigRefresh,
  peekEffortSwitchConfig,
  refreshEffortSwitchConfig,
  type EffortSwitchRule,
} from '#/utils/effort-switch-config';
import {
  refreshClientConfigs,
  type SwitchConfirmConfigName,
} from '#/utils/switch-confirm-configs';

import { formatTokenCount } from '../../utils/usage/usage-format';
import { ApiKeyInputDialogComponent } from '../components/dialogs/api-key-input-dialog';
import { ChoicePickerComponent } from '../components/dialogs/choice-picker';
import { EdgeGuardDirectoryComponent } from '../components/dialogs/edge-guard-selector';
import { EditorSelectorComponent } from '../components/dialogs/editor-selector';
import { EffortSelectorComponent } from '../components/dialogs/effort-selector';
import {
  ExperimentsSelectorComponent,
  type ExperimentalFeatureDraftChange,
} from '../components/dialogs/experiments-selector';
import { FollowUpBehaviorSelectorComponent } from '../components/dialogs/follow-up-behavior-selector';
import { LocaleSelectorComponent } from '../components/dialogs/locale-selector';
import { MermaidPreferenceSelectorComponent } from '../components/dialogs/mermaid-preference-selector';
import { ToolResultMarkdownPreferenceSelectorComponent } from '../components/dialogs/tool-result-markdown-preference-selector';
import { ModelPickerDialog } from '../components/dialogs/model-picker-dialog';
import { modelDisplayName, segmentsFor } from '../components/dialogs/model-selector';
import { ModelSwitchConfirmDialogComponent } from '../components/dialogs/model-switch-confirm-dialog';
import { PermissionSelectorComponent } from '../components/dialogs/permission-selector';
import {
  COMPLETION_GUARD_MODES,
  CompletionGuardSettingsComponent,
  type CompletionGuardModeChoice,
  type CompletionGuardSettings,
} from '../components/dialogs/completion-guard-settings';
import {
  PromptOptimizerSettingsComponent,
  type PromptOptimizerSettings,
} from '../components/dialogs/prompt-optimizer-settings';
import {
  CopyOnSelectSelectorComponent,
  formatWheelScrollSpeedLabel,
  ScrollSpeedSelectorComponent,
  SettingsSelectorComponent,
  ThinkingDisplaySelectorComponent,
  ToolCallDensitySelectorComponent,
  type SettingsSelection,
} from '../components/dialogs/settings-selector';
import { SurveyPreferenceSelectorComponent } from '../components/dialogs/survey-preference-selector';
import { TabbedModelSelectorComponent } from '../components/dialogs/tabbed-model-selector';
import { ThemeSelectorComponent } from '../components/dialogs/theme-selector';
import {
  DiffStyleSelectorComponent,
  ThemeSettingsComponent,
  diffStyleOptionLabel,
} from '../components/dialogs/theme-settings';
import { TuiModeSelectorComponent } from '../components/dialogs/tui-mode-selector';
import { UpdatePreferenceSelectorComponent } from '../components/dialogs/update-preference-selector';
import {
  DEFAULT_MARKDOWN_CONFIG,
  DEFAULT_TUI_CONFIG,
  resolveFollowUpBehavior,
  resolveTuiMode,
  resolveWheelScrollLines,
  saveTuiConfig,
  type DiffStyle,
  type FollowUpBehavior,
  type MarkdownConfig,
  type TranscriptConfig,
  type TuiConfig,
  type TuiMode,
  type TuiModeResolution,
  type WheelScrollLines,
} from '../config';
import {
  getNoActiveSessionMessage,
  getTuiModeSwitchBlockedNotice,
  MAIN_AGENT_ID,
} from '../constant/kimi-tui';
import { DOCK_MODEL_SELECTOR_ROWS, DOCK_PREVIEW_ROWS } from '../constant/rendering';
import type { TuiModeSwitchResult } from '../tui-renderer';
import type { QueuedModelSwitch } from '../types';
import { formatErrorMessage } from '../utils/event-payload';
import {
  setMarkdownMermaidMode,
  setToolResultMarkdownMode,
  type MermaidRenderMode,
  type ToolResultMarkdownMode,
} from '../utils/markdown-options';
import {
  MODEL_SWITCH_CACHE_WARNING,
  effectiveModelForHost,
  hasConversationHistory,
  performModelSwitch,
  type ModelSwitchPersistence,
} from '../utils/model-switch';
import { currentEffortId } from '../utils/thinking-label';
import { permissionModeDescription, permissionModeDisplayName } from '../utils/permission-mode';
import { isSessionOccupiedError } from '../utils/session-lock-errors';
import type { SlashCommandHost } from './dispatch';
import { setExperimentalFeatures } from './experimental-flags';
import { showUsage } from './info';
import { promptApiKey } from './prompts';

/**
 * The picker warning shown when switching would resend context. With a
 * measured cache baseline it names the actual token count at risk; without
 * one (fresh session, post-compaction, missing usage) it falls back to the
 * static per-switch wording.
 */
function cachedSwitchWarning(host: SlashCommandHost, fallback: string): string {
  const lossTokens = host.estimateSwitchLossTokens?.();
  if (lossTokens === undefined) return fallback;
  return t('tui.messages.configSwitchCachedWarningTokens', {
    tokens: formatTokenCount(lossTokens),
  });
}

// ---------------------------------------------------------------------------
// Plan / Config commands
// ---------------------------------------------------------------------------

const MODEL_PICKER_REFRESH_TIMEOUT_MS = 2_000;

const MODEL_SWITCH_COMPACT_TIMEOUT_MS = 10 * 60 * 1000;

export function currentTuiConfig(host: Pick<SlashCommandHost, 'state'>): TuiConfig {
  return {
    theme: host.state.appState.theme,
    ...(host.state.appState.diffStyle === undefined
      ? {}
      : { diffStyle: host.state.appState.diffStyle }),
    locale: host.state.appState.locale as Locale,
    tuiMode: host.state.appState.tuiMode,
    editorCommand: host.state.appState.editorCommand,
    disablePasteBurst:
      host.state.appState.disablePasteBurst ?? DEFAULT_TUI_CONFIG.disablePasteBurst,
    copyOnSelect: host.state.appState.copyOnSelect ?? DEFAULT_TUI_CONFIG.copyOnSelect,
    wheelScrollLines: host.state.appState.wheelScrollLines,
    renderLatex: host.state.appState.renderLatex ?? DEFAULT_TUI_CONFIG.renderLatex ?? true,
    cacheExpiryHint: host.state.appState.cacheExpiryHint ?? DEFAULT_TUI_CONFIG.cacheExpiryHint,
    autoSessionTitle: host.state.appState.autoSessionTitle ?? DEFAULT_TUI_CONFIG.autoSessionTitle,
    followUpBehavior: host.state.appState.followUpBehavior,
    notifications: host.state.appState.notifications,
    upgrade: host.state.appState.upgrade,
    statusLine: host.state.appState.statusLine ?? DEFAULT_TUI_CONFIG.statusLine,
    markdown: host.state.appState.markdown ?? DEFAULT_MARKDOWN_CONFIG,
    transcript: host.state.appState.transcript,
  };
}

/** Pushes the current transcript grouping preferences onto the mounted transcript. */
export function applyTranscriptPresentation(host: Pick<SlashCommandHost, 'state'>): void {
  host.state.transcriptContainer.setPresentationOptions({
    ...host.state.appState.transcript,
    fullscreen: host.state.ui.mode === 'fullscreen',
  });
}

export async function handlePlanCommand(host: SlashCommandHost, args: string): Promise<void> {
  const session = host.session;
  if (session === undefined) {
    host.showError(getNoActiveSessionMessage());
    return;
  }

  const subcmd = args.trim().toLowerCase();
  if (subcmd === 'clear') {
    await session.clearPlan();
    host.showNotice(t('tui.statusMessages.planCleared'));
    return;
  }

  let enabled: boolean;
  if (subcmd.length === 0) enabled = !host.state.appState.planMode;
  else if (subcmd === 'on') enabled = true;
  else if (subcmd === 'off') enabled = false;
  else {
    host.showError(t('tui.messages.configUnknownPlanSubcommand', { subcmd }));
    return;
  }

  // The session may already be in the requested mode (e.g. it was created
  // with config.defaultPlanMode applied), and re-entering plan mode throws.
  if (host.state.appState.planMode === enabled) {
    host.showNotice(
      t(enabled ? 'tui.statusMessages.planModeAlreadyOn' : 'tui.statusMessages.planModeAlreadyOff'),
    );
    return;
  }

  await applyPlanMode(host, session, enabled);
}

async function applyPlanMode(
  host: SlashCommandHost,
  session: Session,
  enabled: boolean,
): Promise<void> {
  try {
    await session.setPlanMode(enabled);
    host.setAppState(enabled ? { planMode: true, towerMode: false } : { planMode: false });
    if (enabled) {
      const plan = await session.getPlan().catch(() => null);
      host.showNotice(
        t('tui.statusMessages.planModeOn'),
        plan?.path !== undefined && plan?.path !== null
          ? t('tui.messages.configPlanPath', { path: plan.path })
          : undefined,
      );
      return;
    }
    host.showNotice(t('tui.statusMessages.planModeOff'));
  } catch (error) {
    const msg = formatErrorMessage(error);
    host.showError(t('tui.statusMessages.failedToSetPlanMode', { msg }));
  }
}

export async function handleSpecCommand(host: SlashCommandHost, args: string): Promise<void> {
  const session = host.session;
  if (session === undefined) {
    host.showError(getNoActiveSessionMessage());
    return;
  }

  const subcmd = args.trim().toLowerCase();
  if (subcmd !== '' && subcmd !== 'on' && subcmd !== 'off' && subcmd !== 'resume') {
    host.showError(t('tui.messages.configUnknownSpecSubcommand', { subcmd }));
    return;
  }

  if (subcmd === 'resume') {
    try {
      await session.resumeSpec();
      host.setAppState({ specMode: true });
      host.showNotice(t('tui.statusMessages.specResumed'));
    } catch (error) {
      host.showError(
        t('tui.statusMessages.failedToResumeSpecMode', { msg: formatErrorMessage(error) }),
      );
    }
    return;
  }

  if (subcmd === 'off' && !host.state.appState.specMode) {
    try {
      await session.discardSpec();
      host.showNotice(t('tui.statusMessages.specModeOff'));
    } catch (error) {
      host.showError(
        t('tui.statusMessages.failedToSetSpecMode', { msg: formatErrorMessage(error) }),
      );
    }
    return;
  }

  const enabled = subcmd === '' ? !host.state.appState.specMode : subcmd === 'on';
  if (host.state.appState.specMode === enabled) {
    host.showNotice(
      t(enabled ? 'tui.statusMessages.specModeAlreadyOn' : 'tui.statusMessages.specModeAlreadyOff'),
    );
    return;
  }

  try {
    await session.setSpecMode(enabled);
    // The engine may refuse the switch (a conflicting mode it cannot leave, a
    // spec directory it cannot create), so confirm the mode actually took
    // before claiming success — the same check `/tower` performs. The read
    // must not *gate* the state write: a failed read is not evidence of
    // success, and reconciling to a value we could not read would strand the
    // UI on a mode the engine may already have left.
    const status = await session.getStatus().catch(() => null);
    // Only a *reported* disagreement is evidence the engine refused. A missing
    // field means this view does not carry the flag, not that the mode is off.
    const reported = status?.specMode;
    if (reported !== undefined && reported !== enabled) {
      host.setAppState({ specMode: reported });
      host.showError(
        enabled
          ? t('tui.statusMessages.failedToSetSpecMode', {
              msg: t('tui.statusMessages.specModeDidNotEnter'),
            })
          : t('tui.statusMessages.failedToSetSpecMode', {
              msg: t('tui.statusMessages.specModeDidNotLeave'),
            }),
      );
      return;
    }
    host.setAppState({ specMode: enabled });
    if (!enabled) {
      host.showNotice(t('tui.statusMessages.specModeOff'));
      return;
    }
    const spec = await session.getSpec().catch(() => null);
    host.showNotice(
      t('tui.statusMessages.specModeOn'),
      spec?.dir !== undefined ? t('tui.messages.configSpecPath', { path: spec.dir }) : undefined,
    );
  } catch (error) {
    const msg = formatErrorMessage(error);
    host.showError(t('tui.statusMessages.failedToSetSpecMode', { msg }));
  }
}

export async function handleCompactCommand(host: SlashCommandHost, args: string): Promise<void> {
  const session = host.session;
  if (session === undefined) {
    host.showError(getNoActiveSessionMessage());
    return;
  }
  const customInstruction = args.trim() || undefined;
  try {
    await session.compact({ instruction: customInstruction });
  } catch (error) {
    if (!isSessionOccupiedError(error)) throw error;
    host.showError(formatErrorMessage(error));
  }
}

export async function handleEditorCommand(host: SlashCommandHost, args: string): Promise<void> {
  const command = args.trim();
  if (command.length === 0) {
    showEditorPicker(host);
    return;
  }
  await applyEditorChoice(host, command);
}

export async function handleThemeCommand(host: SlashCommandHost, args: string): Promise<void> {
  const theme = args.trim();
  if (theme.length === 0) {
    showThemeSettings(host);
    return;
  }
  if (!isBuiltInTheme(theme)) {
    const custom = await loadCustomThemeMerged(theme);
    if (custom === null) {
      host.showError(t('tui.statusMessages.unknownTheme', { theme }));
      return;
    }
  }
  await applyThemeChoice(host, theme);
}

function effortDescriptions(): Record<string, string> | undefined {
  const config = peekEffortSwitchConfig();
  if (config?.descriptions?.enable !== true) return undefined;
  const descriptions: Record<string, string> = {};
  for (const [effort, localized] of Object.entries(config.descriptions.items ?? {})) {
    if (localized.en !== undefined) descriptions[effort] = localized.en;
  }
  return Object.keys(descriptions).length === 0 ? undefined : descriptions;
}

export async function handleModelCommand(host: SlashCommandHost, args: string): Promise<void> {
  const alias = args.trim();
  await refreshModelsForPicker(host);
  if (alias.length === 0) {
    await showModelPicker(host);
    return;
  }
  if (host.state.appState.availableModels[alias] === undefined) {
    host.showError(t('tui.messages.configUnknownModelAlias', { alias }));
    return;
  }
  await showModelPicker(host, alias);
}

const SECONDARY_MODEL_FOLLOW_ARGS = new Set(['follow', 'reset', 'clear', 'off']);

type SecondaryModelSaveTelemetryHost = {
  track?: (event: string, props?: Record<string, unknown>) => void;
};

function trackSecondaryModelSaved(
  host: SecondaryModelSaveTelemetryHost,
  props: {
    readonly follow_main: boolean;
    readonly models: string;
    readonly candidate_count: number;
    readonly described_model_count: number;
    readonly has_rule: boolean;
    readonly mode: 'follow' | 'single';
  },
  error?: unknown,
): void {
  host.track?.('secondary_model_config_saved', {
    ...props,
    providers: '',
    outcome: error === undefined ? 'ok' : 'error',
    ...(error !== undefined && isKimiError(error) ? { error_code: error.code } : {}),
  });
}

function currentSecondarySelection(secondary: KimiConfig['secondaryModel']): {
  isPool: boolean;
  alias: string;
} {
  const aliases = Object.keys(secondary?.models ?? {});
  const isPool =
    (secondary?.providers?.length ?? 0) > 0 ||
    aliases.length > 1 ||
    (secondary?.followMain === true && aliases.length > 0);
  return { isPool, alias: isPool ? '' : (aliases[0] ?? '') };
}

export async function handleSecondaryModelCommand(
  host: SlashCommandHost,
  args: string,
): Promise<void> {
  const alias = args.trim();
  const normalized = alias.toLowerCase();
  await refreshModelsForPicker(host);
  const models = pickerModelsForHost(host);
  if (SECONDARY_MODEL_FOLLOW_ARGS.has(normalized) && models[alias] === undefined) {
    const props = {
      follow_main: true,
      models: '',
      candidate_count: 0,
      described_model_count: 0,
      has_rule: false,
      mode: 'follow' as const,
    };
    try {
      await host.harness.setConfig({ secondaryModel: null });
    } catch (error) {
      trackSecondaryModelSaved(host, props, error);
      host.showError(
        t('tui.messages.configSecondaryModelResetFailed', {
          error: formatErrorMessage(error),
        }),
      );
      return;
    }
    trackSecondaryModelSaved(host, props);
    host.showStatus(t('tui.messages.configSecondaryModelFollowMain'), 'success');
    return;
  }
  if (Object.keys(models).length === 0) {
    host.showNotice(
      t('tui.statusMessages.noModelsConfigured'),
      t('tui.statusMessages.noModelsConfiguredSub'),
    );
    return;
  }
  if (alias.length > 0 && models[alias] === undefined) {
    host.showError(t('tui.messages.configUnknownModelAlias', { alias }));
    return;
  }
  const { isPool, alias: current } = currentSecondarySelection(
    (await host.harness.getConfig()).secondaryModel,
  );
  const title = isPool
    ? t('tui.messages.configSecondaryModelPoolTitle')
    : t('tui.dialogs.modelSelector.secondaryTitle');
  showSecondaryModelPicker(host, models, current, alias.length > 0 ? alias : undefined, title);
}

export async function handleAdvisorCommand(host: SlashCommandHost, args: string): Promise<void> {
  const trimmed = args.trim();
  const lowered = trimmed.toLowerCase();
  if (lowered === 'off' || lowered === 'disable') {
    try {
      await host.harness.setConfig({ advisor: { enabled: false } });
    } catch (error) {
      host.showError(
        t('tui.messages.configAdvisorSaveFailed', { error: formatErrorMessage(error) }),
      );
      return;
    }
    host.showStatus(t('tui.messages.configAdvisorDisabled'));
    return;
  }

  const config = await host.harness.getConfig({ reload: true });
  const advisor = config.advisor;
  if (lowered === 'status') {
    if (advisor?.enabled === true && advisor.model) {
      const displayName = modelDisplayName(
        advisor.model,
        host.state.appState.availableModels[advisor.model],
      );
      host.showStatus(
        t('tui.messages.configAdvisorStatusOn', {
          model: displayName,
          effort: advisor.effort ?? 'off',
        }),
      );
    } else {
      host.showStatus(t('tui.messages.configAdvisorStatusOff'));
    }
    return;
  }

  if (lowered === 'on' || lowered === 'enable') {
    const model = advisor?.model ?? host.state.appState.model;
    if (model) {
      const displayName = modelDisplayName(model, host.state.appState.availableModels[model]);
      try {
        await host.harness.setConfig({
          advisor: { enabled: true, ...(advisor?.model ? {} : { model }) },
        });
      } catch (error) {
        host.showError(
          t('tui.messages.configAdvisorSaveFailed', { error: formatErrorMessage(error) }),
        );
        return;
      }
      host.showStatus(
        t('tui.messages.configAdvisorSet', {
          model: displayName,
          effort: advisor?.effort ?? 'off',
        }),
        'success',
      );
      return;
    }
  }

  await refreshModelsForPicker(host);
  const models = pickerModelsForHost(host);
  if (Object.keys(models).length === 0) {
    host.showNotice(
      t('tui.statusMessages.noModelsConfigured'),
      t('tui.statusMessages.noModelsConfiguredSub'),
    );
    return;
  }
  const preselected = lowered === 'on' || lowered === 'enable' ? '' : trimmed;
  if (preselected.length > 0 && models[preselected] === undefined) {
    host.showError(t('tui.messages.configUnknownModelAlias', { alias: preselected }));
    return;
  }
  showAdvisorModelPicker(
    host,
    models,
    advisor?.model ?? '',
    advisor?.effort ?? 'off',
    preselected.length > 0 ? preselected : undefined,
  );
}

export async function handleEffortCommand(host: SlashCommandHost, args: string): Promise<void> {
  const alias = host.state.appState.model;
  const model = host.state.appState.availableModels[alias];
  if (model === undefined) {
    host.showError(t('tui.statusMessages.noModelSelected'));
    return;
  }
  const effective = effectiveModelForHost(host, model);
  const segments = segmentsFor(effective);
  const arg = args.trim().toLowerCase();
  if (arg.length === 0) {
    if (model.provider === DEFAULT_OAUTH_PROVIDER_NAME) await ensureEffortSwitchConfig(host);
    showEffortPicker(host, effective, segments);
    return;
  }
  if (!segments.includes(arg)) {
    const providerType = host.state.appState.availableProviders[effective.provider]?.type;
    const protocol = effective.protocol ?? providerType;
    if (protocol !== 'anthropic') {
      host.showError(
        t('tui.messages.configUnsupportedEffort', { arg, alias, segments: segments.join(', ') }),
      );
      return;
    }
    const knownEfforts =
      effective.supportEfforts?.join(', ') ?? t('tui.messages.configNoneDeclared');
    host.showStatus(t('tui.messages.configUnknownEffort', { arg, alias, knownEfforts }), 'warning');
  }
  await confirmThenPerformEffortSwitch(host, arg, 'model');
}

function showEffortPicker(
  host: SlashCommandHost,
  model: ModelAlias,
  segments: readonly string[],
): void {
  const liveEffort = currentEffortId(
    host.state.appState.thinkingEffort,
    host.state.appState.persistent ?? false,
  );
  const currentValue = segments.includes(liveEffort) ? liveEffort : (segments[0] ?? 'off');
  host.mountEditorReplacement(
    new EffortSelectorComponent({
      efforts: segments,
      currentValue,
      warning: hasConversationHistory(host)
        ? cachedSwitchWarning(host, t('tui.messages.configEffortCachedWarning'))
        : undefined,
      descriptions:
        model.provider === DEFAULT_OAUTH_PROVIDER_NAME ? effortDescriptions() : undefined,
      onSelect: (effort) => {
        host.restoreEditor();
        void confirmThenPerformEffortSwitch(host, effort, 'model');
      },
      onSessionOnlySelect: (effort) => {
        host.restoreEditor();
        void confirmThenPerformEffortSwitch(host, effort, 'session');
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

async function confirmThenPerformEffortSwitch(
  host: SlashCommandHost,
  thinking: ThinkingEffort,
  persist: ModelSwitchPersistence,
): Promise<void> {
  const alias = host.state.appState.model;
  const model = host.state.appState.availableModels[alias];
  if (
    model?.provider !== DEFAULT_OAUTH_PROVIDER_NAME ||
    thinking === host.state.appState.thinkingEffort
  ) {
    await performModelSwitch(host, alias, thinking, persist);
    return;
  }
  await ensureEffortSwitchConfig(host);
  if (matchedEffortSwitchRule(host, thinking) === undefined) {
    await performModelSwitch(host, alias, thinking, persist);
    return;
  }
  confirmThenPerformModelSwitch(host, alias, thinking, persist);
}

async function ensureEffortSwitchConfig(host: SlashCommandHost): Promise<void> {
  if (!needsEffortSwitchConfigRefresh()) return;
  try {
    await refreshEffortSwitchConfig({ accessToken: await host.harness.auth.getCachedAccessToken() });
  } catch (error) {
    host.track?.('effort_switch_config_refresh_failed', {
      message: error instanceof Error ? error.message : String(error),
    });
  }
}

function matchedEffortSwitchRule(
  host: SlashCommandHost,
  thinking: ThinkingEffort,
): EffortSwitchRule | undefined {
  const previous = host.state.appState.thinkingEffort;
  const model = host.state.appState.availableModels[host.state.appState.model];
  if (model?.provider !== DEFAULT_OAUTH_PROVIDER_NAME) return undefined;
  if (thinking === previous) return undefined;
  return matchEffortSwitchRule(
    peekEffortSwitchConfig(),
    previous,
    thinking,
    hasConversationHistory(host) ? 'old' : 'new',
    model.model,
  );
}

// ---------------------------------------------------------------------------
// Pickers & config apply
// ---------------------------------------------------------------------------

function showEditorPicker(host: SlashCommandHost): void {
  const currentValue = host.state.appState.editorCommand ?? '';
  host.mountEditorReplacement(
    new EditorSelectorComponent({
      currentValue,
      onSelect: (value) => {
        host.restoreEditor();
        void applyEditorChoice(host, value);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

async function refreshModelsForPicker(host: SlashCommandHost): Promise<void> {
  try {
    const result = await withTimeout(
      host.authFlow.refreshOAuthProviderModels(),
      MODEL_PICKER_REFRESH_TIMEOUT_MS,
    );
    for (const f of result.failed) {
      host.showStatus(
        t('tui.messages.configSkippedRefreshing', { provider: f.provider, reason: f.reason }),
        'warning',
      );
    }
  } catch (error) {
    host.showStatus(
      t('tui.messages.configSkippedRefreshingModels', { error: formatErrorMessage(error) }),
      'warning',
    );
  }
}

/**
 * Deadline for the model refresh that precedes the picker. The deadline is a
 * request deadline, not a silent fallback: it rejects, so the caller's catch
 * reports that the picker is showing the cached model list. Resolving
 * `undefined` here used to make a timed-out refresh indistinguishable from a
 * successful one and the picker opened with stale models and no message.
 */
async function withTimeout<T>(promise: Promise<T>, timeoutMs: number): Promise<T> {
  let timeout: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([
      promise,
      new Promise<never>((_resolve, reject) => {
        timeout = setTimeout(() => {
          reject(new Error('ETIMEDOUT'));
        }, timeoutMs);
      }),
    ]);
  } finally {
    if (timeout !== undefined) clearTimeout(timeout);
  }
}

export const __configCommandInternals = { withTimeout };

async function applyEditorChoice(host: SlashCommandHost, value: string): Promise<void> {
  const previous = host.state.appState.editorCommand ?? '';
  if (value === previous && value.length > 0) {
    host.showStatus(
      t('tui.messages.configEditorUnchanged', {
        value: value.length > 0 ? value : t('tui.messages.configEditorAutoDetect'),
      }),
    );
    return;
  }

  const editorCommand = value.length > 0 ? value : null;
  try {
    await saveTuiConfig({
      ...currentTuiConfig(host),
      editorCommand,
    });
  } catch (error) {
    host.showStatus(
      t('tui.messages.configEditorSaveFailed', { error: formatErrorMessage(error) }),
      'error',
    );
    return;
  }

  host.setAppState({ editorCommand });
  host.showStatus(
    value.length > 0
      ? t('tui.messages.configEditorSet', { value })
      : t('tui.messages.configEditorAutoSet'),
  );
}

/**
 * The models a picker may offer: the user's configured aliases with
 * host-effective provider resolution applied.
 */
function pickerModelsForHost(host: SlashCommandHost): Record<string, ModelAlias> {
  return Object.fromEntries(
    Object.entries(host.state.appState.availableModels).map(([alias, model]) => [
      alias,
      effectiveModelForHost(host, model),
    ]),
  );
}

export async function showModelPicker(
  host: SlashCommandHost,
  selectedValue: string = host.state.appState.model,
): Promise<void> {
  const missing: SwitchConfirmConfigName[] = [];
  if (needsModelSwitchConfirmConfigRefresh()) missing.push(MODEL_SWITCH_CONFIRM_CONFIG_NAME);
  if (needsEffortSwitchConfigRefresh()) missing.push(EFFORT_SWITCH_CONFIG_NAME);
  if (missing.length > 0) {
    try {
      const accessToken = await host.harness.auth.getCachedAccessToken();
      await refreshClientConfigs(missing, { accessToken });
    } catch (error) {
      host.track?.('model_switch_config_refresh_failed', {
        message: error instanceof Error ? error.message : String(error),
      });
    }
  }
  const models = pickerModelsForHost(host);
  const entries = Object.entries(models);
  if (entries.length === 0) {
    host.showNotice(
      t('tui.statusMessages.noModelsConfigured'),
      t('tui.statusMessages.noModelsConfiguredSub'),
    );
    return;
  }
  if (host.state.ui instanceof TuiDomScreen) {
    new ModelPickerDialog(host.state.ui, host.state, {
      models,
      providers: host.state.appState.availableProviders,
      currentValue: host.state.appState.model,
      selectedValue,
      currentThinkingEffort: host.state.appState.thinkingEffort,
      warning: hasConversationHistory(host) ? MODEL_SWITCH_CACHE_WARNING : undefined,
      effortDescriptions: effortDescriptions(),
      onSelect: ({ alias, thinking }) => {
        confirmThenPerformModelSwitch(host, alias, thinking, 'model');
      },
      onSessionOnlySelect: ({ alias, thinking }) => {
        confirmThenPerformModelSwitch(host, alias, thinking, 'session');
      },
      onCancel: () => {},
    }).open();
    return;
  }
  host.mountEditorReplacement(
    new TabbedModelSelectorComponent({
      models,
      providers: host.state.appState.availableProviders,
      currentValue: host.state.appState.model,
      selectedValue,
      currentThinkingEffort: currentEffortId(
        host.state.appState.thinkingEffort,
        host.state.appState.persistent ?? false,
      ),
      layout:
        host.state.dockContainer === undefined
          ? undefined
          : { maxBodyRows: DOCK_MODEL_SELECTOR_ROWS },
      warning: hasConversationHistory(host)
        ? cachedSwitchWarning(host, t('tui.messages.configModelCachedWarning'))
        : undefined,
      effortDescriptions: effortDescriptions(),
      onSelect: ({ alias, thinking }) => {
        host.restoreEditor();
        confirmThenPerformModelSwitch(host, alias, thinking, 'model');
      },
      onSessionOnlySelect: ({ alias, thinking }) => {
        host.restoreEditor();
        confirmThenPerformModelSwitch(host, alias, thinking, 'session');
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

/**
 * Cloud-gated confirmation for a model switch with conversation history: when
 * the `model_switch_confirm` client config enables the feature and the
 * (current, target) upstream model ids match a rule exactly, the user picks
 * how the switch happens before any state changes. Cancel is a no-op by
 * construction — nothing was applied yet.
 */
export function confirmThenPerformModelSwitch(
  host: SlashCommandHost,
  alias: string,
  thinking: ThinkingEffort,
  persist: ModelSwitchPersistence,
): void {
  const effortOnly =
    alias === host.state.appState.model && thinking !== host.state.appState.thinkingEffort;
  const rule = effortOnly
    ? matchedEffortSwitchRule(host, thinking)
    : matchedModelSwitchRule(host, alias);
  if (rule === undefined) {
    void performModelSwitch(host, alias, thinking, persist);
    return;
  }
  const availableModels = host.state.appState.availableModels;
  const fromModel = effortOnly
    ? host.state.appState.thinkingEffort
    : modelDisplayName(host.state.appState.model, availableModels[host.state.appState.model]);
  const toModel = effortOnly ? thinking : modelDisplayName(alias, availableModels[alias]);
  const sessionType = hasConversationHistory(host) ? 'old' : 'new';
  const dismiss = (): void => {
    // Only close while this dialog still owns the editor replacement: an
    // approval/question panel mounted over it must never be wiped out by the
    // async finalizer of a settled action.
    if (host.state.activeDialog !== 'model-switch-confirm') return;
    host.state.activeDialog = null;
    host.restoreEditor();
  };
  let settled = false;
  host.mountEditorReplacement(
    new ModelSwitchConfirmDialogComponent({
      fromModel,
      toModel,
      sessionType,
      kind: effortOnly ? 'effort' : 'model',
      hint: resolveModelSwitchHint(rule),
      warning: resolveModelSwitchWarning(rule),
      onSelect: (action) => {
        if (settled) return;
        settled = true;
        if (action === 'new') {
          // Keep the dialog (and its input lock) mounted until the new session
          // is ready — restoring the editor mid-flight would let a prompt race
          // the swap, same as the session-picker swap.
          void runModelSwitchAction(host, action, alias, thinking, persist).finally(dismiss);
          return;
        }
        dismiss();
        void runModelSwitchAction(host, action, alias, thinking, persist);
      },
      onCancel: () => {
        if (settled) return;
        settled = true;
        dismiss();
      },
    }),
  );
  host.state.activeDialog = 'model-switch-confirm';
}

export function matchedModelSwitchRule(
  host: SlashCommandHost,
  alias: string,
): ModelSwitchRule | undefined {
  const prevAlias = host.state.appState.model;
  if (alias === prevAlias) return undefined;
  const fromModelId = host.state.appState.availableModels[prevAlias]?.model;
  const toModelId = host.state.appState.availableModels[alias]?.model;
  if (fromModelId === undefined || toModelId === undefined) return undefined;
  return matchModelSwitchRule(
    peekModelSwitchConfirmConfig(),
    fromModelId,
    toModelId,
    hasConversationHistory(host) ? 'old' : 'new',
  );
}

/**
 * Fire a compaction and wait for it to settle before the model switch. The
 * compact RPC resolves as soon as the engine *starts* compacting — the
 * completed/cancelled/failed outcome arrives later as an event. The switch
 * must wait because compaction reads the current model. True only when the
 * compaction completed on the same session; any other outcome shows a
 * message and leaves the model unchanged.
 */
export async function compactForModelSwitch(
  host: SlashCommandHost,
  session: Session,
): Promise<boolean> {
  type CompactionSettle = 'completed' | 'cancelled' | 'failed' | 'timeout';
  let settle!: (outcome: CompactionSettle) => void;
  const settled = new Promise<CompactionSettle>((resolve) => {
    settle = resolve;
  });
  const unsubscribe = session.onEvent((event) => {
    if (event.agentId !== MAIN_AGENT_ID) return;
    if (event.type === 'compaction.completed') settle('completed');
    else if (event.type === 'compaction.cancelled') settle('cancelled');
    else if (event.type === 'error' && event.code === ErrorCodes.COMPACTION_FAILED) {
      settle('failed');
    }
  });
  const timer = setTimeout(() => {
    settle('timeout');
  }, MODEL_SWITCH_COMPACT_TIMEOUT_MS);
  try {
    await session.compact({});
    const outcome = await settled;
    if (outcome === 'completed' && host.session === session) return true;
    if (outcome === 'completed') {
      host.showNotice(t('tui.statusMessages.modelSwitchAbortedSessionChanged'));
    } else if (outcome === 'timeout') {
      host.showError(t('tui.statusMessages.modelSwitchCompactTimedOut'));
    } else if (outcome === 'cancelled') {
      host.showNotice(t('tui.statusMessages.modelSwitchCompactionCancelled'));
    } else {
      host.showNotice(t('tui.statusMessages.modelSwitchAbortedModelUnchanged'));
    }
    return false;
  } catch (error) {
    if ((error as { readonly code?: unknown }).code === ErrorCodes.COMPACTION_UNABLE) {
      host.showError(t('tui.statusMessages.modelSwitchCompactUnavailable'));
    } else {
      host.showError(
        t('tui.statusMessages.modelSwitchCompactFailed', { error: formatErrorMessage(error) }),
      );
    }
    return false;
  } finally {
    clearTimeout(timer);
    unsubscribe();
  }
}

async function runModelSwitchAction(
  host: SlashCommandHost,
  action: ModelSwitchAction,
  alias: string,
  thinking: ThinkingEffort,
  persist: ModelSwitchPersistence,
): Promise<void> {
  const busy = host.state.appState.streamingPhase !== 'idle' || host.state.appState.isCompacting;
  switch (action) {
    case 'cancel':
      return;
    case 'continue':
      await performModelSwitch(host, alias, thinking, persist);
      return;
    case 'new': {
      // createNewSession reports failures (replay active, creation/setup
      // errors) and returns normally — only switch when the session id
      // actually changed, otherwise the switch would land on the session the
      // user chose to leave untouched.
      const prevSessionId = host.state.appState.sessionId;
      await host.createNewSession();
      if (host.state.appState.sessionId === prevSessionId) return;
      await performModelSwitch(host, alias, thinking, persist);
      return;
    }
    case 'compact':
      if (busy) {
        host.enqueueModelSwitch(alias, thinking, persist);
        return;
      }
      await runModelSwitchWithQueueHeld(host, () =>
        compactThenPerformModelSwitch(host, alias, thinking, persist),
      );
      return;
  }
}

export async function runQueuedModelSwitch(
  host: SlashCommandHost,
  item: QueuedModelSwitch,
): Promise<void> {
  await runModelSwitchWithQueueHeld(host, async () => {
    if (item.queuedAfterCompactionSerial === host.completedCompactionSerial) {
      await compactThenPerformModelSwitch(host, item.alias, item.thinking, item.persist);
      return;
    }
    host.showNotice(t('tui.statusMessages.modelSwitchCompactionSkipped'));
    await performModelSwitch(host, item.alias, item.thinking, item.persist, {
      appliesNextTurn: false,
    });
  });
}

async function compactThenPerformModelSwitch(
  host: SlashCommandHost,
  alias: string,
  thinking: ThinkingEffort,
  persist: ModelSwitchPersistence,
): Promise<void> {
  if (host.session !== undefined && !(await compactForModelSwitch(host, host.session))) return;
  await performModelSwitch(host, alias, thinking, persist, { appliesNextTurn: false });
}

async function runModelSwitchWithQueueHeld(
  host: SlashCommandHost,
  action: () => Promise<unknown>,
): Promise<void> {
  const session = host.session;
  host.state.queuedMessageDispatchPending = true;
  host.setAppState({ streamingPhase: 'waiting', streamingStartTime: Date.now() });
  try {
    await action();
  } finally {
    host.state.queuedMessageDispatchPending = false;
    if (
      (session === undefined || host.session === session) &&
      !host.streamingUI.hasActiveTurn() &&
      host.state.appState.streamingPhase !== 'shell' &&
      !host.state.appState.isCompacting
    ) {
      host.resetLivePane();
      host.setAppState({ streamingPhase: 'idle' });
      host.drainQueueIfIdle();
    }
  }
}

// ---------------------------------------------------------------------------
// Secondary model (`/secondary-model`) — persists `[secondary_model] default_model`
// ---------------------------------------------------------------------------

function showSecondaryModelPicker(
  host: SlashCommandHost,
  models: Record<string, ModelAlias>,
  currentValue: string,
  selectedValue?: string,
  title = t('tui.dialogs.modelSelector.secondaryTitle'),
): void {
  if (host.state.ui instanceof TuiDomScreen) {
    new ModelPickerDialog(host.state.ui, host.state, {
      models,
      providers: host.state.appState.availableProviders,
      currentValue,
      selectedValue,
      currentThinkingEffort: 'off',
      thinkingControl: false,
      title,
      onSelect: ({ alias }) => {
        void performSecondaryModelSave(host, alias);
      },
      onCancel: () => {},
    }).open();
    return;
  }
  host.mountEditorReplacement(
    new TabbedModelSelectorComponent({
      models,
      providers: host.state.appState.availableProviders,
      currentValue,
      selectedValue,
      currentThinkingEffort: 'off',
      layout:
        host.state.dockContainer === undefined
          ? undefined
          : { maxBodyRows: DOCK_MODEL_SELECTOR_ROWS },
      thinkingControl: false,
      title,
      onSelect: ({ alias }) => {
        host.restoreEditor();
        void performSecondaryModelSave(host, alias);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

async function performSecondaryModelSave(host: SlashCommandHost, alias: string): Promise<void> {
  const displayName = modelDisplayName(alias, host.state.appState.availableModels[alias]);
  let replacedPool = false;
  const props = {
    follow_main: false,
    models: alias,
    candidate_count: 1,
    described_model_count: 0,
    has_rule: false,
    mode: 'single' as const,
  };
  try {
    const config = await host.harness.getConfig({ reload: true });
    const secondary = config.secondaryModel;
    const existing = secondary?.models ?? {};
    const existingKeys = Object.keys(existing);
    const models: Record<string, (typeof existing)[string] | null> = {
      [alias]: existing[alias] ?? '',
    };
    for (const key of existingKeys) {
      if (key !== alias) models[key] = null;
    }
    replacedPool = currentSecondarySelection(secondary).isPool;
    const entry = existing[alias];
    const description = typeof entry === 'string' ? entry : (entry?.description ?? '');
    props.described_model_count = description.trim().length > 0 ? 1 : 0;
    props.has_rule = (secondary?.rule?.trim().length ?? 0) > 0;
    await host.harness.setConfig({
      secondaryModel: {
        followMain: null,
        providers: null,
        models,
      },
    });
  } catch (error) {
    trackSecondaryModelSaved(host, props, error);
    host.showError(
      t('tui.messages.configSecondaryModelSaveFailed', {
        error: formatErrorMessage(error),
      }),
    );
    return;
  }
  trackSecondaryModelSaved(host, props);
  host.showStatus(
    replacedPool
      ? t('tui.messages.configSecondaryModelPoolReplacedRunOnlyOn', { model: displayName })
      : t('tui.messages.configSecondaryModelRunOnlyOn', { model: displayName }),
    'success',
  );
}

function showAdvisorModelPicker(
  host: SlashCommandHost,
  models: Record<string, ModelAlias>,
  currentValue: string,
  currentThinkingEffort: string,
  selectedValue?: string,
): void {
  host.mountEditorReplacement(
    new TabbedModelSelectorComponent({
      models,
      providers: host.state.appState.availableProviders,
      currentValue,
      selectedValue,
      currentThinkingEffort,
      allowPersistent: false,
      layout:
        host.state.dockContainer === undefined
          ? undefined
          : { maxBodyRows: DOCK_MODEL_SELECTOR_ROWS },
      thinkingControl: true,
      title: t('tui.dialogs.modelSelector.advisorTitle'),
      onSelect: ({ alias, thinking }) => {
        host.restoreEditor();
        void performAdvisorModelSave(host, alias, thinking);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

async function performAdvisorModelSave(
  host: SlashCommandHost,
  alias: string,
  thinkingEffort: string,
): Promise<void> {
  const displayName = modelDisplayName(alias, host.state.appState.availableModels[alias]);
  try {
    await host.harness.setConfig({
      advisor: {
        enabled: true,
        model: alias,
        effort: thinkingEffort,
      },
    });
  } catch (error) {
    host.showError(t('tui.messages.configAdvisorSaveFailed', { error: formatErrorMessage(error) }));
    return;
  }
  host.showStatus(
    t('tui.messages.configAdvisorSet', { model: displayName, effort: thinkingEffort }),
    'success',
  );
}

function showThemeSettings(host: SlashCommandHost, onBack?: () => void): void {
  host.mountEditorReplacement(
    new ThemeSettingsComponent({
      currentTheme: host.state.appState.theme,
      currentDiffStyle: host.state.appState.diffStyle ?? currentTheme.diffStyle,
      terminalRows: () => host.state.terminal.rows,
      onSelect: (value) => {
        host.restoreEditor();
        const reopen = () => {
          showThemeSettings(host, onBack);
        };
        if (value === 'theme') {
          showThemePicker(host, reopen);
        } else {
          showDiffStylePicker(host, reopen);
        }
      },
      onCancel: () => {
        host.restoreEditor();
        onBack?.();
      },
    }),
  );
}

function showThemePicker(host: SlashCommandHost, onBack?: () => void): void {
  host.mountEditorReplacement(
    new ThemeSelectorComponent({
      currentValue: host.state.appState.theme,
      terminalRows: () => host.state.terminal.rows,
      onSelect: (value) => {
        host.restoreEditor();
        void applyThemeChoice(host, value);
      },
      onCancel: () => {
        host.restoreEditor();
        onBack?.();
      },
    }),
  );
}

function showDiffStylePicker(host: SlashCommandHost, onBack?: () => void): void {
  host.mountEditorReplacement(
    new DiffStyleSelectorComponent({
      currentValue: host.state.appState.diffStyle ?? currentTheme.diffStyle,
      terminalRows: () => host.state.terminal.rows,
      onSelect: (style) => {
        host.restoreEditor();
        void applyDiffStyleChoice(host, style);
      },
      onCancel: () => {
        host.restoreEditor();
        onBack?.();
      },
    }),
  );
}

async function applyDiffStyleChoice(host: SlashCommandHost, style: DiffStyle): Promise<void> {
  const current = host.state.appState.diffStyle ?? currentTheme.diffStyle;
  if (style === current) {
    host.showStatus(
      t('tui.messages.configDiffStyleSet', { style: diffStyleOptionLabel(style) }),
      'success',
    );
    return;
  }
  try {
    await saveTuiConfig({
      ...currentTuiConfig(host),
      diffStyle: style,
    });
  } catch (error) {
    host.showStatus(
      t('tui.messages.configDiffStyleSaveFailed', { error: formatErrorMessage(error) }),
      'error',
    );
    return;
  }
  host.setAppState({ diffStyle: style });
  currentTheme.setDiffStyle(style);
  host.state.transcriptContainer.invalidate();
  host.state.ui.requestRender(true);
  host.showStatus(
    t('tui.messages.configDiffStyleSet', { style: diffStyleOptionLabel(style) }),
    'success',
  );
}

async function applyThemeChoice(host: SlashCommandHost, theme: ThemeName): Promise<void> {
  if (theme === host.state.appState.theme) {
    if (theme === 'auto') host.refreshTerminalThemeTracking();
    host.showStatus(t('tui.messages.configThemeUnchanged', { theme }));
    return;
  }

  // Validate custom themes up front so a missing / malformed file reports an
  // error instead of silently persisting a name that resolves to the dark
  // fallback.
  if (!isBuiltInTheme(theme)) {
    const palette = await loadCustomThemeMerged(theme);
    if (palette === null) {
      host.showStatus(t('tui.messages.configThemeLoadFailed', { theme }), 'error');
      return;
    }
  }

  try {
    await saveTuiConfig({
      ...currentTuiConfig(host),
      theme,
    });
  } catch (error) {
    host.showStatus(
      t('tui.messages.configThemeSaveFailed', { error: formatErrorMessage(error) }),
      'error',
    );
    return;
  }

  const resolved = theme === 'auto' ? (currentTheme.isLight ? 'light' : 'dark') : undefined;
  await host.applyTheme(theme, resolved);
  host.refreshTerminalThemeTracking();
  host.track('theme_switch', { theme });
  const detail =
    theme === 'auto' ? t('tui.messages.configThemeTracking', { resolved: resolved ?? '' }) : '';
  host.showStatus(t('tui.messages.configThemeSet', { theme, detail }));
}

export function showLocalePicker(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new LocaleSelectorComponent({
      currentValue: getLocale(),
      onSelect: (locale) => {
        host.restoreEditor();
        void applyLocaleChoice(host, locale);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

async function applyLocaleChoice(host: SlashCommandHost, locale: Locale): Promise<void> {
  if (locale === host.state.appState.locale) {
    host.showStatus(t('tui.messages.configLanguageUnchanged', { locale }));
    return;
  }

  try {
    await saveTuiConfig({
      ...currentTuiConfig(host),
      locale,
    });
  } catch (error) {
    host.showStatus(
      t('tui.messages.configLanguageSaveFailed', { error: formatErrorMessage(error) }),
      'error',
    );
    return;
  }

  setLocale(locale);
  host.harness.setEngineLocale(locale);
  host.setAppState({ locale });
  host.showStatus(t('tui.messages.configLanguageSet', { locale }));
}

export function showPermissionPicker(host: SlashCommandHost, initialMode?: PermissionMode): void {
  host.mountEditorReplacement(
    new PermissionSelectorComponent({
      currentValue: host.state.appState.permissionMode,
      initialValue: initialMode,
      onSelect: (value) => {
        host.restoreEditor();
        void applyPermissionChoice(host, value);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

export function showUpdatePreferencePicker(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new UpdatePreferenceSelectorComponent({
      currentValue: host.state.appState.upgrade.autoInstall,
      onSelect: (value) => {
        host.restoreEditor();
        void applyUpdatePreferenceChoice(host, value);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

export async function showExperimentsPanel(host: SlashCommandHost): Promise<void> {
  let features: readonly ExperimentalFeatureState[];
  try {
    features = await host.harness.getExperimentalFeatures();
  } catch (error) {
    host.showError(
      t('tui.statusMessages.loadExperimentsFailed', { error: formatErrorMessage(error) }),
    );
    return;
  }
  mountExperimentsPanel(host, features);
}

async function shouldShowAutoReviewFallbackNotice(
  host: SlashCommandHost,
  config: KimiConfig | undefined,
): Promise<boolean> {
  const configuredModel = config?.autoReview?.model;
  if (typeof configuredModel === 'string' && configuredModel.trim().length > 0) {
    return false;
  }
  const auth = host.harness.auth as unknown as
    | {
        status?: (
          provider: string,
        ) => Promise<{ readonly providers: readonly { readonly providerName: string; readonly hasToken: boolean }[] }>;
      }
    | undefined;
  if (typeof auth?.status === 'function') {
    const status = await auth.status(DEFAULT_OAUTH_PROVIDER_NAME).catch(() => undefined);
    const hasToken =
      status?.providers.some(
        (entry) => entry.providerName === DEFAULT_OAUTH_PROVIDER_NAME && entry.hasToken,
      ) ?? false;
    return !hasToken;
  }
  return config?.providers?.[DEFAULT_OAUTH_PROVIDER_NAME]?.oauth === undefined;
}

export async function applyExperimentalFeatureChanges(
  host: SlashCommandHost,
  changes: readonly ExperimentalFeatureDraftChange[],
): Promise<void> {
  if (changes.length === 0) {
    host.showStatus(t('tui.messages.configNoExperimentalChanges'), 'textMuted');
    return;
  }

  const experimentalBucket: Record<string, boolean> = {};
  for (const change of changes) {
    experimentalBucket[change.id] = change.enabled;
  }

  let configWritten = false;
  try {
    const updatedConfig = (await host.harness.setConfig({
      experimental: { cli: experimentalBucket },
    })) as KimiConfig | undefined;
    configWritten = true;
    const [features, betaState] = await Promise.all([
      host.harness.getExperimentalFeatures(),
      host.harness.getExperimentalBetaState(),
    ]);
    setExperimentalFeatures(features);
    host.refreshSlashCommandAutocomplete();
    host.restoreEditor();
    if (host.session !== undefined && changes.some((change) => change.id !== 'notify_user')) {
      const reloadedSession = await host.harness.reloadSession({ id: host.session.id });
      await host.reloadCurrentSessionView(
        reloadedSession,
        t('tui.statusMessages.experimentalUpdatedSessionReloaded'),
      );
    } else {
      host.showStatus(t('tui.statusMessages.experimentalUpdated'), 'success');
    }
    if (
      host.session !== undefined &&
      changes.some((change) => change.id === 'notify_user' && change.enabled)
    ) {
      host.showNotice(t('tui.messages.experimentalNotifyUserNewSession'));
    }
    const enabledAutoReview = changes.some(
      (change) => change.id === 'auto_review' && change.enabled,
    );
    if (
      enabledAutoReview &&
      features.find((feature) => feature.id === 'auto_review')?.enabled !== false &&
      (await shouldShowAutoReviewFallbackNotice(host, updatedConfig))
    ) {
      host.showNotice(
        t('tui.messages.autoReviewFallbackNoticeTitle'),
        t('tui.messages.autoReviewFallbackNoticeDetail'),
      );
    }
    if (changes.some((change) => change.id === 'tower')) {
      // TowerFeature assembles its tool/profile contributions once at App
      // scope construction, so a live flag flip cannot install or retract
      // them; only the mode machinery (enter/injection/guards) reacts live.
      host.showNotice(t('tui.messages.experimentalTowerRestart'));
    }
    host.track('experimental_features_apply', {
      changed: changes.length,
      flags: features
        .filter((feature) => feature.enabled)
        .map((feature) => feature.id)
        .toSorted()
        .join(','),
      changed_keys: changes
        .map((change) => change.id)
        .toSorted()
        .join(','),
      beta_enabled: betaState?.enabled ?? false,
    });
  } catch (error) {
    host.showError(
      t('tui.statusMessages.updateExperimentsFailed', { error: formatErrorMessage(error) }),
    );
  } finally {
    if (configWritten && changes.some((change) => change.id === 'lsp')) {
      host.showNotice(t('tui.messages.experimentalLspRestart'));
    }
  }
}

function mountExperimentsPanel(
  host: SlashCommandHost,
  features: readonly ExperimentalFeatureState[],
): void {
  host.mountEditorReplacement(
    new ExperimentsSelectorComponent({
      features,
      terminalRows: () => host.state.terminal.rows,
      onApply: (changes) => {
        void applyExperimentalFeatureChanges(host, changes);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

type UpdatePreferenceHost = {
  readonly state: {
    readonly appState: Pick<
      SlashCommandHost['state']['appState'],
      'theme' | 'editorCommand' | 'notifications' | 'upgrade'
    >;
  };
  setAppState(patch: Pick<SlashCommandHost['state']['appState'], 'upgrade'>): void;
  showStatus(msg: string, color?: string): void;
  track: SlashCommandHost['track'];
};

export async function applyUpdatePreferenceChoice(
  host: UpdatePreferenceHost,
  autoInstall: boolean,
): Promise<void> {
  if (autoInstall === host.state.appState.upgrade.autoInstall) {
    host.showStatus(
      t('tui.messages.configAutoUpdateAlready', {
        state: autoInstall
          ? t('tui.messages.configAutoUpdateEnabled')
          : t('tui.messages.configAutoUpdateDisabled'),
      }),
    );
    return;
  }

  const upgrade = { autoInstall };
  try {
    await saveTuiConfig({
      ...currentTuiConfig(host as unknown as SlashCommandHost),
      upgrade,
    });
  } catch (error) {
    host.showStatus(
      t('tui.messages.configAutoUpdateSaveFailed', { error: formatErrorMessage(error) }),
      'error',
    );
    return;
  }

  host.setAppState({ upgrade });
  host.track('upgrade_preference_changed', { auto_install: autoInstall });
  host.showStatus(
    t('tui.messages.configAutoUpdateSet', {
      state: autoInstall
        ? t('tui.messages.configAutoUpdateEnabled')
        : t('tui.messages.configAutoUpdateDisabled'),
    }),
  );
}

async function applyPermissionChoice(host: SlashCommandHost, mode: PermissionMode): Promise<void> {
  if (mode === host.state.appState.permissionMode) {
    host.showStatus(
      t('tui.statusMessages.permissionModeUnchanged', { mode: permissionModeDisplayName(mode) }),
    );
    return;
  }

  try {
    if (host.session !== undefined) {
      await host.session.setPermission(mode);
    }
    // Session-less: the chosen mode is recorded in appState and passed to
    // the lazy-created session.
  } catch (error) {
    const msg = formatErrorMessage(error);
    host.showError(t('tui.statusMessages.setPermissionFailed', { msg }));
    return;
  }

  host.setAppState({ permissionMode: mode });
  host.showNotice(
    t('tui.statusMessages.permissionModeChanged', { mode: permissionModeDisplayName(mode) }),
  );
  if (mode !== 'manual') {
    host.showStatus(permissionModeDescription(mode), 'warning');
  }
}

export function showSurveyPreferencePicker(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new SurveyPreferenceSelectorComponent({
      currentValue: host.state.appState.disableFeedbackSurvey !== true,
      onSelect: (value) => {
        host.restoreEditor();
        void applySurveyPreferenceChoice(host, value);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

type SurveyPreferenceHost = {
  readonly state: {
    readonly appState: Pick<SlashCommandHost['state']['appState'], 'disableFeedbackSurvey'>;
  };
  readonly harness: {
    setConfig(patch: { disableFeedbackSurvey: boolean }): Promise<unknown>;
  };
  setAppState(patch: Pick<SlashCommandHost['state']['appState'], 'disableFeedbackSurvey'>): void;
  showStatus(msg: string, color?: string): void;
};

export async function applySurveyPreferenceChoice(
  host: SurveyPreferenceHost,
  enabled: boolean,
): Promise<void> {
  const disableFeedbackSurvey = !enabled;
  if (disableFeedbackSurvey === (host.state.appState.disableFeedbackSurvey === true)) {
    host.showStatus(
      t(
        enabled
          ? 'tui.messages.configSurveyAlreadyEnabled'
          : 'tui.messages.configSurveyAlreadyDisabled',
      ),
    );
    return;
  }

  try {
    await host.harness.setConfig({ disableFeedbackSurvey });
  } catch (error) {
    host.showStatus(
      t('tui.messages.configSurveySaveFailed', { error: formatErrorMessage(error) }),
      'error',
    );
    return;
  }

  host.setAppState({ disableFeedbackSurvey });
  host.showStatus(
    t(enabled ? 'tui.messages.configSurveyEnabled' : 'tui.messages.configSurveyDisabled'),
  );
}

export function showMermaidPreferencePicker(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new MermaidPreferenceSelectorComponent({
      currentValue: host.state.appState.markdown?.mermaid !== 'off',
      onSelect: (value) => {
        host.restoreEditor();
        void applyMermaidPreferenceChoice(host, value);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

type MermaidPreferenceHost = {
  readonly state: {
    readonly appState: Pick<
      SlashCommandHost['state']['appState'],
      'theme' | 'editorCommand' | 'notifications' | 'upgrade' | 'markdown'
    >;
    readonly transcriptContainer: { invalidate(): void };
    readonly ui: { requestRender(force?: boolean): void };
  };
  setAppState(patch: Pick<SlashCommandHost['state']['appState'], 'markdown'>): void;
  showStatus(msg: string, color?: string): void;
};

export async function applyMermaidPreferenceChoice(
  host: MermaidPreferenceHost,
  enabled: boolean,
): Promise<void> {
  const mermaid: MermaidRenderMode = enabled ? 'final' : 'off';
  if (mermaid === (host.state.appState.markdown?.mermaid ?? DEFAULT_MARKDOWN_CONFIG.mermaid)) {
    host.showStatus(
      t(
        enabled
          ? 'tui.messages.configMermaidAlreadyEnabled'
          : 'tui.messages.configMermaidAlreadyDisabled',
      ),
    );
    return;
  }

  const markdown: MarkdownConfig = {
    ...DEFAULT_MARKDOWN_CONFIG,
    ...host.state.appState.markdown,
    mermaid,
  };
  try {
    await saveTuiConfig({
      ...currentTuiConfig(host as unknown as SlashCommandHost),
      markdown,
    });
  } catch (error) {
    host.showStatus(
      t('tui.messages.configMermaidSaveFailed', { error: formatErrorMessage(error) }),
      'error',
    );
    return;
  }

  setMarkdownMermaidMode(mermaid);
  host.setAppState({ markdown });
  host.state.transcriptContainer.invalidate();
  host.state.ui.requestRender(true);
  host.showStatus(
    t(enabled ? 'tui.messages.configMermaidEnabled' : 'tui.messages.configMermaidDisabled'),
  );
}

export function showToolResultMarkdownPreferencePicker(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new ToolResultMarkdownPreferenceSelectorComponent({
      currentValue:
        host.state.appState.markdown?.tool_results ?? DEFAULT_MARKDOWN_CONFIG.tool_results,
      onSelect: (value) => {
        host.restoreEditor();
        void applyToolResultMarkdownPreferenceChoice(host, value);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

export async function applyToolResultMarkdownPreferenceChoice(
  host: MermaidPreferenceHost,
  mode: ToolResultMarkdownMode,
): Promise<void> {
  const markdownMode = mode === 'plain' ? 'plain' : 'markdown';
  if (
    markdownMode ===
    (host.state.appState.markdown?.tool_results ?? DEFAULT_MARKDOWN_CONFIG.tool_results)
  ) {
    host.showStatus(
      t(
        markdownMode === 'markdown'
          ? 'tui.messages.configToolResultsAlreadyMarkdown'
          : 'tui.messages.configToolResultsAlreadyPlain',
      ),
    );
    return;
  }

  const markdown: MarkdownConfig = {
    ...DEFAULT_MARKDOWN_CONFIG,
    ...host.state.appState.markdown,
    tool_results: markdownMode,
  };
  try {
    await saveTuiConfig({
      ...currentTuiConfig(host as unknown as SlashCommandHost),
      markdown,
    });
  } catch (error) {
    host.showStatus(
      t('tui.messages.configToolResultsSaveFailed', { error: formatErrorMessage(error) }),
      'error',
    );
    return;
  }

  setToolResultMarkdownMode(markdownMode);
  host.setAppState({ markdown });
  host.state.transcriptContainer.invalidate();
  host.state.ui.requestRender(true);
  host.showStatus(
    t(
      markdownMode === 'markdown'
        ? 'tui.messages.configToolResultsMarkdown'
        : 'tui.messages.configToolResultsPlain',
    ),
  );
}

export function showCopyOnSelectPicker(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new CopyOnSelectSelectorComponent({
      currentValue: host.state.appState.copyOnSelect !== false,
      onSelect: (enabled) => {
        host.restoreEditor();
        void applyCopyOnSelectChoice(host, enabled);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

export async function applyCopyOnSelectChoice(
  host: Pick<SlashCommandHost, 'state' | 'setAppState' | 'showStatus'>,
  enabled: boolean,
): Promise<void> {
  if (enabled === (host.state.appState.copyOnSelect !== false)) {
    host.showStatus(
      t(
        enabled
          ? 'tui.messages.configCopyOnSelectAlreadyEnabled'
          : 'tui.messages.configCopyOnSelectAlreadyDisabled',
      ),
    );
    return;
  }

  try {
    await saveTuiConfig({ ...currentTuiConfig(host), copyOnSelect: enabled });
  } catch (error) {
    host.showStatus(
      t('tui.messages.configCopyOnSelectSaveFailed', { error: formatErrorMessage(error) }),
      'error',
    );
    return;
  }

  host.setAppState({ copyOnSelect: enabled });
  if (isViewportTUI(host.state.ui)) host.state.ui.setCopyOnSelect(enabled);
  host.showStatus(
    t(
      enabled
        ? 'tui.messages.configCopyOnSelectEnabled'
        : 'tui.messages.configCopyOnSelectDisabled',
    ),
  );
}

function showScrollSpeedPicker(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new ScrollSpeedSelectorComponent({
      currentValue: resolveWheelScrollLines(host.state.appState.wheelScrollLines),
      onSelect: (lines) => {
        host.restoreEditor();
        void applyScrollSpeedChoice(host, lines);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

export async function applyScrollSpeedChoice(
  host: Pick<SlashCommandHost, 'state' | 'setAppState' | 'showStatus'>,
  lines: WheelScrollLines,
): Promise<void> {
  const label = formatWheelScrollSpeedLabel(lines);
  if (lines === resolveWheelScrollLines(host.state.appState.wheelScrollLines)) {
    host.showStatus(t('tui.messages.configScrollSpeedAlready', { label }));
    return;
  }

  try {
    await saveTuiConfig({ ...currentTuiConfig(host), wheelScrollLines: lines });
  } catch (error) {
    host.showStatus(
      t('tui.messages.configScrollSpeedSaveFailed', { error: formatErrorMessage(error) }),
      'error',
    );
    return;
  }

  host.setAppState({ wheelScrollLines: lines });
  if (isViewportTUI(host.state.ui)) host.state.ui.setWheelScrollLines(lines);
  host.showStatus(t('tui.messages.configScrollSpeedSet', { label }), 'success');
}

export function showToolCallDensityPicker(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new ToolCallDensitySelectorComponent({
      current: host.state.appState.transcript,
      layout:
        host.state.dockContainer === undefined ? undefined : { maxBodyRows: DOCK_PREVIEW_ROWS },
      onSelect: (toolCallDensity) => {
        host.restoreEditor();
        void applyTranscriptConfigChoice(host, {
          ...host.state.appState.transcript,
          toolCallDensity,
        });
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

export function showThinkingDisplayPicker(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new ThinkingDisplaySelectorComponent({
      current: host.state.appState.transcript,
      layout:
        host.state.dockContainer === undefined ? undefined : { maxBodyRows: DOCK_PREVIEW_ROWS },
      onSelect: (thinking) => {
        host.restoreEditor();
        void applyTranscriptConfigChoice(host, {
          ...host.state.appState.transcript,
          thinking,
        });
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

export async function applyTranscriptConfigChoice(
  host: SlashCommandHost,
  transcript: TranscriptConfig,
): Promise<void> {
  const current = host.state.appState.transcript;
  if (
    transcript.toolCallDensity === current.toolCallDensity &&
    transcript.thinking === current.thinking
  ) {
    host.showStatus(t('tui.messages.configTranscriptUnchanged'));
    return;
  }
  try {
    await saveTuiConfig({
      ...currentTuiConfig(host),
      transcript,
    });
  } catch (error) {
    host.showStatus(
      t('tui.messages.configTranscriptSaveFailed', { error: formatErrorMessage(error) }),
      'error',
    );
    return;
  }
  host.setAppState({ transcript });
  applyTranscriptPresentation(host);
  host.track('transcript_display_settings', {
    tool_call_density: transcript.toolCallDensity,
    thinking: transcript.thinking,
    source: 'settings',
  });
  host.showStatus(t('tui.messages.configTranscriptUpdated'), 'success');
}

export function showTuiModePicker(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new TuiModeSelectorComponent({
      currentValue: host.state.appState.tuiMode ?? host.state.ui.mode,
      onSelect: (value) => {
        host.restoreEditor();
        void applyTuiModeChoice(host, value);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

type TuiModeHost = {
  readonly state: {
    readonly appState: Pick<SlashCommandHost['state']['appState'], 'tuiMode'>;
  };
  setAppState(patch: Pick<SlashCommandHost['state']['appState'], 'tuiMode'>): void;
  showStatus(msg: string, color?: string): void;
  showNotice(msg: string): void;
  switchTuiMode(mode: TuiMode): TuiModeSwitchResult;
  track?: SlashCommandHost['track'];
};

export function tuiModeOverrideNotice(
  resolution: TuiModeResolution,
  configuredMode?: TuiMode,
  source: 'settings' | 'reload' = 'settings',
): string | undefined {
  if (configuredMode === undefined || resolution.mode === configuredMode) {
    return undefined;
  }
  if (source === 'reload') {
    return t(
      resolution.overriddenByEnv
        ? 'tui.messages.configTuiModeEnvOverrideReloadNotice'
        : 'tui.messages.configTuiModeFallbackReloadNotice',
    );
  }
  return t(
    resolution.overriddenByEnv
      ? 'tui.messages.configTuiModeEnvOverrideNotice'
      : 'tui.messages.configTuiModeFallbackNotice',
  );
}

export async function applyTuiModeChoice(host: TuiModeHost, tuiMode: TuiMode): Promise<void> {
  const resolved = resolveTuiMode(tuiMode);
  const configChanged = tuiMode !== host.state.appState.tuiMode;
  if (configChanged) {
    try {
      await saveTuiConfig({
        ...currentTuiConfig(host as unknown as SlashCommandHost),
        tuiMode,
      });
    } catch (error) {
      host.showStatus(
        t('tui.messages.configTuiModeSaveFailed', { error: formatErrorMessage(error) }),
        'error',
      );
      return;
    }

    host.setAppState({ tuiMode });
    host.track?.('tui_mode_switch', { tui_mode: tuiMode });
  }

  const reportConfigStatus = (): void => {
    if (configChanged) {
      host.showStatus(
        t(
          tuiMode === 'fullscreen'
            ? 'tui.messages.configTuiModeSetFullscreen'
            : 'tui.messages.configTuiModeSetRegular',
        ),
        'success',
      );
    } else {
      host.showStatus(
        t(
          tuiMode === 'fullscreen'
            ? 'tui.messages.configTuiModeAlreadyFullscreen'
            : 'tui.messages.configTuiModeAlreadyRegular',
        ),
      );
    }
  };

  const overrideNotice = tuiModeOverrideNotice(resolved, tuiMode);
  if (overrideNotice !== undefined) {
    reportConfigStatus();
    host.showNotice(overrideNotice);
    return;
  }

  const switchResult = host.switchTuiMode(resolved.mode);
  switch (switchResult.status) {
    case 'switched':
      host.showStatus(
        t(
          configChanged
            ? tuiMode === 'fullscreen'
              ? 'tui.messages.configTuiModeSetFullscreen'
              : 'tui.messages.configTuiModeSetRegular'
            : tuiMode === 'fullscreen'
              ? 'tui.messages.configTuiModeSwitchedFullscreen'
              : 'tui.messages.configTuiModeSwitchedRegular',
        ),
        'success',
      );
      return;
    case 'unchanged':
      reportConfigStatus();
      return;
    case 'blocked':
      reportConfigStatus();
      host.showNotice(getTuiModeSwitchBlockedNotice());
      return;
  }
}

function showFollowUpBehaviorPicker(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new FollowUpBehaviorSelectorComponent({
      currentValue: resolveFollowUpBehavior(host.state.appState.followUpBehavior),
      ctrlEnterRecognized: isKittyProtocolActive(),
      onSelect: (value) => {
        host.restoreEditor();
        void applyFollowUpBehaviorChoice(host, value);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

type FollowUpBehaviorHost = {
  readonly state: {
    readonly appState: Pick<SlashCommandHost['state']['appState'], 'followUpBehavior'>;
  };
  setAppState(patch: Pick<SlashCommandHost['state']['appState'], 'followUpBehavior'>): void;
  showStatus(msg: string, color?: string): void;
};

export async function applyFollowUpBehaviorChoice(
  host: FollowUpBehaviorHost,
  followUpBehavior: FollowUpBehavior,
): Promise<void> {
  if (followUpBehavior === host.state.appState.followUpBehavior) {
    host.showStatus(t('tui.messages.configFollowUpBehaviorAlready', { value: followUpBehavior }));
    return;
  }

  try {
    await saveTuiConfig({
      ...currentTuiConfig(host as unknown as SlashCommandHost),
      followUpBehavior,
    });
  } catch (error) {
    host.showStatus(
      t('tui.messages.configFollowUpBehaviorSaveFailed', { error: formatErrorMessage(error) }),
      'error',
    );
    return;
  }

  host.setAppState({ followUpBehavior });
  host.showStatus(
    t('tui.messages.configFollowUpBehaviorSet', { value: followUpBehavior }),
    'success',
  );
}

export function showSettingsSelector(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new SettingsSelectorComponent({
      fullscreen: host.state.ui.mode === 'fullscreen',
      terminalRows: () => host.state.terminal.rows,
      onSelect: (value) => {
        handleSettingsSelection(host, value);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

function handleSettingsSelection(host: SlashCommandHost, value: SettingsSelection): void {
  host.restoreEditor();
  switch (value) {
    case 'model':
      void showModelPicker(host);
      return;
    case 'permission':
      showPermissionPicker(host);
      return;
    case 'theme':
      showThemeSettings(host, () => {
        showSettingsSelector(host);
      });
      return;
    case 'tuiMode':
      showTuiModePicker(host);
      return;
    case 'toolCallDensity':
      showToolCallDensityPicker(host);
      return;
    case 'thinking':
      showThinkingDisplayPicker(host);
      return;
    case 'copyOnSelect':
      showCopyOnSelectPicker(host);
      return;
    case 'scrollSpeed':
      showScrollSpeedPicker(host);
      return;
    case 'mermaid':
      showMermaidPreferencePicker(host);
      return;
    case 'toolResults':
      showToolResultMarkdownPreferencePicker(host);
      return;
    case 'editor':
      showEditorPicker(host);
      return;
    case 'followUpBehavior':
      showFollowUpBehaviorPicker(host);
      return;
    case 'experiments':
      void showExperimentsPanel(host);
      return;
    case 'language':
      showLocalePicker(host);
      return;
    case 'upgrade':
      showUpdatePreferencePicker(host);
      return;
    case 'usage':
      void showUsage(host);
      return;
    case 'advisor':
      void handleAdvisorCommand(host, '');
      return;
    case 'compaction':
      void showCompactionSettings(host).catch((error: unknown) => {
        host.showError(formatErrorMessage(error));
      });
      return;
    case 'edgeGuard':
      showEdgeGuardDirectory(host);
      return;
    case 'github_token':
      void handleGitHubTokenInput(host);
      return;
    case 'survey':
      showSurveyPreferencePicker(host);
      return;
  }
}

async function showCompactionSettings(host: SlashCommandHost): Promise<void> {
  const { loopControl } = await host.harness.getConfig({ reload: true });
  const turns = loopControl?.compactionTriggerTurns ?? 80;
  const percent = Number(((loopControl?.compactionTriggerRatio ?? 0.85) * 100).toFixed(10));
  const cancel = () => {
    host.restoreEditor();
  };
  host.mountEditorReplacement(
    new ChoicePickerComponent({
      title: t('tui.dialogs.settingsSelector.compaction'),
      currentValue: loopControl?.compactionTriggerMode ?? 'tokens',
      terminalRows: () => host.state.terminal.rows,
      options: [
        {
          value: 'tokens',
          label: `${t('tui.dialogs.compactionSettings.tokens')} · ${percent}%`,
          description: t('tui.dialogs.compactionSettings.ratioHint'),
        },
        {
          value: 'turns',
          label: `${t('tui.dialogs.compactionSettings.turns')} · ${turns}`,
          description: t('tui.dialogs.compactionSettings.turnsHint'),
        },
      ],
      onSelect: (mode) => {
        if (mode === 'turns' || mode === 'tokens') {
          editCompactionThreshold(host, mode, mode === 'turns' ? turns : percent);
        }
      },
      onCancel: cancel,
      onExitKey: cancel,
    }),
  );
}

function editCompactionThreshold(
  host: SlashCommandHost,
  mode: 'tokens' | 'turns',
  initial: number,
): void {
  const byTurns = mode === 'turns';
  const title = byTurns
    ? t('tui.dialogs.compactionSettings.turnsLabel')
    : t('tui.dialogs.compactionSettings.ratioLabel');
  const hint = byTurns
    ? t('tui.dialogs.compactionSettings.turnsHint')
    : t('tui.dialogs.compactionSettings.ratioHint');
  const error = byTurns
    ? t('tui.dialogs.compactionSettings.turnsError')
    : t('tui.dialogs.compactionSettings.ratioError');
  host.mountEditorReplacement(
    new ApiKeyInputDialogComponent(
      title,
      [hint],
      (result) => {
        host.restoreEditor();
        if (result.kind === 'cancel') return;
        const value = Number(result.value);
        const loopControl = byTurns
          ? { compactionTriggerMode: mode, compactionTriggerTurns: value }
          : { compactionTriggerMode: mode, compactionTriggerRatio: value / 100 };
        void (async () => {
          try {
            await host.harness.setConfig({ loopControl });
            host.showStatus(t('tui.dialogs.compactionSettings.saved'), 'success');
          } catch (error) {
            host.showError(formatErrorMessage(error));
          }
        })();
      },
      {
        title,
        mask: false,
        initialValue: String(initial),
        emptyHint: error,
        validate: (text) => {
          const value = Number(text);
          const valid = byTurns
            ? /^\d+$/.test(text) && Number.isSafeInteger(value) && value >= 1
            : /^\d+(\.\d+)?$/.test(text) && value >= 50 && value <= 99;
          return valid ? undefined : error;
        },
      },
    ),
  );
}

export function showEdgeGuardDirectory(host: SlashCommandHost): void {
  host.mountEditorReplacement(
    new EdgeGuardDirectoryComponent({
      terminalRows: () => host.state.terminal.rows,
      onSelect: (section) => {
        if (section === 'runtime') {
          void showEdgeRuntimePicker(host);
        } else if (section === 'guard') {
          void showEdgeGuardSubmenu(host);
        } else if (section === 'returnShaping') {
          void showReturnShapingSubmenu(host);
        } else {
          void showCopilotToolsSubmenu(host);
        }
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

async function readEdgeSection(host: SlashCommandHost): Promise<Record<string, unknown>> {
  const cfg = (await host.harness.getConfig({ reload: true })) as Record<string, unknown>;
  const edge = cfg['edge'];
  return typeof edge === 'object' && edge !== null ? { ...(edge as Record<string, unknown>) } : {};
}

async function saveEdgeSection(
  host: SlashCommandHost,
  patch: Record<string, unknown>,
): Promise<void> {
  const current = await readEdgeSection(host);
  await host.harness.setConfig({ edge: { ...current, ...patch } } as never);
  host.showStatus(t('tui.dialogs.edgeGuard.saved'), 'success');
}

async function showEdgeRuntimePicker(host: SlashCommandHost): Promise<void> {
  const edge = await readEdgeSection(host);
  const mode = typeof edge['mode'] === 'string' ? edge['mode'] : 'auto';
  const quant = typeof edge['quant'] === 'string' ? edge['quant'] : 'nvfp4';
  const enabled = edge['enabled'] !== false;
  const idleSec = Math.round(
    (typeof edge['idleUnloadMs'] === 'number' ? edge['idleUnloadMs'] : 600_000) / 1000,
  );
  const thresh =
    typeof edge['interferenceThreshold'] === 'number' ? edge['interferenceThreshold'] : 0.02;
  const modRow = (key: string, label: string) => ({
    value: `mod:${key}`,
    label: `${label}: ${edge[key] !== false ? 'ON' : 'OFF'}`,
  });
  host.mountEditorReplacement(
    new ChoicePickerComponent({
      title: t('tui.dialogs.edgeGuard.runtimeTitle'),
      options: [
        {
          value: 'toggleEnabled',
          label: `${t('tui.dialogs.edgeGuard.runtimeTitle')}: ${enabled ? 'ON' : 'OFF'}`,
        },
        {
          value: 'mode:auto',
          label: `${t('tui.dialogs.edgeGuard.runtimeModeLabel')}: auto${mode === 'auto' ? ' *' : ''}`,
        },
        {
          value: 'mode:native',
          label: `${t('tui.dialogs.edgeGuard.runtimeModeLabel')}: native${mode === 'native' ? ' *' : ''}`,
        },
        {
          value: 'mode:off',
          label: `${t('tui.dialogs.edgeGuard.runtimeModeLabel')}: off${mode === 'off' ? ' *' : ''}`,
        },
        {
          value: 'quant:nvfp4',
          label: `${t('tui.dialogs.edgeGuard.runtimeQuantLabel')}: nvfp4${quant === 'nvfp4' ? ' *' : ''}`,
        },
        {
          value: 'quant:q4k',
          label: `${t('tui.dialogs.edgeGuard.runtimeQuantLabel')}: q4k${quant === 'q4k' ? ' *' : ''}`,
        },
        {
          value: 'cycleIdle',
          label: `idleUnloadMs: ${idleSec}s (cycle 0/120/300/600/1800s)`,
        },
        {
          value: 'cycleThresh',
          label: `interferenceThreshold: ${thresh} (cycle 0.01/0.02/0.05/0.10)`,
        },
        modRow('guardian', 'Guardian (4B/NPU)'),
        modRow('goalJudge', 'GoalJudge (4B/NPU)'),
        modRow('visionDigest', 'VisionDigest (4B)'),
        modRow('toolSelect', 'ToolSelect (NPU)'),
        modRow('knowledgeLearner', 'KnowledgeLearner (4B)'),
        modRow('contextProjector', 'ContextProjector (4B)'),
      ],
      terminalRows: () => host.state.terminal.rows,
      onSelect: (value) => {
        void (async () => {
          if (value === 'toggleEnabled') {
            await saveEdgeSection(host, { enabled: !enabled });
          } else if (value.startsWith('mode:')) {
            await saveEdgeSection(host, { mode: value.slice(5) });
          } else if (value.startsWith('quant:')) {
            await saveEdgeSection(host, { quant: value.slice(6) });
          } else if (value === 'cycleIdle') {
            const presets = [0, 120, 300, 600, 1800];
            const next = presets[(presets.indexOf(idleSec) + 1) % presets.length] ?? 0;
            await saveEdgeSection(host, { idleUnloadMs: next * 1000 });
          } else if (value === 'cycleThresh') {
            const presets = [0.01, 0.02, 0.05, 0.1];
            const next = presets[(presets.indexOf(thresh) + 1) % presets.length] ?? 0.01;
            await saveEdgeSection(host, { interferenceThreshold: next });
          } else if (value.startsWith('mod:')) {
            const k = value.slice(4);
            await saveEdgeSection(host, { [k]: edge[k] === false });
          }
          await showEdgeRuntimePicker(host);
        })();
      },
      onCancel: () => {
        showEdgeGuardDirectory(host);
      },
    }),
  );
}

async function showEdgeGuardSubmenu(host: SlashCommandHost): Promise<void> {
  const cfg = (await host.harness.getConfig({ reload: true })) as Record<string, unknown>;
  const edge = await readEdgeSection(host);
  const cg =
    typeof cfg['completionGuard'] === 'object' && cfg['completionGuard'] !== null
      ? { ...(cfg['completionGuard'] as Record<string, unknown>) }
      : {};
  const guardMode = typeof edge['guardMode'] === 'string' ? edge['guardMode'] : 'shadow';
  const refinerEnabled = cg['refinerEnabled'] === true;
  const localRefiner = edge['localRefiner'] === true;
  const refinerModel = typeof cg['refinerModel'] === 'string' ? cg['refinerModel'] : '';
  host.mountEditorReplacement(
    new ChoicePickerComponent({
      title: t('tui.dialogs.edgeGuard.guardTitle'),
      options: [
        {
          value: 'settings',
          label: t('tui.dialogs.settingsSelector.completionGuard'),
          description: t('tui.dialogs.settingsSelector.completionGuardDesc'),
        },
        {
          value: 'toggleRefiner',
          label: `refinerEnabled: ${refinerEnabled ? 'ON' : 'OFF'}`,
        },
        {
          value: 'toggleLocalRefiner',
          label: `localRefiner (4B): ${localRefiner ? 'ON' : 'OFF'}`,
        },
        {
          value: 'editRefinerModel',
          label: `refinerModel: ${refinerModel.length > 0 ? refinerModel : '(follow main / 4B)'}`,
        },
        {
          value: 'gm:off',
          label: `${t('tui.dialogs.edgeGuard.edgeGuardModeLabel')}: off${guardMode === 'off' ? ' *' : ''}`,
        },
        {
          value: 'gm:shadow',
          label: `${t('tui.dialogs.edgeGuard.edgeGuardModeLabel')}: shadow${guardMode === 'shadow' ? ' *' : ''}`,
        },
        {
          value: 'gm:warn',
          label: `${t('tui.dialogs.edgeGuard.edgeGuardModeLabel')}: warn${guardMode === 'warn' ? ' *' : ''}`,
        },
        {
          value: 'gm:block',
          label: `${t('tui.dialogs.edgeGuard.edgeGuardModeLabel')}: block${guardMode === 'block' ? ' *' : ''}`,
        },
      ],
      terminalRows: () => host.state.terminal.rows,
      onSelect: (value) => {
        if (value === 'settings') {
          void showCompletionGuardSettingsPanel(host);
          return;
        }
        if (value === 'toggleRefiner') {
          void (async () => {
            await host.harness.setConfig({
              completionGuard: { ...cg, refinerEnabled: !refinerEnabled },
            } as never);
            host.showStatus(t('tui.dialogs.edgeGuard.saved'), 'success');
            await showEdgeGuardSubmenu(host);
          })();
          return;
        }
        if (value === 'toggleLocalRefiner') {
          void (async () => {
            await saveEdgeSection(host, { localRefiner: !localRefiner });
            await showEdgeGuardSubmenu(host);
          })();
          return;
        }
        if (value === 'editRefinerModel') {
          void (async () => {
            const next = await promptApiKey(host, 'refinerModel', [
              t('tui.dialogs.edgeGuard.refinerModelPrompt'),
            ]);
            if (next !== undefined) {
              const trimmed = next.trim();
              await host.harness.setConfig({
                completionGuard: {
                  ...cg,
                  refinerModel: trimmed.length > 0 ? trimmed : undefined,
                },
              } as never);
              host.showStatus(t('tui.dialogs.edgeGuard.saved'), 'success');
            }
            await showEdgeGuardSubmenu(host);
          })();
          return;
        }
        if (value.startsWith('gm:')) {
          void (async () => {
            await saveEdgeSection(host, { guardMode: value.slice(3) });
            await showEdgeGuardSubmenu(host);
          })();
        }
      },
      onCancel: () => {
        showEdgeGuardDirectory(host);
      },
    }),
  );
}

async function showReturnShapingSubmenu(host: SlashCommandHost): Promise<void> {
  const edge = await readEdgeSection(host);
  const enabled = edge['factCardDistill'] !== false;
  const probes = [
    ['anthropic', 'anthropic', 'claude-sonnet-4', 'anthropic'],
    ['minimax DeepSeek-Flash', 'minimax-cn-coding-plan', 'DeepSeek-Flash', 'anthropic'],
    ['gemini', 'google', 'gemini-2.5-pro', 'google-genai'],
    ['openai_reasoning', 'openai', 'o3-mini', 'openai'],
    ['kimi_reasoning', 'moonshot', 'kimi-k2', 'openai'],
    ['longcat', 'LongCat', 'LongCat-2.6-Flash-Preview', 'anthropic'],
  ] as const;
  host.mountEditorReplacement(
    new ChoicePickerComponent({
      title: t('tui.dialogs.edgeGuard.returnShapingTitle'),
      options: [
        {
          value: 'toggleFactCard',
          label: `${t('tui.dialogs.edgeGuard.factCardLabel')}: ${enabled ? 'ON' : 'OFF'}`,
        },
        ...probes.map(([label, provider, model, proto]) => {
          const caps = resolveProviderWireCapabilities(provider, model, proto);
          return {
            value: `info:${label}`,
            label: `${label}: prefill=${caps.allowPrefillThinking ? 'on' : 'off'} · ${caps.refinerInjectionChannel}`,
            description: `fold=${caps.thinkingFoldStrategy} · cache=${caps.cacheReadMultiplier}x/${caps.cacheWriteMultiplier}x`,
          };
        }),
      ],
      terminalRows: () => host.state.terminal.rows,
      onSelect: (value) => {
        if (value === 'toggleFactCard') {
          void (async () => {
            await saveEdgeSection(host, { factCardDistill: !enabled });
            await showReturnShapingSubmenu(host);
          })();
        }
      },
      onCancel: () => {
        showEdgeGuardDirectory(host);
      },
    }),
  );
}

async function showCopilotToolsSubmenu(host: SlashCommandHost): Promise<void> {
  const features = await host.harness.getExperimentalFeatures();
  const isOn = (id: string): boolean => features.find((f) => f.id === id)?.enabled === true;
  const toggleFlag = async (id: string): Promise<void> => {
    await host.harness.setConfig({ experimental: { cli: { [id]: !isOn(id) } } });
    const refreshed = await host.harness.getExperimentalFeatures();
    setExperimentalFeatures(refreshed);
    host.refreshSlashCommandAutocomplete();
    host.showStatus(t('tui.dialogs.edgeGuard.saved'), 'success');
    await showCopilotToolsSubmenu(host);
  };
  const cfg = (await host.harness.getConfig({ reload: true })) as Record<string, unknown>;
  const autoTitle = cfg['autoSessionTitle'] !== false;
  const predictionRaw = cfg['promptPrediction'];
  const predictionOn =
    typeof predictionRaw === 'object' && predictionRaw !== null && 'enabled' in predictionRaw
      ? (predictionRaw as { readonly enabled?: unknown }).enabled !== false
      : true;
  const autoReview =
    typeof cfg['autoReview'] === 'object' && cfg['autoReview'] !== null
      ? { ...(cfg['autoReview'] as Record<string, unknown>) }
      : {};
  const reviewer = autoReview['reviewer'] === 'edge_necessary' ? 'edge_necessary' : 'llm';
  const draftReview =
    typeof cfg['draftReview'] === 'object' && cfg['draftReview'] !== null
      ? { ...(cfg['draftReview'] as Record<string, unknown>) }
      : {};
  const drMin = Math.max(
    1,
    Math.round((typeof draftReview['timeoutMs'] === 'number' ? draftReview['timeoutMs'] : 1_200_000) / 60_000),
  );
  host.mountEditorReplacement(
    new ChoicePickerComponent({
      title: t('tui.dialogs.edgeGuard.copilotTitle'),
      options: [
        {
          value: 'flag:prompt_optimizer',
          label: `prompt_optimizer: ${isOn('prompt_optimizer') ? 'ON' : 'OFF'}`,
        },
        {
          value: 'editOptimizer',
          label: t('tui.dialogs.edgeGuard.promptOptimizerEdit'),
        },
        {
          value: 'togglePrediction',
          label: `prompt_prediction: ${predictionOn ? 'ON' : 'OFF'}`,
        },
        {
          value: 'flag:auto_review',
          label: `auto_review: ${isOn('auto_review') ? 'ON' : 'OFF'}`,
        },
        {
          value: 'cycleReviewer',
          label: `autoReview.reviewer: ${reviewer}`,
        },
        {
          value: 'flag:associative_memory',
          label: `associative_memory: ${isOn('associative_memory') ? 'ON' : 'OFF'}`,
        },
        {
          value: 'toggleTitle',
          label: `autoSessionTitle: ${autoTitle ? 'ON' : 'OFF'}`,
        },
        {
          value: 'cycleDrTimeout',
          label: `draftReview.timeout: ${drMin}m (cycle 5/10/20/60m)`,
        },
      ],
      terminalRows: () => host.state.terminal.rows,
      onSelect: (value) => {
        if (value === 'editOptimizer') {
          void showPromptOptimizerSettingsPanel(host);
        } else if (value === 'togglePrediction') {
          void (async () => {
            await host.harness.setConfig({ promptPrediction: { enabled: !predictionOn } });
            host.showStatus(t('tui.dialogs.edgeGuard.saved'), 'success');
            await showCopilotToolsSubmenu(host);
          })();
        } else if (value === 'toggleTitle') {
          void (async () => {
            await host.harness.setConfig({ autoSessionTitle: !autoTitle });
            host.showStatus(t('tui.dialogs.edgeGuard.saved'), 'success');
            await showCopilotToolsSubmenu(host);
          })();
        } else if (value === 'cycleReviewer') {
          void (async () => {
            const next = reviewer === 'llm' ? 'edge_necessary' : 'llm';
            await host.harness.setConfig({
              autoReview: { ...autoReview, reviewer: next },
            } as never);
            host.showStatus(t('tui.dialogs.edgeGuard.saved'), 'success');
            await showCopilotToolsSubmenu(host);
          })();
        } else if (value === 'cycleDrTimeout') {
          void (async () => {
            const presets = [5, 10, 20, 60];
            const next = presets[(presets.indexOf(drMin) + 1) % presets.length] ?? 5;
            await host.harness.setConfig({
              draftReview: { ...draftReview, timeoutMs: next * 60_000 },
            } as never);
            host.showStatus(t('tui.dialogs.edgeGuard.saved'), 'success');
            await showCopilotToolsSubmenu(host);
          })();
        } else if (value.startsWith('flag:')) {
          void toggleFlag(value.slice(5));
        }
      },
      onCancel: () => {
        showEdgeGuardDirectory(host);
      },
    }),
  );
}

async function handleGitHubTokenInput(host: SlashCommandHost): Promise<void> {
  const token = await promptApiKey(host, 'GitHub', [t('tui.messages.configGithubTokenInput')]);
  if (token === undefined) return;
  try {
    await host.harness.setConfig({ github: { token } });
    host.showStatus(t('tui.messages.configGithubTokenSaved'), 'success');
  } catch (error) {
    host.showError(
      t('tui.messages.configGithubTokenSaveFailed', { error: formatErrorMessage(error) }),
    );
  }
}
export async function showCompletionGuardSettingsPanel(host: SlashCommandHost): Promise<void> {
  const config = await host.harness.getConfig({ reload: true });
  const stored = config.completionGuard;
  const rawMode = typeof stored?.mode === 'string' ? stored.mode : 'msg_only';
  const mode: CompletionGuardModeChoice = (
    COMPLETION_GUARD_MODES as readonly string[]
  ).includes(rawMode)
    ? (rawMode)
    : 'msg_only';
  host.mountEditorReplacement(
    new CompletionGuardSettingsComponent({
      initial: {
        enabled: stored?.enabled === true,
        mode,
        injectHostVerifyResult: stored?.injectHostVerifyResult ?? true,
        proactiveCheckpoints: stored?.proactiveCheckpoints ?? true,
        rehydrateAfterCompaction: stored?.rehydrateAfterCompaction ?? true,
      },
      onSave: (settings) => {
        void saveCompletionGuardSettings(host, settings);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

export async function saveCompletionGuardSettings(
  host: SlashCommandHost,
  settings: CompletionGuardSettings,
): Promise<void> {
  try {
    const config = await host.harness.getConfig({ reload: true });
    await host.harness.setConfig({
      completionGuard: {
        ...config.completionGuard,
        enabled: settings.enabled,
        mode: settings.mode,
        injectHostVerifyResult: settings.injectHostVerifyResult,
        proactiveCheckpoints: settings.proactiveCheckpoints,
        rehydrateAfterCompaction: settings.rehydrateAfterCompaction,
      },
    });
    host.restoreEditor();
    host.showStatus(t('tui.dialogs.completionGuardSettings.saved'), 'success');
  } catch (error) {
    host.showError(formatErrorMessage(error));
  }
}

export async function showPromptOptimizerSettingsPanel(host: SlashCommandHost): Promise<void> {
  const config = await host.harness.getConfig({ reload: true });
  const stored = config.promptOptimizer;
  const alias = host.state.appState.model;
  const model = host.state.appState.availableModels[alias];
  const efforts =
    model === undefined
      ? (['off', 'low', 'medium', 'high'] as const).slice()
      : segmentsFor(effectiveModelForHost(host, model), false);
  host.mountEditorReplacement(
    new PromptOptimizerSettingsComponent({
      initial: {
        timeoutMs: typeof stored?.timeoutMs === 'number' ? stored.timeoutMs : undefined,
        effort: typeof stored?.effort === 'string' ? stored.effort : undefined,
      },
      efforts,
      onSave: (settings) => {
        void savePromptOptimizerSettings(host, settings);
      },
      onCancel: () => {
        host.restoreEditor();
      },
    }),
  );
}

export async function savePromptOptimizerSettings(
  host: SlashCommandHost,
  settings: PromptOptimizerSettings,
): Promise<void> {
  try {
    await host.harness.setConfig({
      promptOptimizer: {
        timeoutMs: settings.timeoutMs,
        effort: settings.effort,
      },
    });
    host.restoreEditor();
    host.showStatus(t('tui.dialogs.promptOptimizerSettings.saved'), 'success');
  } catch (error) {
    host.showError(formatErrorMessage(error));
  }
}
