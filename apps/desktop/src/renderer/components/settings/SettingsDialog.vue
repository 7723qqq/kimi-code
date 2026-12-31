<script setup lang="ts">
import {
  useActivityRunFolding,
  useCacheHintPreference,
  useExternalSessionSync,
  useInlineSlashTrigger,
  usePasteImageAutoMention,
  useRunningSendMode,
  useTurnFolding,
  type RunningSendMode,
  type SettingsHighlightKey,
} from '@moonshot-ai/app-client';
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import type { ColorScheme, FontScale } from '@moonshot-ai/app-client/client';
import { useConfirmDialog, useDebugContextOverlay } from '@moonshot-ai/app-client/composables';
import { useAccount, usePlugins } from '@moonshot-ai/app-client/composables';
import { useUpdateStatus, type UpdateCheckResult } from '@moonshot-ai/app-client/composables';
import {
  configStore,
  hostsStore,
  workspacesStore,
  modelsStore,
} from '@moonshot-ai/app-client/stores';
import { debugModeLockSource, downloadTraceLog, isDebugModeEnabled, setDebugModeEnabled } from '@moonshot-ai/app-client/trace';
import { useDialogFocus } from '@moonshot-ai/app-components';
import {
  BrowserTabTitleSetting,
  DefaultToolsSetting,
  FontSettingsPage,
  FontSettingsRow,
  GlobalAgentsMdSetting,
  useSettingsSubpage,
} from '@moonshot-ai/app-components';
import {
  EdgeGuardPanel,
  HostsPanel,
  McpPanel,
  PluginsPanel,
  ProvidersPanel,
  SuperAgentPanel,
  WorktreesPanel,
} from '@moonshot-ai/app-components';
import { saveDefaultOpenInTarget, useDefaultOpenInTarget } from '@moonshot-ai/app-components';
import { CompactionSettings, SecondaryModelSettings, SingleModelEffortPicker } from '@moonshot-ai/app-components';
import { PlanUpgradeCard } from '@moonshot-ai/app-components';
import type { FontTarget } from '@moonshot-ai/app-core';
import { useAppearance, useSessionMentions, useSidebarTabs } from '@moonshot-ai/app-core';
import {
  commitLevel,
  defaultThinkingLevelFor,
  effortLabel,
  modelThinkingAvailability,
  segmentsFor,
  thinkingLevelFromConfig,
  thinkingLevelToConfig,
} from '@moonshot-ai/app-core/lib';
import {
  groupModelsByProvider,
  logWarn,
  nativePath,
  workspaceRootKey,
} from '@moonshot-ai/app-core/lib';
import {
  copyTextToClipboard,
  formatShortcutText,
  hasDesktopBridge,
  isLinuxDesktop,
  isMacosDesktop,
  isRcLocation,
  prefersNativeTitleBar,
  providerDisplayName,
} from '@moonshot-ai/app-core/lib';
import {
  Avatar,
  Badge,
  Button,
  Dialog,
  Field,
  Icon,
  IconButton,
  Input,
  NumberInput,
  SegmentedControl,
  Select,
  Switch,
  Tooltip,
} from '@moonshot-ai/app-ui';
import { computed, nextTick, onMounted, onUnmounted, provide, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';

import type { ShortcutActionId } from '../../../shared/action-ids';
import type { BrowserSettingsSection } from '../../../shared/browser-data';
import { isSleepPreventionMode } from '../../../shared/prevent-sleep';
import { serverEndpointLabel } from '../../api/config';
import type { AppSession } from '../../api/types';
import type { ThinkingLevel } from '../../api/types';
import type {
  AppConfig,
  AppConfigPatch,
  AppModel,
  ManagedQuotaResult,
  ManagedUserInfo,
  SecondaryModelConfigPatch,
} from '../../api/types';
import { usePreventSystemSleep } from '../../composables/usePreventSystemSleep';
import { useRemoteControl } from '../../composables/useRemoteControl';
import { useRuntimeEnvironment } from '../../composables/useRuntimeEnvironment';
import { useTerminalScreenReader } from '../../composables/useTerminalScreenReader';
import { useVibrancy } from '../../composables/useVibrancy';
import { useWindowMode } from '../../composables/useWindowMode';
import {
  canSetDockIconChoice,
  useDockIconChoice,
  type DockIconChoice,
} from '../../lib/dockIconChoice';
import {
  canOpenInNative,
  listNativeOpenInApps,
  openInAppIcon,
  openTextFileInNative,
} from '../../lib/nativeOpenIn';
import { canPickWorkspaceDirectory, pickNativeFile } from '../../lib/nativeWorkspacePicker';
import { createRuntimeEnvironmentVersionTrigger } from '../../lib/runtimeEnvironment';
import { visibleSettingsTabs, type SettingsTab } from '../../lib/settingsTabs';
import { track } from '../../lib/track';
import BrowserSettingsTab from '../browser/BrowserSettingsTab.vue';
import BrandLogo from '../onboarding/BrandLogo.vue';
import TerminalSettings from './TerminalSettings.vue';
import RemoteControlPanel from '../remote-control/RemoteControlPanel.vue';
import DockIconPicker from './DockIconPicker.vue';
import LanguageSwitcher from './LanguageSwitcher.vue';
import PlanUsageCard from './PlanUsageCard.vue';
import QuotaResetCardsSection from './QuotaResetCardsSection.vue';
import QuotaResetHistoryPage from './QuotaResetHistoryPage.vue';
import RuntimeEnvironmentDialog from './RuntimeEnvironmentDialog.vue';
import { resolvedBinding } from '../../composables/useShortcuts';
import { SHORTCUT_ACTIONS } from '../../lib/keymap';
import { SETTINGS_SEARCH_ENTRIES, type SettingsSearchEntry } from './settingsSearchIndex';
import ShortcutsPanel from './ShortcutsPanel.vue';
import { useAppearanceDraft } from './useAppearanceDraft';
import { useQuotaResetCards } from '../../composables/useQuotaResetCards';

const { t, te, locale } = useI18n();
const providerCatalog = modelsStore();

const { vibrancy, setVibrancy } = useVibrancy();
const { preventSleepState, lidSleepStopped, setPreventSystemSleep, setPreventLidSleep } =
  usePreventSystemSleep();

const { sidebarTabs } = useSidebarTabs();
const { sessionMentions } = useSessionMentions();

const { turnFolding, setTurnFolding } = useTurnFolding();
const { activityRunFolding, setActivityRunFolding } = useActivityRunFolding();
const { pasteImageAutoMention, setPasteImageAutoMention } = usePasteImageAutoMention();
const { inlineSlashTrigger, setInlineSlashTrigger } = useInlineSlashTrigger();
const { cacheHintEnabled, setCacheHintEnabled } = useCacheHintPreference();
const { runningSendMode, setRunningSendMode } = useRunningSendMode();
const { externalSessionSyncEnabled, setExternalSessionSyncEnabled } = useExternalSessionSync();
const { terminalScreenReader, setTerminalScreenReader } = useTerminalScreenReader();

function onRunningSendModeChange(mode: RunningSendMode): void {
  setRunningSendMode(mode);
  track('settings_changed', { key: 'running-send-mode', value: mode, source_panel: 'settings' });
}

const betaMasterState = computed(() => configStore().experimentalBeta);
const betaMasterEnabled = computed(() => betaMasterState.value?.enabled === true);
const betaMasterLockedByEnv = computed(() => betaMasterState.value?.source === 'env');
const labProfilePending = computed(() => !desktopBridge && betaMasterState.value === null);

function findExperimentalFeature(id: string) {
  return configStore().experimentalFeatures.find((feature) => feature.id === id);
}

const contextInspectorFeature = computed(() => findExperimentalFeature('context_inspector'));
const contextInspectorToggleEnabled = computed(
  () =>
    contextInspectorFeature.value?.enabled ??
    configStore().experimentalFlags['context_inspector'] === true,
);
const contextInspectorLockedByEnv = computed(() => contextInspectorFeature.value?.source === 'env');
const contextInspectorLocked = computed(
  () => contextInspectorLockedByEnv.value || labProfilePending.value ||
    (contextInspectorFeature.value?.stage !== 'ga' && betaMasterLockedByEnv.value),
);

const predictionFeature = computed(() => findExperimentalFeature('prompt_prediction'));
const predictionEnabled = computed(
  () => predictionFeature.value?.enabled ?? configStore().experimentalFlags['prompt_prediction'] === true,
);
const predictionLocked = computed(
  () => labProfilePending.value || betaMasterLockedByEnv.value ||
    predictionFeature.value?.source === 'env' || predictionFeature.value?.source === 'master-env',
);

const notifyUserFeature = computed(() => findExperimentalFeature('notify_user'));
const notifyUserEnabled = computed(
  () => notifyUserFeature.value?.enabled ?? configStore().experimentalFlags['notify_user'] === true,
);
const notifyUserLockedByEnv = computed(() => notifyUserFeature.value?.source === 'env');
const notifyUserLocked = computed(() => notifyUserLockedByEnv.value || labProfilePending.value);

const sessionMentionsFeature = computed(() => findExperimentalFeature('session_mentions'));
const sessionMentionsToggleEnabled = computed(
  () => sessionMentionsFeature.value?.enabled ?? sessionMentions.value,
);
const sessionMentionsLockedByEnv = computed(() => sessionMentionsFeature.value?.source === 'env');
const sessionMentionsLocked = computed(
  () => sessionMentionsLockedByEnv.value || labProfilePending.value,
);

const sidebarTabsFeature = computed(() => findExperimentalFeature('sidebar_multi_tab'));
const sidebarTabsToggleEnabled = sidebarTabs;
const sidebarTabsLockedByEnv = computed(() => sidebarTabsFeature.value?.source === 'env');
const sidebarTabsLocked = computed(() => sidebarTabsLockedByEnv.value || labProfilePending.value);

const LAB_ROW_FLAG_IDS: ReadonlySet<string> = new Set([
  'context_inspector',
  'prompt_prediction',
  'prompt_optimizer',
  'associative_memory',
  'notify_user',
  'session_mentions',
  'sidebar_multi_tab',
  'tower',
  'auto_review',
]);

const otherExperimentalFeatures = computed(() =>
  configStore().experimentalFeatures.filter((feature) => !LAB_ROW_FLAG_IDS.has(feature.id)),
);

function isExperimentalFeatureLocked(feature: { source: string }): boolean {
  return (
    feature.source === 'env' || feature.source === 'master-env' || feature.source === 'beta-config'
  );
}

function experimentalFeatureTitle(feature: { id: string; title: string }): string {
  const key = `settings.lab.features.${feature.id}.title`;
  return te(key) ? t(key) : feature.title || feature.id;
}

function experimentalFeatureDescription(feature: { id: string; description: string }): string {
  const key = `settings.lab.features.${feature.id}.description`;
  return te(key) ? t(key) : feature.description;
}

async function onOtherExperimentalFeatureChange(id: string, on: boolean): Promise<void> {
  await configStore().setExperimentalFlag(id, on);
}

const towerFeature = computed(() => findExperimentalFeature('tower'));
const towerToggleEnabled = computed(
  () => towerFeature.value?.enabled ?? configStore().experimentalFlags['tower'] === true,
);
const towerLockedByEnv = computed(() => towerFeature.value?.source === 'env');
const towerLocked = computed(() => towerLockedByEnv.value || labProfilePending.value);

const autoReviewFeature = computed(() => findExperimentalFeature('auto_review'));
const autoReviewToggleEnabled = computed(
  () => autoReviewFeature.value?.enabled ?? configStore().experimentalFlags['auto_review'] === true,
);
const autoReviewLockedByEnv = computed(() => autoReviewFeature.value?.source === 'env');
const autoReviewLocked = computed(() => autoReviewLockedByEnv.value || labProfilePending.value);

const promptOptimizerFeature = computed(() => findExperimentalFeature('prompt_optimizer'));
const promptOptimizerToggleEnabled = computed(
  () =>
    promptOptimizerFeature.value?.enabled ??
    configStore().experimentalFlags['prompt_optimizer'] === true,
);
const promptOptimizerLockedByEnv = computed(() => promptOptimizerFeature.value?.source === 'env');
const promptOptimizerLocked = computed(
  () => promptOptimizerLockedByEnv.value || labProfilePending.value,
);
const promptOptimizerTitle = computed(() =>
  promptOptimizerFeature.value
    ? experimentalFeatureTitle(promptOptimizerFeature.value)
    : t('settings.lab.features.prompt_optimizer.title'),
);
const promptOptimizerDescription = computed(() =>
  promptOptimizerFeature.value
    ? experimentalFeatureDescription(promptOptimizerFeature.value)
    : t('settings.lab.features.prompt_optimizer.description'),
);

async function onPromptOptimizerChange(on: boolean): Promise<void> {
  await configStore().setExperimentalFlag('prompt_optimizer', on);
}

async function onBetaMasterChange(on: boolean): Promise<void> {
  if (on) {
    const confirmed = await confirm({
      title: t('settings.lab.enableAllBetaConfirmTitle'),
      message: t('settings.lab.enableAllBetaConfirmMessage'),
      confirmLabel: t('settings.lab.enableAllBetaConfirmAction'),
      variant: 'primary',
    });
    if (!confirmed) return;
  }
  if (await configStore().setBetaFeaturesEnabled(on)) {
    track('settings_changed', {
      key: 'beta-features',
      value: on ? 'on' : 'off',
      source_panel: 'settings',
    });
  }
}

async function onContextInspectorChange(on: boolean): Promise<void> {
  if (await configStore().setExperimentalFlag('context_inspector', on)) {
    track('settings_changed', {
      key: 'context-inspector',
      value: on ? 'on' : 'off',
      source_panel: 'settings',
    });
  }
}

async function onNotifyUserChange(on: boolean): Promise<void> {
  if (await configStore().setNotifyUserEnabled(on)) {
    track('settings_changed', {
      key: 'notify-user',
      value: on ? 'on' : 'off',
      source_panel: 'settings',
    });
  }
}

async function onSessionMentionsChange(on: boolean): Promise<void> {
  if (await configStore().setExperimentalFlag('session_mentions', on)) {
    track('settings_changed', {
      key: 'session-mentions',
      value: on ? 'on' : 'off',
      source_panel: 'settings',
    });
  }
}

async function onSidebarTabsChange(on: boolean): Promise<void> {
  if (await configStore().setExperimentalFlag('sidebar_multi_tab', on)) {
    track('settings_changed', {
      key: 'sidebar-multi-tab',
      value: on ? 'on' : 'off',
      source_panel: 'settings',
    });
  }
}

async function onTowerChange(on: boolean): Promise<void> {
  if (await configStore().setExperimentalFlag('tower', on)) {
    track('settings_changed', { key: 'tower', value: on ? 'on' : 'off', source_panel: 'settings' });
  }
}

async function onAutoReviewChange(on: boolean): Promise<void> {
  if (await configStore().setExperimentalFlag('auto_review', on)) {
    track('settings_changed', {
      key: 'auto-review',
      value: on ? 'on' : 'off',
      source_panel: 'settings',
    });
    if (on && showAutoReviewFallbackNotice.value) {
      void confirm({
        title: t('settings.lab.autoReviewFallbackNoticeTitle'),
        message: t('settings.lab.autoReviewFallbackNoticeMessage'),
        confirmLabel: t('settings.lab.autoReviewFallbackNoticeConfirm'),
        variant: 'primary',
        hideCancel: true,
      });
    }
  }
}

function onVibrancyChange(on: boolean): void {
  setVibrancy(on);
  track('settings_changed', {
    key: 'vibrancy',
    value: on ? 'on' : 'off',
    source_panel: 'settings',
  });
}

const preventSleepBusy = ref(false);
const preventSystemSleepFailed = ref(false);

async function onPreventSystemSleepChange(mode: string): Promise<void> {
  if (!isSleepPreventionMode(mode) || preventSleepBusy.value) return;
  preventSleepBusy.value = true;
  preventSystemSleepFailed.value = false;
  try {
    await setPreventSystemSleep(mode);
  } catch {
    preventSystemSleepFailed.value = true;
    return;
  } finally {
    preventSleepBusy.value = false;
  }
  track('settings_changed', { key: 'prevent-system-sleep', value: mode, source_panel: 'settings' });
}

const preventLidSleepFailed = ref(false);

const lidSettingsVisible = computed(() => preventSleepState.system !== 'allow-sleep');

const preventLidSleepHint = computed(() => {
  if (!preventSleepState.lidSupported) return t('settings.preventLidSleepUnsupported');
  if (preventLidSleepFailed.value || lidSleepStopped.value)
    return t('settings.preventLidSleepFailed');
  return t('settings.preventLidSleepDesc');
});

async function onPreventLidSleepChange(on: boolean): Promise<void> {
  if (preventSleepBusy.value) return;
  preventSleepBusy.value = true;
  preventLidSleepFailed.value = false;
  try {
    await setPreventLidSleep(on);
  } catch {
    preventLidSleepFailed.value = true;
    return;
  } finally {
    preventSleepBusy.value = false;
  }
  track('settings_changed', {
    key: 'prevent-lid-sleep',
    value: on ? 'on' : 'off',
    source_panel: 'settings',
  });
}

async function onPreventLidSleepRepair(): Promise<void> {
  if (preventSleepBusy.value) return;
  preventSleepBusy.value = true;
  preventLidSleepFailed.value = false;
  try {
    await setPreventLidSleep(preventSleepState.lid);
  } catch {
    preventLidSleepFailed.value = true;
  } finally {
    preventSleepBusy.value = false;
  }
}

const nativeTitleBar = ref(prefersNativeTitleBar);

function nativeTitleBarBridge():
  | { setLinuxNativeTitleBar?: (enabled: boolean) => Promise<{ status: string }> }
  | undefined {
  return (
    window as typeof window & {
      kimiDesktop?: { setLinuxNativeTitleBar?: (enabled: boolean) => Promise<{ status: string }> };
    }
  ).kimiDesktop;
}

async function onNativeTitleBarChange(on: boolean): Promise<void> {
  const bridge = nativeTitleBarBridge();
  if (on === nativeTitleBar.value || !bridge?.setLinuxNativeTitleBar) return;
  const ok = await confirm({
    title: t('settings.nativeTitleBarRestartTitle'),
    message: t('settings.nativeTitleBarRestartMessage'),
    confirmLabel: t('settings.nativeTitleBarRestartConfirm'),
  });
  if (!ok) return;
  const result = await bridge.setLinuxNativeTitleBar(on);
  if (result.status !== 'relaunching') return;
  nativeTitleBar.value = on;
  track('settings_changed', {
    key: 'native-title-bar',
    value: on ? 'on' : 'off',
    source_panel: 'settings',
  });
}

function onNotifyChange(on: boolean): void {
  emit('setNotify', on);
  track('settings_changed', {
    key: 'notifications',
    value: on ? 'on' : 'off',
    source_panel: 'settings',
  });
}

const props = defineProps<{
  colorScheme: ColorScheme;
  fontScale: FontScale;
  managedProviderStatus?: string | null;
  managedUserInfo?: ManagedUserInfo | null;
  onFetchUsage: () => Promise<ManagedQuotaResult>;
  notify: boolean;
  notifyPermission?: string;
  notifySound: boolean;
  config?: AppConfig | null;
  models?: AppModel[];
  configSaving?: boolean;
  /** Tab to open on (default 'general'); deep links like the onboarding
      custom-provider entry land on 'providers'. Read once at mount. */
  initialTab?: SettingsTab;
  highlightKey?: SettingsHighlightKey;
  initialBrowserSection?: BrowserSettingsSection;
  initialShortcutAction?: ShortcutActionId;
  initialPluginsView?: 'marketplace' | 'installed';
  initialPluginId?: string;
  serverVersion?: string;
}>();

const emit = defineEmits<{
  setColorScheme: [colorScheme: ColorScheme];
  setFontScale: [scale: FontScale];
  setNotify: [on: boolean];
  setNotifySound: [on: boolean];
  login: [];
  logout: [];
  updateConfig: [patch: AppConfigPatch];
  openBrowserUrl: [url: string];
  createProject: [hostId: string];
  close: [];
}>();

const signedIn = computed(() => props.managedProviderStatus === 'authenticated');
const effectiveConfig = computed(() => configStore().config ?? props.config ?? null);
const optimizerOptions = computed(() => [
  { value: '', label: t('settings.lab.promptOptimizerFollowMain') },
  { value: 'off', label: t('settings.lab.promptOptimizerEffortOff') },
  { value: 'on', label: t('settings.lab.promptOptimizerEffortOn') },
  ...['low', 'medium', 'high', 'xhigh', 'max'].map(value => ({ value, label: effortLabel(value) })),
]);
const optimizerEffortDraft = ref<string>();
const optimizerTimeoutDraft = ref<string>();
const optimizerEffort = computed(() => {
  const effort = optimizerEffortDraft.value ?? effectiveConfig.value?.promptOptimizer?.effort?.trim().toLowerCase();
  return optimizerOptions.value.find(option => option.value === effort)?.value ?? '';
});
const optimizerSeconds = computed(() => {
  const timeout = effectiveConfig.value?.promptOptimizer?.timeoutMs;
  return optimizerTimeoutDraft.value ?? (timeout === undefined ? '' : String(timeout / 1000));
});
const optimizerTimeoutInvalid = computed(() => {
  const seconds = optimizerSeconds.value.trim();
  if (seconds === '') return false;
  return !/^\d+(?:\.\d{1,3})?$/.test(seconds) || Number(seconds) < 10 || Number(seconds) > 3600;
});
const optimizerSaving = ref(false);
const optimizerSaved = ref<boolean>();
watch([optimizerEffortDraft, optimizerTimeoutDraft], () => { optimizerSaved.value = undefined; });

async function saveOptimizer(): Promise<void> {
  if (optimizerSaving.value || optimizerTimeoutInvalid.value || !effectiveConfig.value) return;
  optimizerSaving.value = true;
  optimizerSaved.value = undefined;
  try {
    const seconds = optimizerSeconds.value.trim();
    const saved = await configStore().setPromptOptimizerConfig({
      effort: optimizerEffort.value || undefined,
      timeoutMs: seconds === '' ? undefined : Math.round(Number(seconds) * 1000),
    });
    if (saved) {
      optimizerEffortDraft.value = undefined;
      optimizerTimeoutDraft.value = undefined;
      await nextTick();
    }
    optimizerSaved.value = saved;
  } finally {
    optimizerSaving.value = false;
  }
}

const hasConfiguredAutoReview = computed(() => {
  const model = effectiveConfig.value?.autoReview?.model;
  return typeof model === 'string' && model.trim().length > 0;
});
const showAutoReviewFallbackNotice = computed(
  () => !signedIn.value && !hasConfiguredAutoReview.value,
);
const rcMode = isRcLocation(window.location);

const accountName = computed(() => {
  if (!signedIn.value) return t('sidebar.notSignedIn');
  return props.managedUserInfo?.nickname || t('sidebar.defaultUserName');
});

const accountLevel = computed(() => props.managedUserInfo?.userLevelName?.trim() ?? '');

const accountSubtitle = computed(() =>
  signedIn.value ? t('settings.signedIn') : t('settings.signedOutHint'),
);

const activeTab = ref<SettingsTab>(
  props.initialTab ?? (props.highlightKey === 'running-send-mode' ? 'agent' : 'general'),
);
const runningSendRowRef = ref<HTMLElement | null>(null);
const highlightedSetting = ref<SettingsHighlightKey | null>(null);
let highlightTimer: ReturnType<typeof setTimeout> | null = null;

function clearHighlightTimer(): void {
  if (highlightTimer !== null) {
    clearTimeout(highlightTimer);
    highlightTimer = null;
  }
}

function prefersReducedMotion(): boolean {
  return (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  );
}

function triggerSettingHighlight(key: SettingsHighlightKey | undefined): void {
  clearHighlightTimer();
  if (!key) {
    highlightedSetting.value = null;
    return;
  }
  if (key === 'running-send-mode' && activeTab.value !== 'agent') {
    activeTab.value = 'agent';
  }
  highlightedSetting.value = key;
  void nextTick(() => {
    const el = key === 'running-send-mode' ? runningSendRowRef.value : null;
    el?.scrollIntoView?.({
      block: 'center',
      behavior: prefersReducedMotion() ? 'auto' : 'smooth',
    });
  });
  highlightTimer = setTimeout(() => {
    highlightedSetting.value = null;
    highlightTimer = null;
  }, 2200);
}

watch(
  () => props.highlightKey,
  (key) => {
    triggerSettingHighlight(key);
  },
);

const bodyScrolling = ref(false);
let bodyScrollHideTimer: ReturnType<typeof setTimeout> | null = null;

function onBodyScroll(): void {
  bodyScrolling.value = true;
  if (bodyScrollHideTimer) clearTimeout(bodyScrollHideTimer);
  bodyScrollHideTimer = setTimeout(() => {
    bodyScrolling.value = false;
    bodyScrollHideTimer = null;
  }, 900);
}

const {
  state: pluginsState,
  installedRows: installedPluginRows,
  probeSupport: probePluginSupport,
} = usePlugins();
const pluginUpdateCount = computed(
  () => installedPluginRows.value.filter((row) => row.updateAvailable).length,
);
const remoteControl = useRemoteControl();
onMounted(() => {
  void probePluginSupport();
});
const desktopBridge = hasDesktopBridge();
const visibleTabs = computed(() => visibleSettingsTabs(desktopBridge, pluginsState.unsupported));
watch(visibleTabs, (tabs) => {
  if (!tabs.some((item) => item.id === activeTab.value)) activeTab.value = 'general';
}, { immediate: true });

const USER_AGREEMENT_URL = 'https://www.kimi.com/user/agreement/modelUse?version=v2';
const PRIVACY_POLICY_URL = 'https://www.kimi.com/user/agreement/userPrivacy?version=v2';

function openAgreement(url: string): void {
  window.open(url, '_blank', 'noopener');
}
const permissionModes = ['manual', 'yolo', 'auto', 'unrestricted'] as const;
const permissionLabelKey: Record<(typeof permissionModes)[number], string> = {
  manual: 'status.permissionManual',
  auto: 'status.permissionAuto',
  yolo: 'status.permissionYolo',
  unrestricted: 'status.permissionUnrestricted',
};

const dialogRef = ref<HTMLElement | null>(null);
useDialogFocus(dialogRef);

const { isConfirmOpen, confirm } = useConfirmDialog();

function handleKeydown(e: KeyboardEvent): void {
  if (
    e.key === 'Escape' &&
    !e.isComposing &&
    !e.defaultPrevented &&
    !isConfirmOpen.value &&
    !remoteControl.conflictDialogOpen.value &&
    !runtimeEnvironmentOpen.value &&
    !dialogRef.value?.closest('[inert]')
  ) {
    e.stopPropagation();
    e.preventDefault();
    if (searchQuery.value) clearSearch();
    else void requestClose();
  }
}
onMounted(() => {
  document.addEventListener('keydown', handleKeydown);
  if (props.highlightKey) triggerSettingHighlight(props.highlightKey);
});
onUnmounted(() => {
  document.removeEventListener('keydown', handleKeydown);
  if (bodyScrollHideTimer) clearTimeout(bodyScrollHideTimer);
  clearHighlightTimer();
  clearSearchHit();
});

const openInAppOptions = ref<Array<{ value: string; label: string; icon?: string }> | null>(null);
const defaultOpenInApp = useDefaultOpenInTarget();

function onDefaultOpenInChange(appId: string): void {
  saveDefaultOpenInTarget(appId);
  track('settings_changed', {
    key: 'open-in-default',
    value: appId === '' ? 'auto' : appId,
    source_panel: 'settings',
  });
}

const openInSelectValue = computed(() => {
  const options = openInAppOptions.value ?? [];
  const current = defaultOpenInApp.value;
  return current !== null && options.some((o) => o.value === current)
    ? current
    : (options[0]?.value ?? '');
});

onMounted(async () => {
  if (!canOpenInNative()) return;
  const apps = await listNativeOpenInApps();
  if (apps.length === 0) return;
  openInAppOptions.value = apps.map((app) => ({
    value: app.id,
    label: app.label,
    icon: openInAppIcon(app.id) || undefined,
  }));
});

const dockIconChoice = useDockIconChoice();
const showDockIconRow = isMacosDesktop && canSetDockIconChoice();

function onDockIconChange(value: DockIconChoice): void {
  dockIconChoice.value = value;
  track('settings_changed', { key: 'dock-icon', value, source_panel: 'settings' });
}

function exportLog(): void {
  downloadTraceLog();
}

const appVersionText =
  typeof __KIMI_CLIENT_VERSION__ === 'string' && __KIMI_CLIENT_VERSION__.trim()
    ? __KIMI_CLIENT_VERSION__
    : '-';

const runtimeEnv = useRuntimeEnvironment();
const runtimeEnvironmentOpen = ref(false);

async function openRuntimeEnvironment(): Promise<void> {
  await runtimeEnv.refreshState();
  if (!runtimeEnv.available.value) return;
  runtimeEnvironmentOpen.value = true;
}

const onAppVersionClick = createRuntimeEnvironmentVersionTrigger(openRuntimeEnvironment);

const daemonEndpoint = serverEndpointLabel();
const copiedServerVersion = ref(false);
const copiedServerAddress = ref(false);

function copyServerVersion(): void {
  if (!props.serverVersion) return;
  void copyTextToClipboard(props.serverVersion).then((ok) => {
    if (!ok) return;
    copiedServerVersion.value = true;
    setTimeout(() => {
      copiedServerVersion.value = false;
    }, 1500);
  });
}

function copyServerAddress(): void {
  void copyTextToClipboard(daemonEndpoint).then((ok) => {
    if (!ok) return;
    copiedServerAddress.value = true;
    setTimeout(() => {
      copiedServerAddress.value = false;
    }, 1500);
  });
}

const updateTracker = useUpdateStatus();
const { debugContextVisible, setDebugContextVisible } = useDebugContextOverlay();
const checkingUpdate = ref(false);
const checkResult = ref<UpdateCheckResult | null>(null);

function onAutoDownloadChange(on: boolean): void {
  updateTracker.setAutoDownload(on, 'settings');
}

async function onCheckUpdate(): Promise<void> {
  if (checkingUpdate.value) return;
  checkingUpdate.value = true;
  checkResult.value = null;
  try {
    checkResult.value = await updateTracker.checkAndOpen();
  } finally {
    checkingUpdate.value = false;
  }
}

const checkResultText = computed(() => {
  const result = checkResult.value;
  if (result === null) return '';
  switch (result.outcome) {
    case 'available':
      if (updateTracker.status.value.state === 'downloaded') {
        return t('settings.updateCheckDownloaded', { version: result.version ?? '' });
      }
      if (updateTracker.status.value.state === 'downloading' || updateTracker.autoDownload.value) {
        return t('settings.updateCheckAvailableAuto', { version: result.version ?? '' });
      }
      return t('settings.updateCheckAvailable', { version: result.version ?? '' });
    case 'latest':
      return t('settings.updateCheckLatest');
    case 'unsupported':
      return t('settings.updateCheckUnsupported');
    case 'error':
      return t('settings.updateCheckFailed');
  }
});

type ModelOption = { id: string; label: string; provider: string };

const modelOptions = computed<ModelOption[]>(() => {
  const byId = new Map<string, ModelOption>();
  for (const model of props.models ?? []) {
    byId.set(model.id, {
      id: model.id,
      label: model.displayName ?? model.model ?? model.id,
      provider: model.provider,
    });
  }
  for (const [id, raw] of Object.entries(props.config?.models ?? {})) {
    if (byId.has(id)) continue;
    const provider = extractConfigModelProvider(raw);
    byId.set(id, {
      id,
      label: formatConfigModelLabel(id, raw, provider),
      provider: provider ?? id,
    });
  }
  return Array.from(byId.values());
});

const modelGroups = computed(() =>
  groupModelsByProvider(modelOptions.value, t, providerCatalog.providers),
);

const defaultModelSelectOptions = computed(() => {
  const options: Array<{ value: string; label: string; group?: string; disabled?: boolean }> =
    modelGroups.value.flatMap((group) =>
      group.options.map((model) => ({
        value: model.id,
        label: model.label,
        group: providerDisplayName(group.provider, t, providerCatalog.providers),
      })),
    );
  if (!props.config?.defaultModel) {
    options.unshift({ value: '', label: t('settings.noDefaultModel'), group: '', disabled: true });
  }
  return options;
});

const defaultPermissionMode = computed(() => {
  const mode = props.config?.defaultPermissionMode;
  return mode === 'auto' || mode === 'yolo' || mode === 'manual' || mode === 'unrestricted'
    ? mode
    : 'manual';
});

function extractConfigModelProvider(raw: unknown): string | undefined {
  if (!raw || typeof raw !== 'object') return undefined;
  const source = raw as Record<string, unknown>;
  const provider = typeof source['provider'] === 'string' ? source['provider'] : undefined;
  return provider;
}

function formatConfigModelLabel(id: string, raw: unknown, provider?: string): string {
  if (!raw || typeof raw !== 'object') return id;
  const source = raw as Record<string, unknown>;
  const model = typeof source['model'] === 'string' ? source['model'] : undefined;
  const resolvedProvider = provider ?? extractConfigModelProvider(raw);
  if (model && resolvedProvider)
    return `${id} (${providerDisplayName(resolvedProvider, t, providerCatalog.providers)}/${model})`;
  if (model) return `${id} (${model})`;
  return id;
}

function configBool(value: boolean | undefined): boolean {
  return value === true;
}

function setDefaultModel(value: string): void {
  if (!value || value === props.config?.defaultModel) return;
  emit('updateConfig', { defaultModel: value });
}

function setDefaultPermissionMode(mode: 'manual' | 'auto' | 'yolo' | 'unrestricted'): void {
  if (mode === defaultPermissionMode.value) return;
  emit('updateConfig', { defaultPermissionMode: mode });
}

const modelInfoById = computed(() =>
  Object.fromEntries((props.models ?? []).map((model) => [model.id, model])),
);

function updateSecondaryModel(patch: SecondaryModelConfigPatch | null): void {
  emit('updateConfig', { secondaryModel: patch });
}

const advisorEnabled = computed(() => props.config?.advisor?.enabled === true);
const advisorModel = computed(() => props.config?.advisor?.model ?? '');
const advisorEffort = computed(() => props.config?.advisor?.effort ?? '');

function setAdvisorEnabled(enabled: boolean): void {
  emit('updateConfig', {
    advisor: {
      enabled,
      model: advisorModel.value || (enabled ? props.config?.defaultModel : undefined) || undefined,
      effort: advisorEffort.value || undefined,
    },
  });
}

function setAdvisorSelection(value: { model: string | null; effort?: string }): void {
  const model = (value.model ?? '').trim();
  emit('updateConfig', {
    advisor: {
      enabled: model.length > 0,
      model: model || undefined,
      effort: value.effort || undefined,
    },
  });
}

type CompletionGuardModeValue =
  | 'prefill_thinking'
  | 'thinking_and_msg'
  | 'thinking_only'
  | 'msg_only'
  | 'observe'
  | 'off';

const completionGuardEnabled = computed(() => props.config?.completionGuard?.enabled === true);
const completionGuardMode = computed<CompletionGuardModeValue>(
  () => props.config?.completionGuard?.mode ?? 'prefill_thinking',
);
const completionGuardHostVerify = computed(
  () => props.config?.completionGuard?.injectHostVerifyResult ?? true,
);
const completionGuardProactive = computed(
  () => props.config?.completionGuard?.proactiveCheckpoints ?? true,
);
const completionGuardBlindWrite = computed(
  () => props.config?.completionGuard?.detectBlindWrite ?? true,
);
const completionGuardRehydrate = computed(
  () => props.config?.completionGuard?.rehydrateAfterCompaction ?? true,
);
const completionGuardMaxAttempts = computed(
  () => props.config?.completionGuard?.maxAttemptsPerItem ?? 3,
);
const completionGuardModeOptions = computed(() => [
  { value: 'prefill_thinking', label: t('settings.completionGuardModePrefill') },
  { value: 'thinking_and_msg', label: t('settings.completionGuardModeThinkingAndMsg') },
  { value: 'thinking_only', label: t('settings.completionGuardModeThinkingOnly') },
  { value: 'msg_only', label: t('settings.completionGuardModeMsgOnly') },
  { value: 'observe', label: t('settings.completionGuardModeObserve') },
  { value: 'off', label: t('settings.completionGuardModeOff') },
]);

function updateCompletionGuard(patch: Partial<NonNullable<AppConfig['completionGuard']>>): void {
  emit('updateConfig', {
    completionGuard: {
      ...props.config?.completionGuard,
      ...patch,
    },
  });
}

function setCompletionGuardMaxAttempts(value: number | string | null | undefined): void {
  if (typeof value === 'number' && Number.isInteger(value)) {
    updateCompletionGuard({ maxAttemptsPerItem: Math.min(10, Math.max(1, value)) });
  }
}

function toggleConfigBoolean(key: 'defaultPlanMode'): void {
  const current = props.config?.[key];
  emit('updateConfig', { [key]: !configBool(current) } as Partial<AppConfig>);
}

const defaultModelInfo = computed(() =>
  props.config?.defaultModel ? modelInfoById.value[props.config.defaultModel] : undefined,
);
const defaultThinkingAvailability = computed(() =>
  modelThinkingAvailability(defaultModelInfo.value),
);
const defaultThinkingSegments = computed(() => segmentsFor(defaultModelInfo.value));

function defaultThinkingLevel(): ThinkingLevel {
  return (
    thinkingLevelFromConfig(props.config?.thinking, defaultModelInfo.value) ??
    defaultThinkingLevelFor(defaultModelInfo.value)
  );
}

const activeDefaultThinkingSegment = computed(() => {
  const segs = defaultThinkingSegments.value;
  const level = defaultThinkingLevel();
  return segs.includes(level) ? level : '';
});

const defaultThinkingOptions = computed(() =>
  defaultThinkingSegments.value.map((seg) => ({ value: seg, label: effortLabel(seg) })),
);

function setDefaultThinkingSegment(draft: string): void {
  const level = commitLevel(defaultModelInfo.value, draft);
  emit('updateConfig', {
    thinking: thinkingLevelToConfig(level),
  } as Partial<AppConfig>);
}

function toggleTelemetry(): void {
  const enabled = props.config?.telemetry !== false;
  track('telemetry_consent_changed', { enabled: !enabled });
  emit('updateConfig', { telemetry: !enabled } as Partial<AppConfig>);
}

function setSessionRatingPrompts(enabled: boolean): void {
  emit('updateConfig', { disableFeedbackSurvey: !enabled } as Partial<AppConfig>);
}

const globalAgentsMdSettingRef = ref<InstanceType<typeof GlobalAgentsMdSetting> | null>(null);
const globalAgentsMdOpen = ref(false);
const defaultToolsSettingRef = ref<InstanceType<typeof DefaultToolsSetting> | null>(null);
const defaultToolsOpen = ref(false);

const appearanceDraft = useAppearanceDraft(props);
provide('terminal-font-preview', appearanceDraft.previewFont);
const { count: pendingCount, baseSize } = appearanceDraft;
const editorOpen = computed(() => globalAgentsMdOpen.value || defaultToolsOpen.value);
const activeTitle = computed(() => {
  const tab = visibleTabs.value.find((item) => item.id === activeTab.value);
  return t(tab?.labelKey ?? 'settings.tabs.general');
});
const tabsRef = ref<HTMLElement | null>(null);

function revealActiveTab(): void {
  tabsRef.value?.querySelector<HTMLElement>('[aria-current="page"]')
    ?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
}

async function setTab(tab: SettingsTab): Promise<boolean> {
  if (!visibleTabs.value.some((item) => item.id === tab)) return false;
  if (editorOpen.value && !(await confirmEditorDiscard())) return false;
  clearHighlightTimer();
  highlightedSetting.value = null;
  clearSearchHit();
  searchQuery.value = '';
  if (activeTab.value === tab) resetSubpages();
  activeTab.value = tab;
  if (bodyRef.value) bodyRef.value.scrollTop = 0;
  await nextTick();
  revealActiveTab();
  return true;
}

async function confirmEditorDiscard(): Promise<boolean> {
  if (globalAgentsMdOpen.value && !(await globalAgentsMdSettingRef.value?.confirmDiscard()))
    return false;
  if (defaultToolsOpen.value && !(await defaultToolsSettingRef.value?.confirmDiscard()))
    return false;
  return true;
}

async function confirmDiscard(): Promise<boolean> {
  if (!(await confirmEditorDiscard())) return false;
  if (pendingCount.value === 0) return true;
  const discard = await confirm({
    title: t('settings.appearanceDraft.discardTitle'),
    message: t('settings.appearanceDraft.discardMessage'),
    confirmLabel: t('settings.appearanceDraft.discard'),
    cancelLabel: t('settings.appearanceDraft.keep'),
    variant: 'danger',
    initialFocus: 'cancel',
  });
  if (discard) appearanceDraft.reset();
  return discard;
}

async function requestClose(): Promise<void> {
  if (await confirmDiscard()) emit('close');
}

async function openLogin(): Promise<void> {
  if (!pendingCount.value || await confirmDiscard()) emit('login');
}

async function openBrowserUrl(url: string): Promise<void> {
  if (!pendingCount.value || await confirmDiscard()) emit('openBrowserUrl', url);
}

async function createProject(hostId: string): Promise<void> {
  if (!pendingCount.value || await confirmDiscard()) emit('createProject', hostId);
}

function saveAppearance(): void {
  if (pendingCount.value === 0 || editorOpen.value) return;
  appearanceDraft.save(
    (scheme) => emit('setColorScheme', scheme),
    (scale) => emit('setFontScale', scale),
  );
  emit('close');
}

const bodyRef = ref<HTMLElement | null>(null);
const settingsSubpage = useSettingsSubpage<FontTarget | 'quotaResetHistory'>(() => bodyRef.value);
const fontPageTarget = computed<FontTarget | null>(() =>
  settingsSubpage.page.value === 'quotaResetHistory' ? null : settingsSubpage.page.value,
);
const quotaResetHistoryOpen = computed(() => settingsSubpage.page.value === 'quotaResetHistory');
function resetSubpages(): void {
  settingsSubpage.reset();
  globalAgentsMdSettingRef.value?.reset();
  defaultToolsSettingRef.value?.reset();
  clearSearchHit();
}
watch(activeTab, resetSubpages);
onMounted(revealActiveTab);

const searchQuery = ref('');
const searchInputRef = ref<HTMLInputElement | null>(null);
let searchHitTimer: ReturnType<typeof setTimeout> | null = null;
let searchHitElement: HTMLElement | null = null;

const compactionRef = ref<{ readonly byTurns: boolean } | null>(null);
const browserSection = ref(props.initialBrowserSection);
const browserSearchKey = ref(0);
const shortcutAction = ref(props.initialShortcutAction);
const shortcutSearchKey = ref(0);
let searchObserver: MutationObserver | undefined;

interface SettingsSearchHit {
  id: string;
  tab: SettingsTab;
  icon: (typeof visibleTabs.value)[number]['icon'];
  key?: string;
  section?: BrowserSettingsSection;
  shortcut?: ShortcutActionId;
  title: string;
  hint: string;
  prefix: boolean;
}

function normalizeSearch(value: string): string {
  return value.toLowerCase().replaceAll(/[\s+_.-]/g, '');
}

const searchActive = computed(() => normalizeSearch(searchQuery.value) !== '');
const searchDisabled = computed(() => settingsSubpage.page.value !== null || editorOpen.value);
watch(searchQuery, () => {
  clearSearchHit();
  if (bodyRef.value) bodyRef.value.scrollTop = 0;
}, { flush: 'sync' });

function available(entry: SettingsSearchEntry): boolean {
  if (entry.tab === 'agent' && !props.config && ![
    'settings.composerSection', 'settings.messageFolding', 'settings.customInstructionsSection',
  ].includes(entry.groupKey ?? '') && entry.key !== 'tools') return false;
  switch (entry.key) {
    case 'compressRatio': return compactionRef.value?.byTurns === false;
    case 'compressTurns': return compactionRef.value?.byTurns === true;
    case 'sleepMode':
    case 'screenReader':
    case 'terminalFont': return desktopBridge;
    case 'preventLid': return desktopBridge && lidSettingsVisible.value;
    case 'browserTabTitle':
    case 'serverAddress': return !desktopBridge;
    case 'checkUpdate': return updateTracker.canCheck;
    case 'autoDownloadUpdate': return updateTracker.canToggleAutoDownload;
    case 'debugContext': return isDebugModeEnabled();
    case 'editor': return openInAppOptions.value !== null;
    case 'nativeTitleBar': return isLinuxDesktop;
    case 'vibrancy': return isMacosDesktop;
    case 'appIcon': return showDockIconRow;
    case 'betaMaster': return betaMasterState.value !== null;
    case 'telemetry':
    case 'ratingPrompt': return Boolean(props.config);
    default: return true;
  }
}

const searchHits = computed<SettingsSearchHit[]>(() => {
  const query = normalizeSearch(searchQuery.value);
  if (query === '') return [];
  const hits: SettingsSearchHit[] = [];
  for (const tab of visibleTabs.value) {
    const tabTitle = t(tab.labelKey);
    const add = (
      id: string, title: string, hint: string, keywords: string,
      key?: string, section?: BrowserSettingsSection, shortcut?: ShortcutActionId,
    ): void => {
      if (!normalizeSearch(`${title}${keywords}${key ?? ''}`).includes(query)) return;
      hits.push({ id, tab: tab.id, icon: tab.icon, key, title, hint, section, shortcut,
        prefix: normalizeSearch(title).startsWith(query) });
    };
    add(`tab:${tab.id}`, tabTitle, t('settings.search.category'), tab.id);
    for (const entry of SETTINGS_SEARCH_ENTRIES) {
      if (entry.tab !== tab.id || !available(entry)) continue;
      const group = entry.groupKey ? t(entry.groupKey) : '';
      const hintKey = `${entry.labelKey}Hint`;
      const hint = te(hintKey) ? t(hintKey) : '';
      const aliases = entry.key === 'scheme'
        ? [t('settings.search.theme'), t('theme.light'), t('theme.dark'), t('theme.system')].join(' ')
        : entry.key === 'compressMode' ? `${t('settings.compactionByTokens')} ${t('settings.compactionByTurns')}` : '';
      add(`item:${entry.tab}:${entry.key ?? entry.labelKey}`, t(entry.labelKey),
        group ? `${tabTitle} · ${group}` : tabTitle,
        `${group} ${entry.labelKey} ${hint} ${aliases}`, entry.key, entry.section);
    }
    if (tab.id === 'lab') {
      for (const feature of otherExperimentalFeatures.value) {
        add(`lab:${feature.id}`, experimentalFeatureTitle(feature), tabTitle,
          experimentalFeatureDescription(feature), `feature:${feature.id}`);
      }
    }
    if (tab.id === 'shortcuts') {
      for (const action of SHORTCUT_ACTIONS) {
        const binding = resolvedBinding(action.id);
        const keys = binding ? formatShortcutText(binding).join(' ') : '';
        add(`shortcut:${action.id}`, t(action.labelKey), keys ? `${tabTitle} · ${keys}` : tabTitle,
          `${t(action.descKey)} ${keys}`, `shortcut:${action.id}`, undefined, action.id);
      }
    }
  }
  hits.sort((a, b) => Number(b.prefix) - Number(a.prefix));
  return hits;
});

function clearSearchHit(): void {
  searchObserver?.disconnect();
  searchObserver = undefined;
  if (searchHitTimer !== null) {
    clearTimeout(searchHitTimer);
    searchHitTimer = null;
  }
  if (searchHitElement) {
    searchHitElement.classList.remove('pf-hit');
    delete searchHitElement.dataset.hit;
    searchHitElement = null;
  }
}

function findSettingElement(hit: SettingsSearchHit): HTMLElement | undefined {
  const panel = bodyRef.value?.querySelectorAll<HTMLElement>(':scope > .panel');
  const active = panel && Array.from(panel).find((el) => el.style.display !== 'none');
  if (!active) return;
  if (hit.section) return active.querySelector<HTMLElement>('.bsp-nav [aria-selected="true"]') ?? undefined;
  if (hit.key) {
    const controls = active.querySelectorAll<HTMLElement>('[data-pf], [data-pf-num], [data-settings-subpage-origin]');
    const match = Array.from(controls).find((el) =>
      [el.dataset['pf'], el.dataset['pfNum'], el.dataset['settingsSubpageOrigin']].includes(hit.key));
    if (match) return match.closest<HTMLElement>('.row, .sc-row') ?? match;
  }
  // Shared panels may have no data-pf key. Compare the label, not its hint,
  // and scope the lookup to the active panel (v-show keeps other panels mounted).
  for (const row of active.querySelectorAll<HTMLElement>('.row')) {
    const label = row.querySelector('.rlabel, .settings-row-label');
    if (label?.firstChild?.textContent?.trim() === hit.title) return row;
  }
}

async function openSearchHit(hit: SettingsSearchHit): Promise<void> {
  if (hit.tab === 'browser') {
    browserSection.value = hit.section ?? 'settings';
    browserSearchKey.value++;
  }
  if (hit.tab === 'shortcuts') {
    shortcutAction.value = hit.shortcut;
    shortcutSearchKey.value++;
  }
  if (!(await setTab(hit.tab)) || !bodyRef.value || searchActive.value || hit.tab !== activeTab.value) return;
  const body = bodyRef.value;
  body.focus({ preventScroll: true });
  if (hit.id.startsWith('tab:')) return;
  function highlight(): boolean {
    const el = findSettingElement(hit);
    if (!el) return false;
    clearSearchHit();
    searchHitElement = el;
    el.classList.add('pf-hit');
    el.dataset['hit'] = hit.key ?? hit.id;
    el.scrollIntoView?.({ block: 'center', behavior: prefersReducedMotion() ? 'auto' : 'smooth' });
    const focusable = 'button:enabled, input:enabled, select:enabled, textarea:enabled, [tabindex="0"]';
    const control = el.matches(focusable) ? el : el.querySelector<HTMLElement>(focusable);
    if (document.activeElement === body) control?.focus({ preventScroll: true });
    searchHitTimer = setTimeout(clearSearchHit, 2200);
    return true;
  }
  // Browser preferences load asynchronously over IPC. Stop observing on the
  // first match, on navigation, or if the host never returns a snapshot.
  if (!highlight() && hit.tab === 'browser') {
    searchObserver = new MutationObserver(highlight);
    searchObserver.observe(body, { childList: true, subtree: true });
    searchHitTimer = setTimeout(clearSearchHit, 5000);
  }
}

function onTabKeydown(event: KeyboardEvent): void {
  if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey || !tabsRef.value) return;
  const tabs = Array.from(tabsRef.value.querySelectorAll<HTMLButtonElement>('[role="tab"]'));
  const index = tabs.findIndex((tab) => tab === event.target);
  if (index < 0) return;
  let next = index;
  switch (event.key) {
    case 'Home': next = 0; break;
    case 'End': next = tabs.length - 1; break;
    case 'ArrowUp':
    case 'ArrowLeft': next = (index + tabs.length - 1) % tabs.length; break;
    case 'ArrowDown':
    case 'ArrowRight': next = (index + 1) % tabs.length; break;
    default: return;
  }
  event.preventDefault();
  tabs[next]?.focus();
  tabs[next]?.click();
}

