<script setup lang="ts">
import { Input, SegmentedControl } from '@moonshot-ai/app-ui';
import { computed, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';

import { compactionSettings, type CompactionTriggerMode } from './compaction';

const props = defineProps<{ loopControl?: unknown }>();
const emit = defineEmits<{
  update: [patch: {
    compaction_trigger_mode: CompactionTriggerMode;
    compaction_trigger_turns?: number;
    compaction_trigger_ratio?: number;
  }];
}>();
const { t } = useI18n();
const settings = computed(() => compactionSettings(props.loopControl));
const byTurns = computed(() => settings.value.mode === 'turns');
const label = computed(() => byTurns.value ? t('settings.compactionTurns') : t('settings.compactionRatio'));
const saved = computed(() => byTurns.value
  ? settings.value.turns
  : Number((settings.value.ratio * 100).toFixed(10)));
const draft = ref<string>();
const invalid = computed(() => {
  if (draft.value === undefined) return false;
  const text = draft.value.trim();
  const value = Number(text);
  return byTurns.value
    ? !/^\d+$/.test(text) || !Number.isSafeInteger(value) || value < 1 || value > 999
    : !/^\d+(\.\d+)?$/.test(text) || value < 50 || value > 99;
});

watch([byTurns, saved], () => { draft.value = undefined; });

defineExpose({ byTurns });

function selectMode(mode: string): void {
  draft.value = undefined;
  if (mode === 'turns') {
    emit('update', { compaction_trigger_mode: mode, compaction_trigger_turns: settings.value.turns });
  } else if (mode === 'tokens') {
    emit('update', { compaction_trigger_mode: mode });
  }
}

function commit(): void {
  if (draft.value === undefined || invalid.value) return;
  const value = Number(draft.value);
  draft.value = undefined;
  if (value === saved.value) return;
  emit('update', byTurns.value
    ? { compaction_trigger_mode: 'turns', compaction_trigger_turns: value }
    : { compaction_trigger_mode: 'tokens', compaction_trigger_ratio: value / 100 });
}
</script>

<template>
  <section class="sec compaction-settings">
    <h3 class="sec-title">{{ t('settings.compactionSection') }}</h3>
    <div class="settings-group">
      <div class="row">
        <span class="rlabel">{{ t('settings.compactionTrigger') }}</span>
        <SegmentedControl
          data-pf="compressMode"
          :model-value="settings.mode"
          :aria-label="t('settings.compactionTrigger')"
          :options="[
            { value: 'tokens', label: t('settings.compactionByTokens') },
            { value: 'turns', label: t('settings.compactionByTurns') },
          ]"
          @update:model-value="selectMode"
        />
      </div>
      <div class="row">
        <span class="rlabel">
          {{ label }}
          <span v-if="invalid" class="hint error" role="alert">
            {{ byTurns ? t('settings.compactionTurnsError') : t('settings.compactionRatioError') }}
          </span>
          <span v-else class="hint">
            {{ byTurns ? t('settings.compactionTurnsHint') : t('settings.compactionRatioHint') }}
          </span>
        </span>
        <div class="threshold">
          <Input
            :key="settings.mode"
            class="pf-num"
            :data-pf-num="byTurns ? 'compressTurns' : 'compressRatio'"
            :model-value="draft ?? saved"
            :inputmode="byTurns ? 'numeric' : 'decimal'"
            :aria-label="label"
            :aria-invalid="invalid"
            :error="invalid"
            size="sm"
            @update:model-value="draft = $event"
            @blur="commit"
            @keydown.enter.prevent="commit"
            @keydown.esc.stop="draft = undefined"
          />
          <span>{{ byTurns ? t('settings.compactionTurnsUnit') : '%' }}</span>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped src="./settings-common.css"></style>
<style scoped>
.hint {
  font-size: var(--text-xs);
  font-weight: var(--weight-regular);
  line-height: var(--leading-normal);
  color: var(--color-text-muted);
}
.error { color: var(--color-danger); }
.threshold {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex: none;
  color: var(--color-text-muted);
  font-size: var(--text-sm);
}
.threshold input { text-align: right; font-variant-numeric: tabular-nums; }
.threshold .pf-num { width: 112px; }
</style>
