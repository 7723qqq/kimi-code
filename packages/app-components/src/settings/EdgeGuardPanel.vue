<script setup lang="ts">
import { getKimiWebApi } from '@moonshot-ai/app-client/client';
import { configStore } from '@moonshot-ai/app-client/stores';
import type { AppEdgeStatus } from '@moonshot-ai/app-core/api';
import {
  Badge,
  Button,
  Field,
  Icon,
  Input,
  NumberInput,
  Select,
  Switch,
} from '@moonshot-ai/app-ui';
import { computed, onMounted, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';

import SettingsSubpage from './SettingsSubpage.vue';
import { useSettingsSubpage } from './useSettingsSubpage';

type EdgeGuardSubpage = 'runtime' | 'guard' | 'returnShaping' | 'copilot';

const { t } = useI18n();
const store = configStore();
const rootEl = ref<HTMLElement | null>(null);
const subpage = useSettingsSubpage<EdgeGuardSubpage>(() => rootEl.value?.closest('.settings-scroll') ?? null);

const edgeCfg = computed(() => store.config?.edge ?? {});
const cgCfg = computed(() => store.config?.completionGuard ?? {});
const poCfg = computed(() => store.config?.promptOptimizer ?? {});
const drCfg = computed(() => store.config?.draftReview ?? {});

const edgeEnabled = computed(() => edgeCfg.value.enabled !== false);
const edgeMode = computed(() => edgeCfg.value.mode ?? 'auto');
const edgeQuant = computed(() => edgeCfg.value.quant ?? 'nvfp4');
const edgeIdleUnloadSec = ref(600);
const edgeGuardMode = computed(() => edgeCfg.value.guardMode ?? 'shadow');
const edgeFactCardDistill = computed(() => edgeCfg.value.factCardDistill !== false);
const edgeInterferenceThreshold = ref(0.02);
const edgeGuardian = computed(() => edgeCfg.value.guardian !== false);
const edgeGoalJudge = computed(() => edgeCfg.value.goalJudge !== false);
const edgeVisionDigest = computed(() => edgeCfg.value.visionDigest !== false);
const edgeToolSelect = computed(() => edgeCfg.value.toolSelect !== false);
const edgeKnowledgeLearner = computed(() => edgeCfg.value.knowledgeLearner !== false);
const edgeContextProjector = computed(() => edgeCfg.value.contextProjector !== false);
const edgeLocalRefiner = computed(() => edgeCfg.value.localRefiner === true);
const autoReviewReviewer = computed(() => store.config?.autoReview?.reviewer ?? 'llm');

const cgEnabled = computed(() => cgCfg.value.enabled === true);
const cgMode = computed(() => cgCfg.value.mode ?? 'msg_only');
const cgHostVerify = computed(() => cgCfg.value.injectHostVerifyResult !== false);
const cgProactive = computed(() => cgCfg.value.proactiveCheckpoints !== false);
const cgRehydrate = computed(() => cgCfg.value.rehydrateAfterCompaction !== false);
const cgRefinerEnabled = computed(() => cgCfg.value.refinerEnabled === true);
const cgRefinerModel = ref('');

const OPTIMIZER_FOLLOW_EFFORT = '__follow__';
const optimizerEffort = ref(OPTIMIZER_FOLLOW_EFFORT);
const optimizerTimeoutSeconds = ref(90);
const draftReviewTimeoutMinutes = ref(20);
const savingCopilot = ref(false);
const savingGuard = ref(false);
const savingRuntime = ref(false);
const liveStatus = ref<AppEdgeStatus | null>(null);

async function refreshLiveStatus(): Promise<void> {
  try {
    const api = getKimiWebApi() as { getEdgeStatus?: () => Promise<AppEdgeStatus> };
    if (typeof api.getEdgeStatus === 'function') {
      liveStatus.value = await api.getEdgeStatus();
    }
  } catch {
    liveStatus.value = null;
  }
}

onMounted(() => {
  void refreshLiveStatus();
});

const promptPredictionEnabled = computed(
  () => findFlag('prompt_prediction')?.enabled ?? store.experimentalFlags['prompt_prediction'] === true,
);
const promptOptimizerEnabled = computed(
  () => findFlag('prompt_optimizer')?.enabled ?? store.experimentalFlags['prompt_optimizer'] === true,
);
const autoReviewEnabled = computed(
  () => findFlag('auto_review')?.enabled ?? store.experimentalFlags['auto_review'] === true,
);
const associativeMemoryEnabled = computed(
  () => findFlag('associative_memory')?.enabled ?? store.experimentalFlags['associative_memory'] === true,
);
const autoSessionTitleEnabled = computed(() => store.config?.autoSessionTitle !== false);

function findFlag(id: string) {
  return store.experimentalFeatures.find((feature) => feature.id === id);
}

function isFlagLocked(id: string): boolean {
  const f = findFlag(id);
  return f !== undefined && (f.source === 'env' || f.source === 'master-env');
}

watch(
  () => edgeCfg.value,
  (val) => {
    edgeIdleUnloadSec.value = Math.round((val.idleUnloadMs ?? 600_000) / 1000);
    edgeInterferenceThreshold.value = val.interferenceThreshold ?? 0.02;
  },
  { immediate: true },
);

watch(
  () => cgCfg.value.refinerModel,
  (val) => {
    cgRefinerModel.value = val ?? '';
  },
  { immediate: true },
);

watch(
  () => poCfg.value,
  (val) => {
    const eff = val.effort?.trim();
    optimizerEffort.value = eff ? eff : OPTIMIZER_FOLLOW_EFFORT;
    optimizerTimeoutSeconds.value = Math.round((val.timeoutMs ?? 90_000) / 1000);
  },
  { immediate: true },
);

watch(
  () => drCfg.value.timeoutMs,
  (val) => {
    draftReviewTimeoutMinutes.value = Math.max(1, Math.round((val ?? 1_200_000) / 60_000));
  },
  { immediate: true },
);

const runtimeModeOptions = computed(() => [
  { value: 'auto', label: t('settings.edgeGuard.runtime.modeAuto') },
  { value: 'native', label: t('settings.edgeGuard.runtime.modeNative') },
  { value: 'off', label: t('settings.edgeGuard.runtime.modeOff') },
]);

const quantOptions = computed(() => [
  { value: 'nvfp4', label: 'NVFP4 W4×A4 (~3.3 GiB)' },
  { value: 'q4k', label: 'Q4_K_M (~8.1 GiB)' },
]);

const guardModeOptions = computed(() => [
  { value: 'off', label: 'off' },
  { value: 'shadow', label: 'shadow' },
  { value: 'warn', label: 'warn' },
  { value: 'block', label: 'block' },
]);

const cgModeOptions = computed(() => [
  { value: 'off', label: 'off' },
  { value: 'observe', label: 'observe' },
  { value: 'msg_only', label: 'msg_only' },
  { value: 'thinking_only', label: 'thinking_only' },
  { value: 'thinking_and_msg', label: 'thinking_and_msg' },
  { value: 'prefill_thinking', label: 'prefill_thinking' },
]);

const optimizerEffortOptions = computed(() => [
  { value: OPTIMIZER_FOLLOW_EFFORT, label: t('settings.edgeGuard.copilot.followMain') },
  { value: 'off', label: 'off' },
  { value: 'on', label: 'on' },
  { value: 'low', label: 'low' },
  { value: 'medium', label: 'medium' },
  { value: 'high', label: 'high' },
  { value: 'xhigh', label: 'xhigh' },
  { value: 'max', label: 'max' },
]);

const reviewerOptions = computed(() => [
  { value: 'llm', label: 'llm' },
  { value: 'edge_necessary', label: 'edge_necessary (4B)' },
]);

const wireMatrix = computed(() =>
  (liveStatus.value?.wireMatrix ?? []).map((row) => ({
    family: row.label,
    prefill: row.allowPrefillThinking ? 'on' : 'off',
    channel: row.refinerInjectionChannel,
    fold: row.thinkingFoldStrategy,
    cache: `${row.cacheReadMultiplier}x / ${row.cacheWriteMultiplier}x`,
  })),
);

const directoryEntries = computed(() => [
  {
    id: 'runtime' as const,
    title: t('settings.edgeGuard.entries.runtimeTitle'),
    desc: t('settings.edgeGuard.entries.runtimeDesc'),
    badge: edgeEnabled.value ? `${edgeQuant.value.toUpperCase()} · ${edgeMode.value}` : 'off',
  },
  {
    id: 'guard' as const,
    title: t('settings.edgeGuard.entries.guardTitle'),
    desc: t('settings.edgeGuard.entries.guardDesc'),
    badge: cgEnabled.value ? `${cgMode.value} · ${edgeGuardMode.value}` : 'off',
  },
  {
    id: 'returnShaping' as const,
    title: t('settings.edgeGuard.entries.returnShapingTitle'),
    desc: t('settings.edgeGuard.entries.returnShapingDesc'),
    badge: edgeFactCardDistill.value ? 'FactCard ON' : 'FactCard OFF',
  },
  {
    id: 'copilot' as const,
    title: t('settings.edgeGuard.entries.copilotTitle'),
    desc: t('settings.edgeGuard.entries.copilotDesc'),
    badge: `${[promptOptimizerEnabled.value, promptPredictionEnabled.value, autoReviewEnabled.value, associativeMemoryEnabled.value].filter(Boolean).length}/4`,
  },
]);

async function patchEdge(patch: NonNullable<typeof store.config>['edge']): Promise<void> {
  await store.updateConfig({ edge: { ...edgeCfg.value, ...patch } });
  await refreshLiveStatus();
}

async function patchCompletionGuard(
  patch: NonNullable<typeof store.config>['completionGuard'],
): Promise<void> {
  await store.updateConfig({ completionGuard: { ...cgCfg.value, ...patch } });
}

async function saveRuntimeNumeric(): Promise<void> {
  savingRuntime.value = true;
  try {
    const idleMs = Math.max(0, Math.round(edgeIdleUnloadSec.value || 0)) * 1000;
    const thresh = Math.min(1, Math.max(0, Number(edgeInterferenceThreshold.value) || 0.02));
    await patchEdge({ idleUnloadMs: idleMs, interferenceThreshold: thresh });
  } finally {
    savingRuntime.value = false;
  }
}

async function saveGuardRefiner(): Promise<void> {
  savingGuard.value = true;
  try {
    const trimmed = cgRefinerModel.value.trim();
    await patchCompletionGuard({ refinerModel: trimmed.length > 0 ? trimmed : undefined });
  } finally {
    savingGuard.value = false;
  }
}

async function saveCopilotNumeric(): Promise<void> {
  savingCopilot.value = true;
  try {
    const effort =
      optimizerEffort.value === OPTIMIZER_FOLLOW_EFFORT
        ? undefined
        : optimizerEffort.value.trim() || undefined;
    const timeoutMs = Math.min(3600, Math.max(10, Math.round(optimizerTimeoutSeconds.value || 90))) * 1000;
    const drTimeoutMs = Math.max(1, Math.round(draftReviewTimeoutMinutes.value || 20)) * 60_000;
    await store.updateConfig({
      promptOptimizer: { effort, timeoutMs },
      draftReview: { timeoutMs: drTimeoutMs },
    });
  } finally {
    savingCopilot.value = false;
  }
}

async function toggleFlag(id: string, on: boolean): Promise<void> {
  await store.setExperimentalFlag(id, on);
}
</script>

<template>
  <div ref="rootEl" class="eg-root">
    <template v-if="subpage.page.value === null">
      <div class="settings-group eg-dir">
        <button
          v-for="entry in directoryEntries"
          :key="entry.id"
          type="button"
          class="row eg-dir-row"
          :data-settings-subpage-origin="entry.id"
          @click="subpage.open(entry.id, $event.currentTarget)"
        >
          <span class="rlabel">
            {{ entry.title }}
            <span class="hint">{{ entry.desc }}</span>
          </span>
          <span class="eg-dir-end">
            <Badge variant="neutral">{{ entry.badge }}</Badge>
            <Icon name="chevron-right" size="sm" />
          </span>
        </button>
      </div>
    </template>

    <SettingsSubpage
      v-else-if="subpage.page.value === 'runtime'"
      :parent-title="t('settings.tabs.edgeGuard')"
      :title="t('settings.edgeGuard.entries.runtimeTitle')"
      :description="t('settings.edgeGuard.entries.runtimeDesc')"
      @back="subpage.back()"
    >
      <div v-if="liveStatus" class="settings-group eg-status-bar">
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.runtime.liveStatus') }}
            <span class="hint">
              {{ liveStatus.backend ?? 'spark-cuda' }} · {{ liveStatus.quant.toUpperCase() }} · guard={{ liveStatus.guardMode }}
              <template v-if="liveStatus.modelPath"> · {{ liveStatus.modelPath.split(/[\\/]/).pop() }}</template>
            </span>
          </span>
          <Badge :variant="liveStatus.gpuLoaded ? 'success' : liveStatus.active ? 'info' : 'neutral'">
            {{
              liveStatus.gpuLoaded
                ? t('settings.edgeGuard.runtime.statusGpuLoaded')
                : liveStatus.active
                  ? t('settings.edgeGuard.runtime.statusNpuOnly')
                  : t('settings.edgeGuard.runtime.statusIdle')
            }}
          </Badge>
        </div>
      </div>
      <div class="settings-group">
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.runtime.enabled') }}
            <span class="hint">{{ t('settings.edgeGuard.runtime.enabledHint') }}</span>
          </span>
          <Switch
            :model-value="edgeEnabled"
            :label="t('settings.edgeGuard.runtime.enabled')"
            @update:model-value="(v: boolean) => patchEdge({ enabled: v })"
          />
        </div>
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.runtime.mode') }}
            <span class="hint">{{ t('settings.edgeGuard.runtime.modeHint') }}</span>
          </span>
          <Select
            :model-value="edgeMode"
            :options="runtimeModeOptions"
            @update:model-value="(v: string) => patchEdge({ mode: v as 'auto' | 'native' | 'off' })"
          />
        </div>
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.runtime.quant') }}
            <span class="hint">{{ t('settings.edgeGuard.runtime.quantHint') }}</span>
          </span>
          <Select
            :model-value="edgeQuant"
            :options="quantOptions"
            @update:model-value="(v: string) => patchEdge({ quant: v as 'nvfp4' | 'q4k' })"
          />
        </div>
        <div class="row">
          <Field :label="t('settings.edgeGuard.runtime.idleUnload')">
            <NumberInput v-model="edgeIdleUnloadSec" :min="0" :max="86400" :step="30" />
          </Field>
          <Field :label="t('settings.edgeGuard.runtime.interferenceThreshold')">
            <NumberInput v-model="edgeInterferenceThreshold" :min="0" :max="1" :step="0.01" />
          </Field>
          <Button variant="primary" :disabled="savingRuntime" @click="saveRuntimeNumeric">
            {{ t('settings.edgeGuard.save') }}
          </Button>
        </div>
      </div>
      <div class="settings-group eg-modules-group">
        <div class="row">
          <span class="rlabel">{{ t('settings.edgeGuard.modules.guardian') }}</span>
          <Switch
            :model-value="edgeGuardian"
            :label="t('settings.edgeGuard.modules.guardian')"
            @update:model-value="(v: boolean) => patchEdge({ guardian: v })"
          />
        </div>
        <div class="row">
          <span class="rlabel">{{ t('settings.edgeGuard.modules.goalJudge') }}</span>
          <Switch
            :model-value="edgeGoalJudge"
            :label="t('settings.edgeGuard.modules.goalJudge')"
            @update:model-value="(v: boolean) => patchEdge({ goalJudge: v })"
          />
        </div>
        <div class="row">
          <span class="rlabel">{{ t('settings.edgeGuard.modules.visionDigest') }}</span>
          <Switch
            :model-value="edgeVisionDigest"
            :label="t('settings.edgeGuard.modules.visionDigest')"
            @update:model-value="(v: boolean) => patchEdge({ visionDigest: v })"
          />
        </div>
        <div class="row">
          <span class="rlabel">{{ t('settings.edgeGuard.modules.toolSelect') }}</span>
          <Switch
            :model-value="edgeToolSelect"
            :label="t('settings.edgeGuard.modules.toolSelect')"
            @update:model-value="(v: boolean) => patchEdge({ toolSelect: v })"
          />
        </div>
        <div class="row">
          <span class="rlabel">{{ t('settings.edgeGuard.modules.knowledgeLearner') }}</span>
          <Switch
            :model-value="edgeKnowledgeLearner"
            :label="t('settings.edgeGuard.modules.knowledgeLearner')"
            @update:model-value="(v: boolean) => patchEdge({ knowledgeLearner: v })"
          />
        </div>
        <div class="row">
          <span class="rlabel">{{ t('settings.edgeGuard.modules.contextProjector') }}</span>
          <Switch
            :model-value="edgeContextProjector"
            :label="t('settings.edgeGuard.modules.contextProjector')"
            @update:model-value="(v: boolean) => patchEdge({ contextProjector: v })"
          />
        </div>
      </div>
    </SettingsSubpage>

    <SettingsSubpage
      v-else-if="subpage.page.value === 'guard'"
      :parent-title="t('settings.tabs.edgeGuard')"
      :title="t('settings.edgeGuard.entries.guardTitle')"
      :description="t('settings.edgeGuard.entries.guardDesc')"
      @back="subpage.back()"
    >
      <div class="settings-group">
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.guard.enabled') }}
            <span class="hint">{{ t('settings.edgeGuard.guard.enabledHint') }}</span>
          </span>
          <Switch
            :model-value="cgEnabled"
            :label="t('settings.edgeGuard.guard.enabled')"
            @update:model-value="(v: boolean) => patchCompletionGuard({ enabled: v })"
          />
        </div>
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.guard.mode') }}
            <span class="hint">{{ t('settings.edgeGuard.guard.modeHint') }}</span>
          </span>
          <Select
            :model-value="cgMode"
            :options="cgModeOptions"
            @update:model-value="(v: string) => patchCompletionGuard({ mode: v as any })"
          />
        </div>
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.guard.edgeGuardMode') }}
            <span class="hint">{{ t('settings.edgeGuard.guard.edgeGuardModeHint') }}</span>
          </span>
          <Select
            :model-value="edgeGuardMode"
            :options="guardModeOptions"
            @update:model-value="(v: string) => patchEdge({ guardMode: v as any })"
          />
        </div>
        <div class="row">
          <span class="rlabel">{{ t('settings.edgeGuard.guard.hostVerify') }}</span>
          <Switch
            :model-value="cgHostVerify"
            :label="t('settings.edgeGuard.guard.hostVerify')"
            @update:model-value="(v: boolean) => patchCompletionGuard({ injectHostVerifyResult: v })"
          />
        </div>
        <div class="row">
          <span class="rlabel">{{ t('settings.edgeGuard.guard.proactive') }}</span>
          <Switch
            :model-value="cgProactive"
            :label="t('settings.edgeGuard.guard.proactive')"
            @update:model-value="(v: boolean) => patchCompletionGuard({ proactiveCheckpoints: v })"
          />
        </div>
        <div class="row">
          <span class="rlabel">{{ t('settings.edgeGuard.guard.rehydrate') }}</span>
          <Switch
            :model-value="cgRehydrate"
            :label="t('settings.edgeGuard.guard.rehydrate')"
            @update:model-value="(v: boolean) => patchCompletionGuard({ rehydrateAfterCompaction: v })"
          />
        </div>
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.guard.refinerEnabled') }}
            <span class="hint">{{ t('settings.edgeGuard.guard.refinerEnabledHint') }}</span>
          </span>
          <Switch
            :model-value="cgRefinerEnabled"
            :label="t('settings.edgeGuard.guard.refinerEnabled')"
            @update:model-value="(v: boolean) => patchCompletionGuard({ refinerEnabled: v })"
          />
        </div>
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.guard.localRefiner') }}
            <span class="hint">{{ t('settings.edgeGuard.guard.localRefinerHint') }}</span>
          </span>
          <Switch
            :model-value="edgeLocalRefiner"
            :label="t('settings.edgeGuard.guard.localRefiner')"
            @update:model-value="(v: boolean) => patchEdge({ localRefiner: v })"
          />
        </div>
        <div class="row">
          <Field :label="t('settings.edgeGuard.guard.refinerModel')">
            <Input v-model="cgRefinerModel" placeholder="provider/model" />
          </Field>
          <Button variant="primary" :disabled="savingGuard" @click="saveGuardRefiner">
            {{ t('settings.edgeGuard.save') }}
          </Button>
        </div>
      </div>
    </SettingsSubpage>

    <SettingsSubpage
      v-else-if="subpage.page.value === 'returnShaping'"
      :parent-title="t('settings.tabs.edgeGuard')"
      :title="t('settings.edgeGuard.entries.returnShapingTitle')"
      :description="t('settings.edgeGuard.entries.returnShapingDesc')"
      @back="subpage.back()"
    >
      <div class="settings-group">
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.returnShaping.factCardDistill') }}
            <span class="hint">{{ t('settings.edgeGuard.returnShaping.factCardDistillHint') }}</span>
          </span>
          <Switch
            :model-value="edgeFactCardDistill"
            :label="t('settings.edgeGuard.returnShaping.factCardDistill')"
            @update:model-value="(v: boolean) => patchEdge({ factCardDistill: v })"
          />
        </div>
      </div>
      <div class="eg-matrix-wrap">
        <table class="eg-matrix">
          <thead>
            <tr>
              <th>{{ t('settings.edgeGuard.returnShaping.colFamily') }}</th>
              <th>{{ t('settings.edgeGuard.returnShaping.colPrefill') }}</th>
              <th>{{ t('settings.edgeGuard.returnShaping.colChannel') }}</th>
              <th>{{ t('settings.edgeGuard.returnShaping.colFold') }}</th>
              <th>{{ t('settings.edgeGuard.returnShaping.colCache') }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="row in wireMatrix" :key="row.family">
              <td>{{ row.family }}</td>
              <td>{{ row.prefill }}</td>
              <td>{{ row.channel }}</td>
              <td>{{ row.fold }}</td>
              <td>{{ row.cache }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </SettingsSubpage>

    <SettingsSubpage
      v-else-if="subpage.page.value === 'copilot'"
      :parent-title="t('settings.tabs.edgeGuard')"
      :title="t('settings.edgeGuard.entries.copilotTitle')"
      :description="t('settings.edgeGuard.entries.copilotDesc')"
      @back="subpage.back()"
    >
      <div class="settings-group">
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.copilot.promptOptimizer') }}
            <span class="hint">{{ t('settings.edgeGuard.copilot.promptOptimizerHint') }}</span>
          </span>
          <Switch
            :model-value="promptOptimizerEnabled"
            :disabled="isFlagLocked('prompt_optimizer')"
            :label="t('settings.edgeGuard.copilot.promptOptimizer')"
            @update:model-value="(v: boolean) => toggleFlag('prompt_optimizer', v)"
          />
        </div>
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.copilot.promptPrediction') }}
            <span class="hint">{{ t('settings.edgeGuard.copilot.promptPredictionHint') }}</span>
          </span>
          <Switch
            :model-value="promptPredictionEnabled"
            :disabled="isFlagLocked('prompt_prediction')"
            :label="t('settings.edgeGuard.copilot.promptPrediction')"
            @update:model-value="(v: boolean) => toggleFlag('prompt_prediction', v)"
          />
        </div>
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.copilot.autoReview') }}
            <span class="hint">{{ t('settings.edgeGuard.copilot.autoReviewHint') }}</span>
          </span>
          <Switch
            :model-value="autoReviewEnabled"
            :disabled="isFlagLocked('auto_review')"
            :label="t('settings.edgeGuard.copilot.autoReview')"
            @update:model-value="(v: boolean) => toggleFlag('auto_review', v)"
          />
        </div>
        <div class="row">
          <span class="rlabel">{{ t('settings.edgeGuard.copilot.autoReviewReviewer') }}</span>
          <Select
            :model-value="autoReviewReviewer"
            :options="reviewerOptions"
            @update:model-value="
              (v: string) =>
                store.updateConfig({
                  autoReview: {
                    ...store.config?.autoReview,
                    reviewer: v as 'llm' | 'edge_necessary',
                  },
                })
            "
          />
        </div>
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.copilot.associativeMemory') }}
            <span class="hint">{{ t('settings.edgeGuard.copilot.associativeMemoryHint') }}</span>
          </span>
          <Switch
            :model-value="associativeMemoryEnabled"
            :disabled="isFlagLocked('associative_memory')"
            :label="t('settings.edgeGuard.copilot.associativeMemory')"
            @update:model-value="(v: boolean) => toggleFlag('associative_memory', v)"
          />
        </div>
        <div class="row">
          <span class="rlabel">
            {{ t('settings.edgeGuard.copilot.autoSessionTitle') }}
          </span>
          <Switch
            :model-value="autoSessionTitleEnabled"
            :label="t('settings.edgeGuard.copilot.autoSessionTitle')"
            @update:model-value="(v: boolean) => store.updateConfig({ autoSessionTitle: v })"
          />
        </div>
        <div class="row">
          <Field :label="t('settings.edgeGuard.copilot.optimizerEffort')">
            <Select v-model="optimizerEffort" :options="optimizerEffortOptions" />
          </Field>
          <Field :label="t('settings.edgeGuard.copilot.optimizerTimeout')">
            <NumberInput v-model="optimizerTimeoutSeconds" :min="10" :max="3600" :step="5" />
          </Field>
        </div>
        <div class="row">
          <Field :label="t('settings.edgeGuard.copilot.draftReviewTimeout')">
            <NumberInput v-model="draftReviewTimeoutMinutes" :min="1" :max="120" :step="1" />
          </Field>
          <Button variant="primary" :disabled="savingCopilot" @click="saveCopilotNumeric">
            {{ t('settings.edgeGuard.save') }}
          </Button>
        </div>
      </div>
    </SettingsSubpage>
  </div>
</template>

<style scoped src="./settings-common.css"></style>
<style scoped>
.eg-status-bar {
  margin-bottom: var(--space-3);
}
.eg-modules-group {
  margin-top: var(--space-3);
}
.eg-dir-row {
  width: 100%;
  border: none;
  background: transparent;
  text-align: left;
  cursor: pointer;
}
.eg-dir-row:hover {
  background: var(--color-hover);
}
.eg-dir-end {
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
  color: var(--color-text-muted);
}
.eg-matrix-wrap {
  margin-top: var(--space-4);
  overflow-x: auto;
  border-radius: var(--radius-xl);
  background: var(--color-surface);
  padding: var(--space-3);
}
.eg-matrix {
  width: 100%;
  border-collapse: collapse;
  font-family: var(--font-ui);
  font-size: var(--text-xs);
  color: var(--color-text);
}
.eg-matrix th,
.eg-matrix td {
  padding: var(--space-2);
  text-align: left;
  border-bottom: var(--p-hairline) solid var(--color-line);
}
.eg-matrix th {
  color: var(--color-text-muted);
  font-weight: var(--weight-medium);
}
.eg-matrix tr:last-child td {
  border-bottom: none;
}
</style>