function onSearchEnter(event: KeyboardEvent): void {
  if (event.isComposing) return;
  const first = searchHits.value[0];
  if (first) void openSearchHit(first);
}

function clearSearch(): void {
  searchQuery.value = '';
  searchInputRef.value?.focus();
}

const client = useKimiWebClient();
const { mermaidEnabled, setMermaidEnabled, diffTint, setDiffTint } = useAppearance();
const { mode: windowMode, setMode: setWindowMode } = useWindowMode();
const githubToken = ref('');
const githubSaving = ref(false);

async function saveGitHubToken(): Promise<void> {
  const token = githubToken.value.trim();
  if (token === '') return;
  githubSaving.value = true;
  try {
    await client.updateConfig({ github: { token } });
    githubToken.value = '';
    client.notify({ severity: 'info', title: t('settings.githubTokenSaved') });
  } catch (error) {
    client.notify({
      severity: 'warning',
      title: t('settings.githubTokenFailed', {
        message: error instanceof Error ? error.message : String(error),
      }),
    });
  } finally {
    githubSaving.value = false;
  }
}

const showPlanUpgrade = computed(() => signedIn.value && client.managedMembership.value === 'free');
const planUsageCardRef = ref<InstanceType<typeof PlanUsageCard> | null>(null);
const quotaResetPlanUnsupported = computed(
  () => showPlanUpgrade.value || planUsageCardRef.value?.isFreeAccountError === true,
);
const quotaResetAccountKey = computed(
  () => `${props.managedUserInfo?.userId ?? ''}:${props.managedUserInfo?.workspaceName ?? ''}`,
);
const account = useAccount();
const quotaResetCards = useQuotaResetCards({
  api: account,
  signedIn,
  active: computed(() => activeTab.value === 'account'),
  locale,
  accountKey: quotaResetAccountKey,
  t,
  onQuotaChanged: async () => {
    if (!showPlanUpgrade.value) {
      await planUsageCardRef.value?.reload();
    }
  },
});

