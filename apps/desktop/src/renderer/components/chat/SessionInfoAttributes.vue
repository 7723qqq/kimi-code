<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { sessionsStore } from '@moonshot-ai/app-client/stores';
import type { PermissionMode } from '@moonshot-ai/app-core/client/types';

export interface SessionAttributes {
  permission?: PermissionMode;
  thinking: boolean;
  planMode: boolean;
  queued: number;
  goal?: string;
}

const permissionLabels = {
  manual: 'status.permissionManual',
  auto: 'status.permissionAuto',
  yolo: 'status.permissionYolo',
  unrestricted: 'status.permissionUnrestricted',
} as const;
const props = withDefaults(defineProps<{ sessionId: string; running?: boolean; attributes?: SessionAttributes }>(), { running: false });
const { t } = useI18n();

const session = computed(() => sessionsStore().sessions.find((item) => item.id === props.sessionId));
const pending = computed(() => {
  const kind = session.value?.pendingInteraction;
  if (kind === 'approval') return t('inspector.sessionInfo.pendingApproval');
  if (kind === 'question') return t('inspector.sessionInfo.pendingQuestion');
  return '';
});
const stateLabel = computed(() =>
  props.running || session.value?.busy === true
    ? t('inspector.sessionInfo.stateRunning')
    : t('inspector.sessionInfo.stateIdle'),
);
</script>

<template>
  <section class="si-attributes">
    <div v-if="pending" class="pend-note">{{ pending }}</div>
    <div class="si-card-title">{{ t('inspector.sessionInfo.attributesCard') }}</div>
    <div class="si-row"><span>{{ t('inspector.sessionInfo.sessionState') }}</span><b>{{ stateLabel }}</b></div>
    <template v-if="attributes">
      <div class="si-row">
        <span>{{ t('inspector.sessionInfo.permission') }}</span>
        <b>{{ attributes.permission ? t(permissionLabels[attributes.permission]) : t('inspector.sessionInfo.none') }}</b>
      </div>
      <div class="si-row">
        <span>{{ t('inspector.sessionInfo.thinking') }}</span>
        <b>{{ t(attributes.thinking ? 'inspector.sessionInfo.on' : 'inspector.sessionInfo.off') }}</b>
      </div>
      <div class="si-row">
        <span>{{ t('inspector.sessionInfo.planMode') }}</span>
        <b>{{ t(attributes.planMode ? 'inspector.sessionInfo.on' : 'inspector.sessionInfo.off') }}</b>
      </div>
      <div class="si-row">
        <span>{{ t('inspector.sessionInfo.queuedMessages') }}</span>
        <b>{{ t('inspector.sessionInfo.queuedCount', { n: attributes.queued }) }}</b>
      </div>
    </template>
    <div class="si-row"><span>{{ t('inspector.sessionInfo.sessionId') }}</span><code :title="sessionId">{{ sessionId }}</code></div>
    <div v-if="attributes?.goal" class="si-row">
      <span>{{ t('inspector.sessionInfo.goal') }}</span><b :title="attributes.goal">{{ attributes.goal }}</b>
    </div>
  </section>
</template>

<style scoped>
.si-attributes { min-width: 0; display: grid; gap: var(--space-1-5); }
.si-card-title { color: var(--color-text); font-size: var(--text-xs); font-weight: var(--weight-medium); }
.pend-note { padding: 7px 9px; border-radius: var(--radius-sm); background: var(--color-warning-soft); color: var(--color-warning); font-size: var(--text-xs); }
.si-row { display: flex; align-items: baseline; justify-content: space-between; gap: 10px; min-width: 0; font-size: var(--text-xs); }
.si-row > span:first-child { flex: none; color: var(--color-text-muted); }
.si-row b, .si-row code { min-width: 0; font-weight: var(--weight-medium); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.si-row code { font-family: var(--font-mono); color: var(--color-accent); }
</style>