const archivedItems = ref<AppSession[]>([]);
const archivedLoading = ref(false);
const archivedLoaded = ref(false);
const archiveQuery = ref('');
const archiveWsFilter = ref<string>('all');
const archiveSort = ref<'archived-desc' | 'created-desc' | 'name-asc'>('archived-desc');

async function loadAllArchived(): Promise<void> {
  if (archivedLoading.value || archivedLoaded.value) return;
  archivedLoading.value = true;
  try {
    archivedItems.value = await client.loadArchivedSessions();
    archivedLoaded.value = true;
  } catch (err) {
    logWarn('loadAllArchived failed', err);
  } finally {
    archivedLoading.value = false;
  }
}

watch(
  activeTab,
  (tab) => {
    if (tab === 'archived' && !archivedLoaded.value) {
      void loadAllArchived();
    }
  },
  { immediate: true },
);

function archiveWorkspaceOf(session: AppSession): { id: string; label: string; path?: string } {
  const id = workspacesStore().workspaceIdForSession(session);
  const workspace = workspacesStore().workspaces.find((w) => w.id === id);
  if (workspace === undefined)
    return { id: workspaceRootKey(session.cwd), label: nativePath(session.cwd) };
  const shortPath =
    workspacesStore().workspaceById.get(id)?.shortPath ?? nativePath(workspace.root);
  return {
    id,
    label: workspace.name,
    path: hostsStore().workspacePathLabel({ shortPath, hostId: workspace.hostId }, t),
  };
}

const archiveWorkspaces = computed(() => {
  const workspaces = new Map(
    archivedItems.value.map(archiveWorkspaceOf).map((workspace) => [workspace.id, workspace]),
  );
  return Array.from(workspaces.values(), ({ id, label, path }) => ({
    value: id,
    label,
    description: path,
  })).sort((a, b) => a.label.localeCompare(b.label));
});
const archiveWorkspaceSelectOptions = computed(() => [
  { value: 'all', label: t('settings.archivedAllWorkspaces') },
  ...archiveWorkspaces.value,
]);

const filteredArchived = computed<AppSession[]>(() => {
  const q = archiveQuery.value.trim().toLowerCase();
  let rows = archivedItems.value.filter(
    (s) => s.archived === true && !client.isSessionDeleted(s.id),
  );
  if (archiveWsFilter.value !== 'all') {
    rows = rows.filter((s) => archiveWorkspaceOf(s).id === archiveWsFilter.value);
  }
  if (q) rows = rows.filter((s) => s.title.toLowerCase().includes(q));
  rows = rows.slice();
  if (archiveSort.value === 'archived-desc') {
    rows.sort((a, b) => (b.archivedAt ?? b.updatedAt).localeCompare(a.archivedAt ?? a.updatedAt));
  } else if (archiveSort.value === 'created-desc') {
    rows.sort((a, b) => b.createdAt.localeCompare(a.createdAt));
  } else {
    rows.sort((a, b) => a.title.localeCompare(b.title, 'zh'));
  }
  return rows;
});

const groupedArchived = computed<
  { id: string; label: string; path?: string; items: AppSession[] }[]
>(() => {
  const map = new Map<string, { id: string; label: string; path?: string; items: AppSession[] }>();
  for (const s of filteredArchived.value) {
    const workspace = archiveWorkspaceOf(s);
    const group = map.get(workspace.id) ?? { ...workspace, items: [] };
    group.items.push(s);
    map.set(workspace.id, group);
  }
  return Array.from(map.values());
});

async function onRestore(id: string): Promise<void> {
  const ok = await client.restoreSession(id);
  if (ok) {
    archivedItems.value = archivedItems.value.filter((s) => s.id !== id);
  }
}

async function onDeleteArchived(s: AppSession): Promise<void> {
  await client.deleteSessionWithToast(s.id, { title: s.title, worktree: s.worktree });
  if (client.isSessionDeleted(s.id)) {
    archivedItems.value = archivedItems.value.filter((x) => x.id !== s.id);
  }
}

function openWorktreeSession(sessionId: string): void {
  emit('close');
  void client.selectSession(sessionId);
}

function archiveTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const pad = (n: number): string => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

defineExpose({ confirmDiscard });
</script>

<template>
  <Dialog
    :open="true"
    :close-on-esc="false"
    forward-esc
    :aria-label="t('settings.title')"
    size="xl"
    height="fixed"
    :panel-class="'settings-dialog'"
    :panel-style="
      settingsSubpage.fitHeight.value === null
        ? undefined
        : { height: `${settingsSubpage.fitHeight.value}px` }
    "
    :padded="false"
    hide-close
    level="grouped"
    @close="requestClose"
  >
    <template #head>
      <h1 class="settings-dialog-title" data-testid="dialogTitle">{{ t('settings.title') }}</h1>
      <IconButton
        size="sm"
        class="settings-close"
        :label="t('settings.close')"
        :tooltip="t('settings.close')"
        @click="requestClose"
      >
        <Icon name="close" size="md" />
      </IconButton>
    </template>
    <div ref="dialogRef" class="sd" data-testid="preferences">
      <aside class="settings-tabs">
        <div class="pf-tools">
          <div class="pf-search" :class="{ 'is-disabled': searchDisabled }">
            <Icon name="search" size="sm" class="pf-search-icon" data-testid="pfSearchIcon" aria-hidden="true" />
            <input
              ref="searchInputRef"
              v-model="searchQuery"
              type="text"
              role="searchbox"
              inputmode="search"
              autocomplete="off"
              data-testid="pfSearch"
              :placeholder="t('settings.search.placeholder')"
              :aria-label="t('settings.search.placeholder')"
              :disabled="searchDisabled"
              @keydown.enter="onSearchEnter"
            />
            <button
              v-if="searchQuery !== ''"
              type="button"
              class="pf-search-clear"
              data-testid="pfClear"
              :aria-label="t('settings.search.clear')"
              @click="clearSearch"
            >
              <Icon name="close" size="sm" aria-hidden="true" />
            </button>
          </div>
        </div>
        <nav
          ref="tabsRef"
          class="settings-tab-list"
          role="tablist"
          data-testid="pfTabs"
          :aria-label="t('settings.title')"
          @keydown="onTabKeydown"
        >
          <button
            v-for="tb in visibleTabs"
            :key="tb.id"
            type="button"
            class="tab"
            role="tab"
            aria-controls="pfPanel"
            :data-pf-go="tb.id"
            :data-testid="tb.id === 'archived' ? 'pfArchive' : undefined"
            :tabindex="activeTab === tb.id ? 0 : -1"
            :aria-selected="!searchActive && activeTab === tb.id"
            :aria-current="!searchActive && activeTab === tb.id ? 'page' : undefined"
            :class="{ on: !searchActive && activeTab === tb.id }"
            @click="setTab(tb.id)"
          >
            <Icon :name="tb.icon" size="md" />
            <span class="tab-label">{{ t(tb.labelKey) }}</span>
            <Badge
              v-if="tb.id === 'plugins' && pluginUpdateCount > 0"
              size="sm"
              variant="info"
              class="tab-badge"
            >
              {{ pluginUpdateCount }}
            </Badge>
          </button>
        </nav>
      </aside>

      <section class="settings-region">
        <header v-show="!searchActive" class="settings-region-header" />
        <div
          id="pfPanel"
          ref="bodyRef"
          class="body settings-scroll"
          :class="{ scrolling: bodyScrolling, searching: searchActive }"
          role="tabpanel"
          tabindex="-1"
          data-testid="pfPanel"
          :aria-label="searchActive ? t('settings.search.results', { count: searchHits.length }) : activeTitle"
          @scroll="onBodyScroll"
        >
          <h2 v-if="!searchActive && !searchDisabled" class="settings-category-title">{{ activeTitle }}</h2>
          <div v-if="searchActive" class="search-results">
            <h2 class="settings-category-title search-results-title" role="status">
              {{ t('settings.search.results', { count: searchHits.length }) }}
            </h2>
            <button
              v-for="hit in searchHits"
              :key="hit.id"
              type="button"
              class="pf-match"
              :data-pf-go="hit.tab"
              :data-hit="hit.key"
              @click="void openSearchHit(hit)"
            >
              <Icon :name="hit.icon" size="md" aria-hidden="true" />
              <span class="grow">
                {{ hit.title }}
                <small>{{ hit.hint }}</small>
              </span>
              <Icon name="arrow-right" size="sm" aria-hidden="true" />
            </button>
            <div v-if="searchHits.length === 0" class="search-empty">
              {{ t('settings.search.empty') }}
            </div>
          </div>
          <section v-show="activeTab === 'general'" class="panel">
            <FontSettingsPage
              v-if="fontPageTarget"
              :key="fontPageTarget"
              :target="fontPageTarget"
              :preview="appearanceDraft.previewFont"
              @back="settingsSubpage.back()"
            />
            <div v-show="!fontPageTarget" class="panel-sections">
              <section class="sec">
                <h3 class="sec-title">{{ t('settings.appearanceAndFonts') }}</h3>
                <div class="settings-group">
                  <div class="row">
                    <span class="rlabel">
                      {{ t('theme.colorSchemeLabel') }}
                      <span class="hint">{{ t('settings.colorSchemeHint') }}</span>
                    </span>
                    <SegmentedControl
                      data-pf="scheme"
                      :model-value="appearanceDraft.scheme.draft.value"
                      :aria-label="t('theme.colorSchemeLabel')"
                      :options="[
                        { value: 'light', label: t('theme.light'), icon: 'light-mode' },
                        { value: 'dark', label: t('theme.dark'), icon: 'dark-mode' },
                        { value: 'system', label: t('theme.system') },
                      ]"
                      @update:model-value="appearanceDraft.scheme.preview($event as ColorScheme)"
                    />
                  </div>
                  <div class="row font-size-row">
                    <span class="rlabel">
                      {{ t('settings.uiFontSize') }}
                      <span class="hint">{{ t('settings.uiFontSizeHint') }}</span>
                    </span>
                    <SegmentedControl
                      data-pf="font"
                      :model-value="appearanceDraft.scale.draft.value"
                      :options="[
                        { value: 'small', label: t('settings.uiFontSizeSmall') },
                        { value: 'medium', label: t('settings.uiFontSizeMedium') },
                        { value: 'large', label: t('settings.uiFontSizeLarge') },
                        { value: 'xlarge', label: t('settings.uiFontSizeXlarge') },
                      ]"
                      :aria-label="t('settings.uiFontSize')"
                      @update:model-value="appearanceDraft.scale.preview($event as FontScale)"
                    />
                  </div>
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.motion') }}
                      <span class="hint">{{ t('settings.motionHint') }}</span>
                    </span>
                    <SegmentedControl
                      data-pf="motion"
                      :model-value="appearanceDraft.motion.draft.value"
                      :aria-label="t('settings.motion')"
                      :options="[
                        { value: 'full', label: t('settings.motionFull') },
                        { value: 'light', label: t('settings.motionLight') },
                        { value: 'off', label: t('settings.motionOff') },
                      ]"
                      @update:model-value="appearanceDraft.motion.preview($event as 'full' | 'light' | 'off')"
                    />
                  </div>
                  <FontSettingsRow target="ui" :base-size="baseSize" @open="settingsSubpage.open" />
                  <FontSettingsRow target="transcript" :base-size="baseSize + 2" @open="settingsSubpage.open" />
                  <FontSettingsRow target="code" :base-size="baseSize" @open="settingsSubpage.open" />
                  <FontSettingsRow
                    v-if="desktopBridge"
                    target="terminal"
                    :base-size="baseSize - 1"
                    @open="settingsSubpage.open"
                  />
                  <div class="pf-preview" data-testid="pfSample" :data-mode="appearanceDraft.scheme.draft.value">
                    <BrandLogo :size="25" variant="theme" aria-hidden="true" />
                    <span>{{ t('settings.fontPreviewApolloGo') }}</span>
                    <small>{{ t('settings.fontPreviewCaption') }} · {{ baseSize + 2 }} px</small>
                  </div>
                </div>
              </section>
              <section class="sec">
                <h3 class="sec-title">{{ t('settings.windowAndDisplay') }}</h3>
                <div class="settings-group">
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.windowMode') }}
                      <span class="hint">{{ t('settings.windowModeHint') }}</span>
                    </span>
                    <SegmentedControl
                      data-pf="windowMode"
                      :model-value="windowMode"
                      :options="[
                        { value: 'windowed', label: t('settings.windowModeWindowed') },
                        { value: 'fullscreen', label: t('settings.windowModeFullscreen') },
                      ]"
                      @update:model-value="setWindowMode($event as 'windowed' | 'fullscreen')"
                    />
                  </div>
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.renderMermaid') }}
                      <span class="hint">{{ t('settings.renderMermaidHint') }}</span>
                    </span>
                    <Switch
                      data-pf="mermaid"
                      :model-value="mermaidEnabled"
                      :label="t('settings.renderMermaid')"
                      @update:model-value="setMermaidEnabled"
                    />
                  </div>
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.diffTint') }}
                      <span class="hint">{{ t('settings.diffTintHint') }}</span>
                    </span>
                    <Switch
                      data-pf="diffTint"
                      :model-value="diffTint"
                      :label="t('settings.diffTint')"
                      @update:model-value="setDiffTint"
                    />
                  </div>
                  <div class="row language-row" data-pf="language">
                    <span class="rlabel">
                      {{ t('sidebar.language') }}
                      <span class="hint">{{ t('settings.languageHint') }}</span>
                    </span>
                    <LanguageSwitcher />
                  </div>
                  <BrowserTabTitleSetting v-if="!desktopBridge" data-pf="browserTabTitle" source-panel="settings" />
                  <div v-if="isMacosDesktop" class="row">
                    <span class="rlabel">
                      {{ t('settings.vibrancy') }}
                      <span class="hint">{{ t('settings.vibrancyHint') }}</span>
                    </span>
                    <Switch
                      :model-value="vibrancy"
                      :label="t('settings.vibrancy')"
                      @update:model-value="onVibrancyChange"
                    />
                  </div>
                  <div v-if="isLinuxDesktop" class="row">
                    <span class="rlabel">
                      {{ t('settings.nativeTitleBar') }}
                      <span class="hint">{{ t('settings.nativeTitleBarHint') }}</span>
                    </span>
                    <Switch
                      :model-value="nativeTitleBar"
                      :label="t('settings.nativeTitleBar')"
                      @update:model-value="onNativeTitleBarChange"
                    />
                  </div>
                  <div v-if="showDockIconRow" class="row">
                    <span class="rlabel">
                      {{ t('settings.appIcon') }}
                      <span class="hint">{{ t('settings.appIconHint') }}</span>
                    </span>
                    <DockIconPicker
                      :model-value="dockIconChoice"
                      @update:model-value="onDockIconChange"
                    />
                  </div>
                </div>
              </section>

              <section v-if="desktopBridge" class="sec">
                <h3 class="sec-title">{{ t('settings.sleep') }}</h3>
                <div class="settings-group">
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.preventSystemSleep') }}
                      <span class="hint">{{ t('settings.preventSystemSleepDesc') }}</span>
                      <span v-if="preventSystemSleepFailed" class="hint" role="alert">{{
                        t('settings.preventSystemSleepFailed')
                      }}</span>
                    </span>
                    <div class="select-wrap">
                      <Select
                        data-pf="sleepMode"
                        :model-value="preventSleepState.system"
                        :aria-label="t('settings.preventSystemSleep')"
                        :disabled="preventSleepBusy"
                        :options="[
                          {
                            value: 'allow-sleep',
                            label: t('settings.sleepModeAllow'),
                            description: t('settings.sleepModeAllowDesc'),
                          },
                          {
                            value: 'prevent-app-suspension',
                            label: t('settings.sleepModeSystem'),
                            description: t('settings.sleepModeSystemDesc'),
                          },
                          {
                            value: 'prevent-display-sleep',
                            label: t('settings.sleepModeDisplay'),
                            description: t('settings.sleepModeDisplayDesc'),
                          },
                        ]"
                        @update:model-value="onPreventSystemSleepChange"
                      />
                    </div>
                  </div>
                  <div v-if="lidSettingsVisible" class="row">
                    <span class="rlabel">
                      {{ t('settings.preventLidSleep') }}
                      <span class="hint">{{ preventLidSleepHint }}</span>
                    </span>
                    <Switch
                      data-pf="preventLid"
                      :model-value="preventSleepState.lid"
                      :label="t('settings.preventLidSleep')"
                      :disabled="!preventSleepState.lidSupported || preventSleepBusy"
                      @update:model-value="onPreventLidSleepChange"
                    />
                  </div>
                  <div v-if="lidSettingsVisible && preventSleepState.lidNeedsRepair" class="row">
                    <span class="rlabel">
                      <span class="hint">{{ t('settings.preventLidSleepNeedsRepair') }}</span>
                    </span>
                    <Button
                      data-pf-repair
                      variant="secondary"
                      :disabled="preventSleepBusy"
                      @click="onPreventLidSleepRepair"
                    >
                      {{ t('settings.preventLidSleepRepair') }}
                    </Button>
                  </div>
                </div>
              </section>

              <section class="sec notification-settings">
                <h3 class="sec-title">{{ t('settings.notifications') }}</h3>
                <div class="settings-group">
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.notifyEnabled') }}
                      <span class="hint">{{ t('settings.notifyEnabledHint') }}</span>
                      <span v-if="notifyPermission === 'denied'" class="hint">{{
                        t('settings.notifyDenied')
                      }}</span>
                    </span>
                    <Switch
                      data-pf="notify"
                      :model-value="notify"
                      :disabled="notifyPermission === 'denied'"
                      :label="t('settings.notifyEnabled')"
                      @update:model-value="onNotifyChange"
                    />
                  </div>
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.notifySound') }}
                      <span class="hint">{{ t('settings.notifySoundHint') }}</span>
                    </span>
                    <Switch
                      data-pf="sound"
                      :disabled="!notify"
                      :model-value="notifySound"
                      :label="t('settings.notifySound')"
                      @update:model-value="emit('setNotifySound', $event)"
                    />
                  </div>
                </div>
              </section>

              <section v-if="openInAppOptions" class="sec">
                <h3 class="sec-title">{{ t('settings.openWith') }}</h3>
                <div class="settings-group">
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.defaultOpenInApp') }}
                      <span class="hint">{{ t('settings.defaultOpenInAppHint') }}</span>
                    </span>
                    <div class="select-wrap">
                      <Select
                        data-pf="editor"
                        :model-value="openInSelectValue"
                        :options="openInAppOptions"
                        :aria-label="t('settings.defaultOpenInApp')"
                        @update:model-value="onDefaultOpenInChange"
                      />
                    </div>
                  </div>
                </div>
              </section>

              <section v-if="config" class="sec">
                <h3 class="sec-title">{{ t('settings.privacy') }}</h3>
                <div class="settings-group">
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.telemetry') }}
                      <span class="hint">{{ t('settings.telemetryHint') }}</span>
                    </span>
                    <Switch
                      data-pf="telemetry"
                      :model-value="config.telemetry !== false"
                      :disabled="configSaving"
                      :label="t('settings.telemetry')"
                      @update:model-value="toggleTelemetry()"
                    />
                  </div>
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.sessionRatingPrompts') }}
                      <span class="hint">{{ t('settings.sessionRatingPromptsHint') }}</span>
                    </span>
                    <Switch
                      data-pf="ratingPrompt"
                      :model-value="config.disableFeedbackSurvey !== true"
                      :disabled="configSaving"
                      :label="t('settings.sessionRatingPrompts')"
                      @update:model-value="setSessionRatingPrompts"
                    />
                  </div>
                </div>
              </section>
            </div>
          </section>
          <section v-if="activeTab === 'hosts'" class="panel">
            <HostsPanel
              :open-ssh-config="
                canOpenInNative() ? (path: string) => void openTextFileInNative(path) : undefined
              "
              :pick-identity-file="
                canPickWorkspaceDirectory()
                  ? (defaultPath?: string) =>
                      pickNativeFile({ title: t('settings.hosts.identityLabel'), defaultPath })
                  : undefined
              "
              :create-project="createProject"
            />
          </section>

          <section v-if="activeTab === 'remoteControl'" class="panel">
            <RemoteControlPanel
              :controller="remoteControl"
              :signed-in="signedIn"
              @login="openLogin"
            />
          </section>

          <section v-if="desktopBridge && activeTab === 'terminal'" class="panel">
            <TerminalSettings />
          </section>

          <section v-if="activeTab === 'browser'" class="panel">
            <BrowserSettingsTab
              :key="browserSearchKey"
              :initial-section="browserSection"
              @open-url="emit('openBrowserUrl', $event)"
            />
          </section>

          <section v-show="activeTab === 'account'" class="panel">
            <QuotaResetHistoryPage
              v-if="quotaResetHistoryOpen"
              :controller="quotaResetCards"
              @back="settingsSubpage.back()"
            />
            <div v-show="!quotaResetHistoryOpen">
              <section class="sec">
                <h3 class="sec-title">{{ t('settings.account') }}</h3>
                <div class="settings-group">
                  <div class="account-row" data-pf="account">
                    <Avatar
                      :src="props.managedUserInfo?.avatar"
                      size="lg"
                      shape="circle"
                      aria-hidden="true"
                    />
                    <span class="account-meta">
                      <span class="account-name-row">
                        <span class="account-name">{{ accountName }}</span>
                        <Badge
                          v-if="accountLevel"
                          class="account-level"
                          variant="neutral"
                          size="sm"
                          >{{ accountLevel }}</Badge
                        >
                      </span>
                      <span class="account-sub">{{ accountSubtitle }}</span>
                    </span>
                    <Button
                      v-if="signedIn && !rcMode"
                      variant="secondary"
                      danger
                      @click="emit('logout')"
                      >{{ t('sidebar.signOut') }}</Button
                    >
                    <Button
                      v-else-if="!signedIn"
                      variant="primary"
                      @click="openLogin"
                      >{{ t('sidebar.signIn') }}</Button
                    >
                  </div>
                </div>
              </section>
              <PlanUpgradeCard v-if="showPlanUpgrade" />
              <PlanUsageCard
                v-else-if="signedIn"
                ref="planUsageCardRef"
                :on-fetch-usage="props.onFetchUsage"
                :active="activeTab === 'account' && !quotaResetHistoryOpen"
              />
              <QuotaResetCardsSection
                v-if="signedIn"
                :controller="quotaResetCards"
                :plan-unsupported="quotaResetPlanUnsupported"
                @open-history="settingsSubpage.open('quotaResetHistory', $event)"
              />
            </div>
          </section>

          <section v-show="activeTab === 'agent'" class="panel">
            <div v-show="!defaultToolsOpen && !globalAgentsMdOpen" class="panel-sections">
              <section class="sec">
                <div class="sec-head">
                  <h3 class="sec-title">{{ t('settings.agentDefaults') }}</h3>
                </div>

                <div class="settings-group">
                  <template v-if="config">
                    <div class="row">
                      <span class="rlabel">
                        {{ t('settings.defaultModel') }}
                        <span class="hint">{{ t('settings.defaultModelHint') }}</span>
                      </span>
                      <div v-if="modelGroups.length > 0" class="select-wrap">
                        <Select
                          data-pf="model"
                          :model-value="config.defaultModel ?? ''"
                          :options="defaultModelSelectOptions"
                          :aria-label="t('settings.defaultModel')"
                          @update:model-value="setDefaultModel"
                        />
                      </div>
                      <span v-else class="rvalue mono">{{
                        config.defaultModel ?? t('settings.noDefaultModel')
                      }}</span>
                    </div>

                    <div class="row">
                      <span class="rlabel">
                        {{ t('settings.defaultPermission') }}
                        <span class="hint">{{ t('settings.defaultPermissionHint') }}</span>
                      </span>
                      <SegmentedControl
                        data-pf="permission"
                        :model-value="defaultPermissionMode"
                        :options="
                          permissionModes.map((m) => ({
                            value: m,
                            label: t(permissionLabelKey[m]),
                          }))
                        "
                        @update:model-value="
                          setDefaultPermissionMode(
                            $event as 'manual' | 'auto' | 'yolo' | 'unrestricted',
                          )
                        "
                      />
                    </div>

                    <div class="row">
                      <span class="rlabel">
                        {{ t('settings.defaultThinking') }}
                        <span class="hint">{{ t('settings.defaultThinkingHint') }}</span>
                      </span>
                      <span v-if="!config.defaultModel" class="rvalue mono">{{
                        t('settings.noDefaultModel')
                      }}</span>
                      <span
                        v-else-if="defaultThinkingAvailability === 'unsupported'"
                        class="rvalue mono"
                        >{{ t('status.modeNotSupported') }}</span
                      >
                      <SegmentedControl
                        v-else-if="defaultThinkingSegments.length > 1"
                        data-pf="think"
                        :model-value="activeDefaultThinkingSegment"
                        :options="defaultThinkingOptions"
                        :aria-label="t('settings.defaultThinking')"
                        @update:model-value="setDefaultThinkingSegment"
                      />
                      <span v-else class="rvalue mono">{{
                        effortLabel(defaultThinkingSegments[0] ?? 'on')
                      }}</span>
                    </div>

                    <div class="row">
                      <span class="rlabel">
                        {{ t('settings.defaultPlanMode') }}
                        <span class="hint">{{ t('settings.defaultPlanModeHint') }}</span>
                      </span>
                      <Switch
                        data-pf="plan"
                      :model-value="configBool(config.defaultPlanMode)"
                        :label="t('settings.defaultPlanMode')"
                        @update:model-value="toggleConfigBoolean('defaultPlanMode')"
                      />
                    </div>
                  </template>

                  <div v-else class="empty-config">
                    {{ t('settings.configUnavailable') }}
                  </div>
                </div>
              </section>
              <CompactionSettings
                v-if="config"
                ref="compactionRef"
                :loop-control="config.loopControl"
                @update="emit('updateConfig', { loopControl: $event })"
              />
            </div>

            <GlobalAgentsMdSetting
              v-show="!defaultToolsOpen"
              ref="globalAgentsMdSettingRef"
              @open-change="globalAgentsMdOpen = $event"
            />

            <div v-show="!globalAgentsMdOpen && !defaultToolsOpen" class="panel-sections">
              <SecondaryModelSettings
                v-if="config"
                :config="config.secondaryModel"
                :groups="modelGroups"
                :model-info-by-id="modelInfoById"
                @update="updateSecondaryModel"
              />

              <section v-if="config" class="sec">
                <div class="sec-head">
                  <h3 class="sec-title">{{ t('settings.advisorSection') }}</h3>
                </div>

                <div class="settings-group">
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.advisorEnabled') }}
                      <span class="hint">{{ t('settings.advisorEnabledHint') }}</span>
                    </span>
                    <Switch
                      data-pf="advisor"
                      :model-value="advisorEnabled"
                      :label="t('settings.advisorEnabled')"
                      @update:model-value="setAdvisorEnabled"
                    />
                  </div>

                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.advisorModel') }}
                      <span class="hint">{{ t('settings.advisorModelHint') }}</span>
                    </span>
                    <div v-if="modelGroups.length > 0" class="select-wrap">
                      <SingleModelEffortPicker
                        :model-value="advisorModel"
                        :effort="advisorEffort"
                        :groups="modelGroups"
                        :model-info-by-id="modelInfoById"
                        :empty-label="t('settings.advisorNoModel')"
                        :aria-label="t('settings.advisorModel')"
                        @select="setAdvisorSelection"
                      />
                    </div>
                    <span v-else class="rvalue mono">{{
                      advisorModel || t('settings.advisorNoModel')
                    }}</span>
                  </div>
                </div>
              </section>

              <section v-if="config" class="sec">
                <div class="sec-head">
                  <h3 class="sec-title">{{ t('settings.completionGuardSection') }}</h3>
                </div>

                <div class="settings-group">
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.completionGuardEnabled') }}
                      <span class="hint">{{ t('settings.completionGuardEnabledHint') }}</span>
                    </span>
                    <Switch
                      data-pf="guard"
                      :model-value="completionGuardEnabled"
                      :label="t('settings.completionGuardEnabled')"
                      @update:model-value="updateCompletionGuard({ enabled: $event })"
                    />
                  </div>

                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.completionGuardMode') }}
                      <span class="hint">{{ t('settings.completionGuardModeHint') }}</span>
                    </span>
                    <div class="select-wrap">
                      <Select
                        data-pf="guardMode"
                        :model-value="completionGuardMode"
                        :options="completionGuardModeOptions"
                        :aria-label="t('settings.completionGuardMode')"
                        @update:model-value="
                          updateCompletionGuard({ mode: $event as CompletionGuardModeValue })
                        "
                      />
                    </div>
                  </div>

                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.completionGuardHostVerify') }}
                      <span class="hint">{{ t('settings.completionGuardHostVerifyHint') }}</span>
                    </span>
                    <Switch
                      data-pf="guardHostVerify"
                      :model-value="completionGuardHostVerify"
                      :label="t('settings.completionGuardHostVerify')"
                      @update:model-value="
                        updateCompletionGuard({ injectHostVerifyResult: $event })
                      "
                    />
                  </div>

                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.completionGuardProactive') }}
                      <span class="hint">{{ t('settings.completionGuardProactiveHint') }}</span>
                    </span>
                    <Switch
                      data-pf="guardProactive"
                      :model-value="completionGuardProactive"
                      :label="t('settings.completionGuardProactive')"
                      @update:model-value="updateCompletionGuard({ proactiveCheckpoints: $event })"
                    />
                  </div>

                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.completionGuardBlindWrite') }}
                      <span class="hint">{{ t('settings.completionGuardBlindWriteHint') }}</span>
                    </span>
                    <Switch
                      data-pf="guardBlindWrite"
                      :model-value="completionGuardBlindWrite"
                      :label="t('settings.completionGuardBlindWrite')"
                      @update:model-value="updateCompletionGuard({ detectBlindWrite: $event })"
                    />
                  </div>

                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.completionGuardRehydrate') }}
                      <span class="hint">{{ t('settings.completionGuardRehydrateHint') }}</span>
                    </span>
                    <Switch
                      data-pf="guardRehydrate"
                      :model-value="completionGuardRehydrate"
                      :label="t('settings.completionGuardRehydrate')"
                      @update:model-value="
                        updateCompletionGuard({ rehydrateAfterCompaction: $event })
                      "
                    />
                  </div>

                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.completionGuardMaxAttempts') }}
                      <span class="hint">{{ t('settings.completionGuardMaxAttemptsHint') }}</span>
                    </span>
                    <NumberInput
                      data-pf-num="guardAttempts"
                      :model-value="completionGuardMaxAttempts"
                      :min="1"
                      :max="10"
                      :aria-label="t('settings.completionGuardMaxAttempts')"
                      @update:model-value="setCompletionGuardMaxAttempts($event)"
                    />
                  </div>
                </div>
              </section>

              <section class="sec">
                <h3 class="sec-title">{{ t('settings.composerSection') }}</h3>
                <div class="settings-group">
                  <div
                    ref="runningSendRowRef"
                    class="row"
                    :class="{ 'row-highlighted': highlightedSetting === 'running-send-mode' }"
                    :data-setting-highlighted="
                      highlightedSetting === 'running-send-mode' ? 'true' : undefined
                    "
                  >
                    <span class="rlabel">
                      {{ t('settings.runningSendMode') }}
                      <span class="hint">{{ t('settings.runningSendModeHint') }}</span>
                    </span>
                    <SegmentedControl
                      data-pf="send"
                      :model-value="runningSendMode"
                      :options="[
                        { value: 'steer', label: t('settings.runningSendSteer') },
                        { value: 'queue', label: t('settings.runningSendQueue') },
                      ]"
                      :aria-label="t('settings.runningSendMode')"
                      @update:model-value="onRunningSendModeChange($event as RunningSendMode)"
                    />
                  </div>
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.pasteImageAutoMention') }}
                      <span class="hint">{{ t('settings.pasteImageAutoMentionHint') }}</span>
                    </span>
                    <Switch
                      :model-value="pasteImageAutoMention"
                      :label="t('settings.pasteImageAutoMention')"
                      @update:model-value="setPasteImageAutoMention"
                    />
                  </div>
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.syncTuiSession') }}
                      <span class="hint">{{ t('settings.syncTuiSessionHint') }}</span>
                    </span>
                    <Switch
                      :model-value="externalSessionSyncEnabled"
                      :label="t('settings.syncTuiSession')"
                      @update:model-value="setExternalSessionSyncEnabled"
                    />
                  </div>
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.inlineSlashTrigger') }}
                      <span class="hint">{{ t('settings.inlineSlashTriggerHint') }}</span>
                    </span>
                    <Switch
                      :model-value="inlineSlashTrigger"
                      :label="t('settings.inlineSlashTrigger')"
                      @update:model-value="setInlineSlashTrigger"
                    />
                  </div>
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.cacheHint') }}
                      <span class="hint">{{ t('settings.cacheHintHint') }}</span>
                    </span>
                    <Switch
                      :model-value="cacheHintEnabled"
                      :label="t('settings.cacheHint')"
                      @update:model-value="setCacheHintEnabled"
                    />
                  </div>
                </div>
              </section>

              <!-- 消息折叠：两个独立开关，各管一个折叠层级。消息自动折叠默认关（回合
               工作过程始终平铺，不出现折叠行）；工具调用汇总默认开（现状，
               结束后折回摘要行）。 -->
              <section class="sec">
                <h3 class="sec-title">{{ t('settings.messageFolding') }}</h3>
                <div class="settings-group">
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.turnFolding') }}
                      <span class="hint">{{ t('settings.turnFoldingHint') }}</span>
                    </span>
                    <Switch
                      data-pf="messageCollapse"
                      :model-value="turnFolding"
                      :label="t('settings.turnFolding')"
                      @update:model-value="setTurnFolding"
                    />
                  </div>
                  <div class="row">
                    <span class="rlabel">
                      {{ t('settings.activityRunFolding') }}
                      <span class="hint">{{ t('settings.activityRunFoldingHint') }}</span>
                    </span>
                    <Switch
                      :model-value="activityRunFolding"
                      :label="t('settings.activityRunFolding')"
                      @update:model-value="setActivityRunFolding"
                    />
                  </div>
                </div>
              </section>

            </div>

            <DefaultToolsSetting
              v-show="!globalAgentsMdOpen"
              ref="defaultToolsSettingRef"
              @open-change="defaultToolsOpen = $event"
            />
          </section>

          <section v-show="activeTab === 'advanced'" class="panel">
            <section class="sec">
              <h3 class="sec-title">{{ t('settings.versionAndUpdates') }}</h3>
              <div class="settings-group">
                <div class="row">
                  <span class="rlabel">
                    {{ t('settings.appVersion') }}
                    <span class="hint">{{ t('settings.appVersionHint') }}</span>
                  </span>
                  <button
                    class="rvalue app-version-trigger"
                    type="button"
                    @click="onAppVersionClick"
                  >
                    {{ appVersionText }}
                  </button>
                </div>
                <div class="row" data-pf="serverVersion">
                  <span class="rlabel">
                    {{ t('settings.serverVersion') }}
                    <span class="hint">{{ t('settings.serverVersionHint') }}</span>
                  </span>
                  <span class="rvalue-wrap">
                    <span class="rvalue">{{ serverVersion || '-' }}</span>
                    <IconButton
                      v-if="serverVersion"
                      size="sm"
                      :label="
                        copiedServerVersion ? t('settings.copied') : t('settings.copyServerVersion')
                      "
                      :tooltip="
                        copiedServerVersion ? t('settings.copied') : t('settings.copyServerVersion')
                      "
                      @click="copyServerVersion"
                    >
                      <Icon v-if="!copiedServerVersion" name="copy" size="md" />
                      <Icon v-else class="sd-check" name="check" size="md" />
                    </IconButton>
                  </span>
                </div>
                <div v-if="!desktopBridge" class="row">
                  <span class="rlabel">
                    {{ t('settings.serverAddress') }}
                    <span class="hint">{{ t('settings.serverAddressHint') }}</span>
                  </span>
                  <span class="rvalue-wrap">
                    <span class="rvalue">{{ daemonEndpoint }}</span>
                    <IconButton
                      size="sm"
                      :label="
                        copiedServerAddress ? t('settings.copied') : t('settings.copyServerAddress')
                      "
                      :tooltip="
                        copiedServerAddress ? t('settings.copied') : t('settings.copyServerAddress')
                      "
                      @click="copyServerAddress"
                    >
                      <Icon v-if="!copiedServerAddress" name="copy" size="md" />
                      <Icon v-else class="sd-check" name="check" size="md" />
                    </IconButton>
                  </span>
                </div>
                <div v-if="updateTracker.canCheck" class="row">
                  <span class="rlabel">
                    {{ t('settings.checkUpdate') }}
                    <span v-if="checkResultText" class="hint">{{ checkResultText }}</span>
                    <span v-else class="hint">{{ t('settings.checkUpdateHint') }}</span>
                  </span>
                  <Button
                    data-pf="checkUpdate"
                    data-testid="pfCheckUpdate"
                    variant="secondary"
                    :disabled="checkingUpdate"
                    @click="onCheckUpdate"
                  >
                    {{
                      checkingUpdate ? t('settings.updateChecking') : t('settings.checkUpdateBtn')
                    }}
                  </Button>
                </div>
                <div v-if="updateTracker.canToggleAutoDownload" class="row">
                  <span class="rlabel">
                    {{ t('settings.autoDownloadUpdate') }}
                    <span class="hint">{{ t('settings.autoDownloadUpdateHint') }}</span>
                  </span>
                  <Switch
                    data-pf="autoDownloadUpdate"
                    :model-value="updateTracker.autoDownload.value"
                    :label="t('settings.autoDownloadUpdate')"
                    @update:model-value="onAutoDownloadChange"
                  />
                </div>
              </div>
            </section>

            <section class="sec">
              <h3 class="sec-title">{{ t('settings.diagnostics') }}</h3>
              <div class="settings-group">
                <div class="row" data-pf="githubToken">
                  <span class="rlabel">
                    {{ t('settings.githubToken') }}
                    <span class="hint">{{ t('settings.githubTokenHint') }}</span>
                  </span>
                  <div class="rvalue-wrap">
                    <Input
                      v-model="githubToken"
                      class="pf-token"
                      size="sm"
                      type="password"
                      data-testid="pfToken"
                      :placeholder="t('settings.githubTokenPlaceholder')"
                      autocomplete="off"
                      spellcheck="false"
                    />
                    <Button
                      variant="secondary"
                      data-testid="pfTokenSave"
                      :disabled="githubSaving || githubToken.trim() === ''"
                      @click="saveGitHubToken"
                    >
                      {{
                        githubSaving
                          ? t('settings.githubTokenSaving')
                          : t('settings.githubTokenSave')
                      }}
                    </Button>
                  </div>
                </div>
                <div class="row">
                  <span class="rlabel">
                    {{ t('settings.debugMode') }}
                    <span class="hint">{{ t('settings.debugModeHint') }}</span>
                    <span v-if="debugModeLockSource() === 'KIMI_CODE_DEBUG'" class="hint">
                      {{ t('settings.lab.lockedByEnv', { env: 'KIMI_CODE_DEBUG' }) }}
                    </span>
                    <span v-else-if="debugModeLockSource() === '?debug=1'" class="hint">
                      {{ t('settings.debugModeLockedByUrl') }}
                    </span>
                  </span>
                  <Switch
                    data-pf="debugMode"
                    :model-value="isDebugModeEnabled()"
                    :disabled="debugModeLockSource() !== null"
                    :label="t('settings.debugMode')"
                    @update:model-value="setDebugModeEnabled"
                  />
                </div>
                <div v-if="isDebugModeEnabled()" class="row debug-context-row">
                  <span class="rlabel">
                    {{ t('settings.debugContext') }}
                    <span class="hint">{{ t('settings.debugContextHint') }}</span>
                  </span>
                  <Switch
                    data-pf="debugContext"
                    :model-value="debugContextVisible"
                    :label="t('settings.debugContext')"
                    @update:model-value="setDebugContextVisible"
                  />
                </div>
                <div class="row">
                  <span class="rlabel">
                    {{ t('settings.exportLog') }}
                    <span class="hint">{{ t('settings.exportLogHint') }}</span>
                  </span>
                  <Button variant="secondary" data-testid="pfExportLog" @click="exportLog">{{
                    t('settings.exportLogBtn')
                  }}</Button>
                </div>
              </div>
            </section>

            <section v-if="desktopBridge" class="sec">
              <h3 class="sec-title">{{ t('settings.accessibility') }}</h3>
              <div class="settings-group">
                <div class="row">
                  <span class="rlabel">
                    {{ t('settings.terminalScreenReader') }}
                    <span class="hint">{{ t('settings.terminalScreenReaderHint') }}</span>
                  </span>
                  <Switch
                    data-pf="screenReader"
                    :model-value="terminalScreenReader"
                    :label="t('settings.terminalScreenReader')"
                    @update:model-value="setTerminalScreenReader"
                  />
                </div>
              </div>
            </section>

            <section class="sec">
              <h3 class="sec-title">{{ t('settings.agreements') }}</h3>
              <div class="settings-group">
                <div class="row">
                  <span class="rlabel">{{ t('settings.userAgreement') }}</span>
                  <IconButton
                    size="sm"
                    data-pf-link
                    :label="t('settings.userAgreement')"
                    :tooltip="t('settings.userAgreement')"
                    @click="openAgreement(USER_AGREEMENT_URL)"
                  >
                    <Icon name="external-link" size="md" />
                  </IconButton>
                </div>
                <div class="row">
                  <span class="rlabel">{{ t('settings.privacyPolicy') }}</span>
                  <IconButton
                    size="sm"
                    data-pf-link
                    :label="t('settings.privacyPolicy')"
                    :tooltip="t('settings.privacyPolicy')"
                    @click="openAgreement(PRIVACY_POLICY_URL)"
                  >
                    <Icon name="external-link" size="md" />
                  </IconButton>
                </div>
              </div>
            </section>
          </section>

          <!-- Lab：实验功能的开关集合，全部由服务端 /meta 的 experimental_features 与
             experimental_beta 驱动；每个开关写入 config.toml 的 [experimental.<profile>]。 -->
          <section v-show="activeTab === 'lab'" class="panel">
            <section class="sec">
              <div class="sec-head lab-sec-head">
                <div class="lab-sec-heading">
                  <h3 class="sec-title">{{ t('settings.lab.betaGroup') }}</h3>
                  <span class="lab-sec-desc">{{ t('settings.lab.betaGroupHint') }}</span>
                </div>
                <Tooltip
                  v-if="betaMasterState !== null"
                  :text="
                    betaMasterLockedByEnv
                      ? t('settings.lab.lockedByEnv', { env: betaMasterState.env })
                      : null
                  "
                >
                  <div class="lab-beta-toggle">
                    <span class="lab-beta-toggle-label">{{ t('settings.lab.enableAll') }}</span>
                    <Switch
                      data-pf="betaMaster"
                      data-pf-all
                      :model-value="betaMasterEnabled"
                      :disabled="betaMasterLockedByEnv"
                      :label="t('settings.lab.enableAllBeta')"
                      @update:model-value="onBetaMasterChange"
                    />
                  </div>
                </Tooltip>
              </div>
              <div class="settings-group">
                <div class="row">
                  <span class="rlabel">
                    {{ t('settings.lab.contextInspector') }}
                    <span class="hint">{{ t('settings.lab.contextInspectorHint') }}</span>
                    <span
                      v-if="contextInspectorLockedByEnv && contextInspectorFeature"
                      class="hint"
                    >
                      {{ t('settings.lab.lockedByEnv', { env: contextInspectorFeature.env }) }}
                    </span>
                  </span>
                  <Switch
                    data-pf="context"
                    :model-value="contextInspectorToggleEnabled"
                    :disabled="contextInspectorLocked"
                    :label="t('settings.lab.contextInspector')"
                    @update:model-value="onContextInspectorChange"
                  />
                </div>
                <div class="row">
                  <span class="rlabel">
                    {{ t('settings.lab.promptPrediction') }}
                    <span class="hint">{{ t('settings.lab.promptPredictionHint') }}</span>
                    <span v-if="predictionFeature?.source === 'env'" class="hint">
                      {{ t('settings.lab.lockedByEnv', { env: predictionFeature.env }) }}
                    </span>
                  </span>
                  <Switch
                    data-pf="prediction"
                    :model-value="predictionEnabled"
                    :label="t('settings.lab.promptPrediction')"
                    :disabled="predictionLocked"
                    @update:model-value="configStore().setPromptPredictionEnabled($event)"
                  />
                </div>
              </div>
            </section>

            <section class="sec">
              <div class="sec-head lab-sec-head">
                <div class="lab-sec-heading">
                  <h3 class="sec-title">{{ t('settings.lab.experimentalGroup') }}</h3>
                  <span class="lab-sec-desc">{{ t('settings.lab.experimentalGroupHint') }}</span>
                </div>
              </div>
              <div class="settings-group">
                <div class="row">
                  <span class="rlabel">
                    {{ t('settings.lab.notifyUser') }}
                    <span class="hint">{{ t('settings.lab.notifyUserHint') }}</span>
                    <span v-if="notifyUserLockedByEnv && notifyUserFeature" class="hint">
                      {{ t('settings.lab.lockedByEnv', { env: notifyUserFeature.env }) }}
                    </span>
                  </span>
                  <Switch
                    data-pf="progress"
                    :model-value="notifyUserEnabled"
                    :disabled="notifyUserLocked"
                    :label="t('settings.lab.notifyUser')"
                    @update:model-value="onNotifyUserChange"
                  />
                </div>
                <div class="row">
                  <span class="rlabel">
                    {{ t('settings.lab.sessionMentions') }}
                    <span class="hint">{{ t('settings.lab.sessionMentionsHint') }}</span>
                    <span v-if="sessionMentionsLockedByEnv && sessionMentionsFeature" class="hint">
                      {{ t('settings.lab.lockedByEnv', { env: sessionMentionsFeature.env }) }}
                    </span>
                  </span>
                  <Switch
                    data-pf="mentions"
                    :model-value="sessionMentionsToggleEnabled"
                    :disabled="sessionMentionsLocked"
                    :label="t('settings.lab.sessionMentions')"
                    @update:model-value="onSessionMentionsChange"
                  />
                </div>
                <div class="row">
                  <span class="rlabel">
                    {{ t('settings.lab.sidebarTabs') }}
                    <span class="hint">{{ t('settings.lab.sidebarTabsHint') }}</span>
                    <span v-if="sidebarTabsLockedByEnv && sidebarTabsFeature" class="hint">
                      {{ t('settings.lab.lockedByEnv', { env: sidebarTabsFeature.env }) }}
                    </span>
                  </span>
                  <Switch
                    data-pf="tabs"
                    :model-value="sidebarTabsToggleEnabled"
                    :disabled="sidebarTabsLocked"
                    :label="t('settings.lab.sidebarTabs')"
                    @update:model-value="onSidebarTabsChange"
                  />
                </div>
                <div class="row">
                  <span class="rlabel">
                    {{ t('settings.lab.tower') }}
                    <span class="hint">{{ t('settings.lab.towerHint') }}</span>
                    <span v-if="towerLockedByEnv && towerFeature" class="hint">
                      {{ t('settings.lab.lockedByEnv', { env: towerFeature.env }) }}
                    </span>
                  </span>
                  <Switch
                    data-pf="towerLab"
                    :model-value="towerToggleEnabled"
                    :disabled="towerLocked"
                    :label="t('settings.lab.tower')"
                    @update:model-value="onTowerChange"
                  />
                </div>
                <div class="row">
                  <span class="rlabel">
                    {{ t('settings.lab.autoReview') }}
                    <span class="hint">{{ t('settings.lab.autoReviewHint') }}</span>
                    <span v-if="autoReviewLockedByEnv && autoReviewFeature" class="hint">
                      {{ t('settings.lab.lockedByEnv', { env: autoReviewFeature.env }) }}
                    </span>
                  </span>
                  <Switch
                    data-pf="autoReview"
                    :model-value="autoReviewToggleEnabled"
                    :disabled="autoReviewLocked"
                    :label="t('settings.lab.autoReview')"
                    @update:model-value="onAutoReviewChange"
                  />
                </div>
                <div class="row">
                  <span class="rlabel">
                    {{ promptOptimizerTitle }}
                    <span class="hint">{{ promptOptimizerDescription }}</span>
                    <span v-if="promptOptimizerLockedByEnv && promptOptimizerFeature" class="hint">
                      {{ t('settings.lab.lockedByEnv', { env: promptOptimizerFeature.env }) }}
                    </span>
                  </span>
                  <Switch
                    data-pf="promptOptimizer"
                    :model-value="promptOptimizerToggleEnabled"
                    :disabled="promptOptimizerLocked"
                    :label="promptOptimizerTitle"
                    @update:model-value="onPromptOptimizerChange"
                  />
                </div>
              </div>
            </section>

            <section v-if="effectiveConfig" class="sec">
              <div class="sec-head lab-sec-head">
                <div class="lab-sec-heading">
                  <h3 class="sec-title">{{ t('settings.lab.promptOptimizerTitle') }}</h3>
                  <span class="lab-sec-desc">{{ t('settings.lab.promptOptimizerHint') }}</span>
                </div>
              </div>
              <div class="settings-group">
                <div class="row">
                  <span class="rlabel">{{ t('settings.lab.promptOptimizerEffort') }}</span>
                  <div class="select-wrap">
                    <Select
                      data-pf="optimizerEffort"
                      :model-value="optimizerEffort"
                      :options="optimizerOptions"
                      :disabled="optimizerSaving"
                      :aria-label="t('settings.lab.promptOptimizerEffort')"
                      @update:model-value="optimizerEffortDraft = $event"
                    />
                  </div>
                </div>
                <div class="row">
                  <span class="rlabel">
                    {{ t('settings.lab.promptOptimizerTimeout') }}
                    <span v-if="optimizerTimeoutInvalid" role="alert" class="hint">
                      {{ t('settings.lab.promptOptimizerInvalid') }}
                    </span>
                  </span>
                  <div class="select-wrap">
                    <Input
                      data-pf-num="optimizerTimeout"
                      inputmode="decimal"
                      placeholder="90"
                      :aria-label="t('settings.lab.promptOptimizerTimeout')"
                      :aria-invalid="optimizerTimeoutInvalid"
                      :error="optimizerTimeoutInvalid"
                      :model-value="optimizerSeconds"
                      :disabled="optimizerSaving"
                      @update:model-value="optimizerTimeoutDraft = $event"
                      @keydown.enter.prevent="saveOptimizer"
                    />
                  </div>
                </div>
                <div class="row">
                  <span class="hint" role="status">
                    <template v-if="optimizerSaved !== undefined">
                      {{ t(optimizerSaved ? 'settings.lab.promptOptimizerSaved' : 'settings.lab.promptOptimizerFailed') }}
                    </template>
                  </span>
                  <Button variant="primary" :disabled="optimizerSaving || optimizerTimeoutInvalid" @click="saveOptimizer">
                    {{ t('settings.lab.promptOptimizerSave') }}
                  </Button>
                </div>
              </div>
            </section>

            <section v-if="otherExperimentalFeatures.length > 0" class="sec">
              <div class="sec-head lab-sec-head">
                <div class="lab-sec-heading">
                  <h3 class="sec-title">{{ t('settings.lab.allFlagsTitle') }}</h3>
                  <span class="lab-sec-desc">{{ t('settings.lab.allFlagsHint') }}</span>
                </div>
              </div>
              <div class="settings-group">
                <div v-for="feature in otherExperimentalFeatures" :key="feature.id" class="row" :data-pf="`feature:${feature.id}`">
                  <span class="rlabel">
                    {{ experimentalFeatureTitle(feature) }}
                    <span class="hint">{{ experimentalFeatureDescription(feature) }}</span>
                    <span v-if="isExperimentalFeatureLocked(feature)" class="hint">
                      {{ t('settings.lab.lockedByEnv', { env: feature.env }) }}
                    </span>
                  </span>
                  <Switch
                    :model-value="feature.enabled"
                    :disabled="isExperimentalFeatureLocked(feature)"
                    :label="experimentalFeatureTitle(feature)"
                    @update:model-value="
                      (on: boolean) => onOtherExperimentalFeatureChange(feature.id, on)
                    "
                  />
                </div>
              </div>
            </section>
          </section>

          <!-- Archived sessions -->
          <section v-show="activeTab === 'archived'" class="panel">
            <div class="panel-head">
              <p class="panel-desc">{{ t('settings.archivedDesc') }}</p>
            </div>

            <div class="archive-toolbar">
              <label class="archive-search" data-pf="archivedSearch">
                <svg
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.8"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                >
                  <circle cx="11" cy="11" r="7" />
                  <path d="m21 21-4.3-4.3" />
                </svg>
                <input v-model="archiveQuery" :placeholder="t('settings.archivedSearch')" :aria-label="t('settings.archivedSearch')" />
              </label>
              <Select
                data-pf="archivedAllWorkspaces"
                :model-value="archiveWsFilter"
                :options="archiveWorkspaceSelectOptions"
                size="sm"
                :aria-label="t('settings.archivedAllWorkspaces')"
                @update:model-value="archiveWsFilter = $event as string"
              />
              <SegmentedControl
                data-pf="archivedSort"
                size="sm"
                :model-value="archiveSort"
                :options="[
                  {
                    value: 'archived-desc',
                    label: t('settings.archivedSortArchived'),
                    icon: 'clock',
                  },
                  {
                    value: 'created-desc',
                    label: t('settings.archivedSortCreated'),
                    icon: 'calendar-schedule',
                  },
                  { value: 'name-asc', label: t('settings.archivedSortName'), icon: 'sort' },
                ]"
                @update:model-value="
                  archiveSort = $event as 'archived-desc' | 'created-desc' | 'name-asc'
                "
              />
            </div>

            <div v-if="archivedLoading" class="archive-empty">
              {{ t('settings.archivedLoadingAll') }}
            </div>

            <template v-else>
              <div v-if="groupedArchived.length > 0" class="archive-list">
                <section v-for="g in groupedArchived" :key="g.id" class="archive-card">
                  <div class="archive-workspace">
                    <Icon name="folder-closed" size="md" />
                    <span class="path">{{ g.label }}</span>
                    <span v-if="g.path" class="path hint">{{ g.path }}</span>
                    <span class="count">{{
                      t('settings.archivedSessionsCount', { count: g.items.length })
                    }}</span>
                  </div>
                  <div class="setting-card">
                    <div v-for="s in g.items" :key="s.id" class="archive-row">
                      <div class="archive-meta">
                        <div class="archive-name">{{ s.title }}</div>
                        <div class="archive-time">
                          {{
                            t('settings.archivedAt', {
                              time: archiveTime(s.archivedAt ?? s.updatedAt),
                            })
                          }}
                        </div>
                      </div>
                      <Button variant="secondary" @click="onRestore(s.id)">
                        <Icon name="undo" size="sm" />
                        <span>{{ t('settings.archivedRestore') }}</span>
                      </Button>
                      <Button variant="secondary" danger @click="onDeleteArchived(s)">
                        <Icon name="trash" size="sm" />
                        <span>{{ t('admin.delete') }}</span>
                      </Button>
                    </div>
                  </div>
                </section>
              </div>
              <div v-else class="archive-empty">
                {{
                  archivedItems.length === 0
                    ? t('settings.archivedEmpty')
                    : t('settings.archivedNoMatch')
                }}
              </div>
            </template>
          </section>

          <!-- Providers (accordion management). v-if (not v-show): the panel
             refetches providers/models on mount, so reopening the tab always
             shows fresh data. -->
          <section v-if="activeTab === 'providers'" class="panel">
            <ProvidersPanel @login="openLogin" />
          </section>

          <section v-if="activeTab === 'plugins'" class="panel">
            <PluginsPanel :initial-view="props.initialPluginsView" :initial-plugin-id="props.initialPluginId" />
          </section>

          <section v-if="activeTab === 'worktrees'" class="panel">
            <WorktreesPanel @open-session="openWorktreeSession" />
          </section>

          <section v-if="activeTab === 'mcp'" class="panel">
            <McpPanel />
          </section>

          <section v-if="activeTab === 'superagent'" class="panel">
            <SuperAgentPanel />
          </section>

          <section v-if="activeTab === 'edgeGuard'" class="panel">
            <EdgeGuardPanel />
          </section>

          <!-- Hotkeys (desktop-only). v-if (not v-show): the panel
             owns a document-level recording listener, so it must unmount
             when the tab is hidden — a hidden-but-mounted recorder would
             keep swallowing keys typed in the now-visible tab. -->
          <section v-if="activeTab === 'shortcuts'" class="panel">
            <ShortcutsPanel :key="shortcutSearchKey" :initial-action="shortcutAction" />
          </section>
        </div>
        <footer v-if="!editorOpen" class="pf-footer">
          <small data-testid="pfState" role="status" :data-dirty="pendingCount > 0">
            {{ pendingCount ? t('settings.appearanceDraft.dirty', { count: pendingCount }) : t('settings.appearanceDraft.hint') }}
          </small>
          <Button variant="secondary" data-testid="pfCancel" @click="requestClose">
            {{ t('common.cancel') }}
          </Button>
          <Button
            variant="primary"
            data-testid="pfSave"
            :disabled="pendingCount === 0"
            @click="saveAppearance"
          >
            {{ t('settings.appearanceDraft.save') }}
          </Button>
        </footer>
      </section>
    </div>
    <RuntimeEnvironmentDialog v-model:open="runtimeEnvironmentOpen" />
  </Dialog>
</template>

<style scoped src="@moonshot-ai/app-components/settings-common.css"></style>

<style scoped>
.settings-group > .row.debug-context-row {
  padding-left: calc(var(--space-4) + var(--space-6));
}
.sd {
  display: grid;
  grid-template-columns: 204px minmax(0, 1fr);
  grid-template-areas: 'tabs region';
  grid-template-rows: minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
  height: 100%;
  font-size: var(--text-base);
  user-select: none;
  --pf-pad: clamp(20px, 3vw, 36px);
}
.sd :is(input, textarea, [contenteditable='true']) {
  user-select: text;
}
.settings-region {
  display: flex;
  min-width: 0;
  min-height: 0;
  flex-direction: column;
  grid-area: region;
}
.settings-region-header {
  display: flex;
  align-items: center;
  flex: none;
}
.settings-region-header:has(button) { padding: 12px 0 0; }
.settings-dialog-title {
  flex: 1;
  margin: 0;
  font-family: var(--font-ui);
  font-size: 16px;
  font-weight: 600;
  line-height: 1.4;
  color: var(--fg);
}
.settings-close {
  width: 32px;
  height: 32px;
}
.settings-tabs {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  background: var(--side);
  border-right: var(--p-hairline) solid var(--line);
  grid-area: tabs;
}
.pf-tools {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 15px 12px 10px;
}
.pf-search {
  display: flex;
  align-items: center;
  gap: 6px;
  height: 36px;
  padding: 0 9px;
  border: var(--p-hairline) solid var(--color-line);
  border-radius: 9px;
  background: var(--bg);
  color: var(--muted);
}
.pf-search:focus-within {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px var(--highlight);
}
.pf-search.is-disabled {
  opacity: 0.6;
}
.pf-search input {
  width: 100%;
  min-width: 0;
  border: none;
  outline: none;
  background: transparent;
  color: var(--fg);
  font-size: 13px;
}
.pf-search input:disabled {
  cursor: default;
}
.pf-search-clear {
  flex: none;
  width: 28px;
  min-height: 28px;
  margin-right: -6px;
  padding: 3px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}
.pf-search-clear:hover {
  background: var(--dim);
  color: var(--fg);
}
.pf-search input::placeholder { color: var(--muted); }
.settings-tab-list {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: auto;
  scrollbar-width: none;
  overscroll-behavior: contain;
  padding: 0 10px 12px;
}
.tab {
  display: flex;
  flex: none;
  align-items: center;
  gap: 11px;
  text-align: left;
  min-height: 36px;
  margin: 1px 0;
  padding: 6px 11px;
  border: none;
  border-radius: var(--radius-md);
  background: transparent;
  color: var(--fg);
  font: inherit;
  cursor: pointer;
  transition:
    background var(--duration-fast) var(--ease-out),
    color var(--duration-fast) var(--ease-out);
}
.tab:not(.on) :deep(svg) { color: var(--muted); }
.tab-label {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
}
.tab-badge { margin-left: auto; }
.tab:hover { background: var(--dim); }
.tab[aria-current='page'] {
  background: var(--highlight);
  color: var(--accent);
  font-weight: 600;
}
.tab:focus-visible {
  outline: none;
  box-shadow: var(--p-focus-ring);
}

.body {
  overflow: auto;
  overflow-wrap: anywhere;
  overscroll-behavior: contain;
  scroll-padding: 12px;
  scrollbar-gutter: stable;
  padding: 23px var(--pf-pad) 32px;
  flex: 1;
  min-width: 0;
  min-height: 0;
}
.body.searching > .panel {
  display: none !important;
}
.body :deep(.pf-hit) {
  outline: 2px solid var(--accent);
  outline-offset: 3px;
  border-radius: 5px;
}
.search-results {
  display: flex;
  flex-direction: column;
}
.settings-category-title {
  margin: 0 0 16px;
  font-family: var(--font-ui);
  font-size: 20px;
  font-weight: 600;
  line-height: 1.4;
  color: var(--color-text);
}
.search-empty {
  padding: 18px;
  color: var(--muted);
  font-size: 13px;
  text-align: center;
}
.body::-webkit-scrollbar {
  width: 4px;
}
.body::-webkit-scrollbar-track {
  background: transparent;
}
.body::-webkit-scrollbar-thumb {
  background: transparent;
  border-radius: var(--radius-full);
  transition: background var(--duration-base) var(--ease-out);
}
.body.scrolling::-webkit-scrollbar-thumb {
  background: color-mix(in srgb, var(--color-text) 12%, transparent);
}
.body.scrolling::-webkit-scrollbar-thumb:hover {
  background: color-mix(in srgb, var(--color-text) 25%, transparent);
}
.panel {
  display: block;
}
.sec {
  padding: 0;
}
.sec + .sec {
  margin-top: 23px;
}
.panel > .sec:first-child,
.panel-sections > .sec:first-child {
  padding-top: 0;
}
.sec-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  margin-bottom: var(--space-3);
}

.notification-settings {
  user-select: none;
}
.sec-head .sec-title {
  margin-bottom: 0;
}
.lab-sec-head {
  align-items: center;
  min-height: 24px;
}
.lab-sec-heading {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  column-gap: var(--space-2);
  row-gap: var(--space-05);
  min-width: 0;
}
.lab-sec-desc {
  font-family: var(--font-ui);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
  color: var(--color-text-faint);
}
.lab-beta-toggle {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
  flex: none;
  padding-right: var(--space-4);
}
.lab-beta-toggle-label {
  font-family: var(--font-ui);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
  color: var(--color-text-muted);
  white-space: nowrap;
}

.settings-group > .empty-config {
  padding: var(--space-3);
}
.account-row {
  display: flex;
  align-items: center;
  gap: var(--space-3);
  padding: var(--space-4);
}
.account-name-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
}
.account-level {
  min-width: 0;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
}
.account-meta {
  display: flex;
  flex: 1;
  min-width: 0;
  flex-direction: column;
  gap: 2px;
}
.account-name {
  font-family: var(--font-ui);
  font-size: var(--text-sm);
  font-weight: var(--weight-medium);
  color: var(--color-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.account-sub {
  font-family: var(--font-ui);
  font-size: var(--text-xs);
  line-height: var(--leading-tight);
  color: var(--color-text-faint);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.rvalue.mono {
  font-family: var(--font-mono);
  font-size: var(--text-xs);
}
.app-version-trigger {
  padding: 0;
  border: none;
  background: transparent;
  color: inherit;
  font: inherit;
  text-align: right;
  cursor: default;
}
.app-version-trigger:focus-visible {
  outline: none;
  box-shadow: var(--p-focus-ring);
}

.sd-check {
  color: var(--color-success);
}
.pf-preview {
  display: flex;
  gap: 12px;
  align-items: center;
  padding: 14px 16px;
  margin-bottom: 16px;
  line-height: 1.65;
  border: var(--p-hairline) solid var(--line);
  border-radius: 10px;
  background: var(--soft);
  color: var(--fg);
}
.pf-preview span {
  flex: 1;
  min-width: 0;
  font-family: var(--font-transcript);
  font-size: var(--reading-size);
}
.pf-preview small { white-space: nowrap; font-size: var(--text-xs); }
.pf-footer {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px var(--pf-pad);
  border-top: var(--p-hairline) solid var(--line);
  background: var(--bg);
}
.pf-footer small {
  flex: 1;
  min-width: 0;
  font-size: 12px;
  color: var(--muted);
}
.pf-footer small[data-dirty='true'] { color: var(--sand); }
.pf-footer .ui-button {
  flex: none;
  min-height: 34px;
  font-size: 14px;
}
.pf-footer .ui-button--secondary:not(:hover) { background: transparent; border-color: transparent; }
.pf-footer .ui-button--primary { padding-inline: 20px; }
.pf-footer .ui-button--primary:disabled {
  background: var(--accent);
  color: var(--bg);
  opacity: 0.45;
}

.body :deep(.ui-seg),
.body :deep(.ui-select__trigger),
.body :deep(.ui-button),
.archive-search {
  border-width: var(--p-hairline);
}

.empty-config {
  font-family: var(--font-ui);
  font-size: var(--text-sm);
  color: var(--color-text-muted);
  padding: var(--space-1) 0;
}

@media (max-width: 720px) {
  .sd {
    --pf-pad: 15px;
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto minmax(0, 1fr);
    grid-template-areas:
      'tabs'
      'region';
  }
  .settings-close { height: 44px; width: 44px; }
  .settings-tabs {
    border-right: none;
    border-bottom: var(--p-hairline) solid var(--line);
  }
  .settings-tab-list {
    flex-direction: row;
    gap: 4px;
    padding: 0 12px 8px;
  }
  .body { padding-block: 16px 22px; scrollbar-gutter: auto; }
  .settings-category-title { font-size: 18px; margin-bottom: 12px; }
  .pf-tools { padding: 8px 12px; }
  .pf-search { min-height: 44px; gap: 4px; }
  .pf-search input { font-size: 16px; }
  .tab { white-space: nowrap; min-height: 44px; margin: 0; }
  .pf-preview { gap: 7px; padding: 11px; }
  .pf-footer { padding-block: 8px calc(8px + var(--safe-bottom, 0px)); }
  .pf-footer .ui-button { min-height: 44px; }
  .lab-sec-head { flex-wrap: wrap; }
  .account-row { padding-inline: 0; flex-wrap: wrap; }
  .account-sub { white-space: normal; }
}
@media (max-width: 365px) {
  .pf-search-icon { display: none; }
  .pf-tools { padding-inline: 7px; }
  .pf-footer .ui-button--primary { padding-inline: 12px; }
}
@media (max-height: 420px) {
  .pf-tools { padding-block: 4px; }
  .pf-footer { padding-block: 1px; }
}
.setting-card {
  border: var(--p-hairline) solid var(--line);
  border-radius: 13px;
  overflow: hidden;
  background: var(--bg);
}
.panel-head {
  margin-bottom: var(--space-4);
}
.panel-desc {
  margin: 0;
  font-family: var(--font-ui);
  font-size: var(--text-xs);
  line-height: var(--leading-normal);
  color: var(--color-text-muted);
  max-width: 560px;
}
.archive-toolbar {
  display: flex;
  align-items: center;
  gap: var(--space-3);
  margin-bottom: var(--space-4);
  flex-wrap: wrap;
}
.archive-search {
  flex: 1;
  min-width: 200px;
  height: 36px;
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: 0 var(--space-3);
  border-radius: var(--radius-md);
  border: var(--p-hairline) solid var(--color-line);
  color: var(--color-text-faint);
  font-size: var(--text-xs);
  background: var(--color-surface-overlay);
  transition:
    border-color var(--duration-fast) var(--ease-out),
    box-shadow var(--duration-fast) var(--ease-out);
}
.archive-search:focus-within {
  border-color: var(--color-accent);
  box-shadow: var(--p-focus-ring);
  color: var(--color-text-muted);
}
.archive-search svg {
  width: 15px;
  height: 15px;
  flex: none;
}
.archive-search input {
  width: 100%;
  border: none;
  outline: none;
  background: transparent;
  font: inherit;
  color: var(--color-text);
}
.archive-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}
.archive-card .setting-card {
  margin-bottom: 0;
}
.archive-workspace {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  margin: 0 2px var(--space-2);
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
}
.archive-workspace svg {
  width: 16px;
  height: 16px;
  color: var(--color-text-faint);
  flex: none;
}
.archive-workspace .path {
  font-family: var(--font-ui);
  font-size: var(--text-xs);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.archive-workspace .count {
  margin-left: auto;
  color: var(--color-text-faint);
  font-weight: var(--weight-medium);
  font-size: var(--text-xs);
  flex: none;
}
.archive-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto auto;
  gap: var(--space-3);
  align-items: center;
  padding: var(--space-3) var(--space-4);
  border-top: var(--p-hairline) solid var(--color-line);
}
.archive-row:first-child {
  border-top: none;
}
.archive-row:hover {
  background: var(--color-hover);
}
.archive-meta {
  min-width: 0;
}
.archive-name {
  font-size: var(--text-sm);
  font-weight: var(--weight-medium);
  color: var(--color-text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.archive-time {
  margin-top: 2px;
  font-size: var(--text-xs);
  color: var(--color-text-faint);
  font-family: var(--font-ui);
}
.archive-draining {
  margin-bottom: var(--space-3);
  padding: var(--space-2) var(--space-3);
  border-radius: var(--radius-md);
  background: var(--color-accent-soft);
  color: var(--color-accent-hover);
  font-size: var(--text-xs);
}
.archive-empty {
  padding: var(--space-6) var(--space-4);
  border-radius: var(--radius-xl);
  color: var(--color-text-faint);
  font-size: var(--text-xs);
  text-align: center;
  background: var(--color-surface);
}
@media (max-width: 640px) {
  .archive-toolbar {
    flex-direction: column;
    align-items: stretch;
  }
  .archive-search {
    min-width: 0;
  }
}
</style>

<style>
/* Dialog teleports its panel; keep these rules scoped to this instance, not other dialogs. */
.ui-dialog__overlay:has(> .ui-dialog.settings-dialog) {
  padding: 0;
  align-items: center;
}
.ui-dialog.ui-dialog--fixed-height.settings-dialog {
  width: min(940px, 96vw);
  max-width: min(940px, 96vw);
  height: min(750px, 92dvh);
  max-height: min(96dvh, var(--app-height, 100dvh));
  transition: height var(--duration-slow) var(--ease-in-out);
}
.ui-dialog.settings-dialog > .ui-dialog__head {
  align-items: center;
  padding: 9px 14px 9px 22px;
}
.ui-dialog.settings-dialog > .ui-dialog__body { overflow: hidden; }
.ui-dialog.settings-dialog .bsp-head > .sec-title,
.ui-dialog.settings-dialog .pp-head > .sec-title,
.ui-dialog.settings-dialog .plugins-panel > .pp-panel-title,
.ui-dialog.settings-dialog .rcp-title { display: none; }
.ui-dialog.settings-dialog .pp-head,
.ui-dialog.settings-dialog .pp-toolbar,
.ui-dialog.settings-dialog .pp-tools,
.ui-dialog.settings-dialog .bsp-head { flex-wrap: wrap; }
.ui-dialog.settings-dialog .pp-head { justify-content: flex-end; }
@media (max-width: 720px) {
  .ui-dialog.ui-dialog--fixed-height.settings-dialog {
    width: 100%;
    max-width: calc(100vw - 12px);
    height: min(96dvh, var(--app-height, 100dvh));
    border: var(--p-hairline) solid var(--line);
    border-radius: 14px;
    padding-bottom: 0;
  }
  .ui-dialog.settings-dialog > .ui-dialog__head { padding: 3px 6px 3px 16px; }
}
@media (max-height: 420px) {
  .ui-dialog.ui-dialog--fixed-height.settings-dialog {
    height: var(--app-height, 100dvh);
    max-height: var(--app-height, 100dvh);
  }
  .ui-dialog.settings-dialog > .ui-dialog__head { padding-block: 1px; }
}
@media (prefers-reduced-motion: reduce) {
  .ui-dialog.ui-dialog--fixed-height.settings-dialog {
    transition: none;
  }
}
</style>
