<script setup lang="ts">
import { computed, onScopeDispose, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { useContextInspector } from '@moonshot-ai/app-core';
import type { CompactPhase } from '@moonshot-ai/app-components/support';
import { isWorktreeSession } from '@moonshot-ai/app-core/lib';
import { sessionInfoStore, sessionsStore } from '@moonshot-ai/app-client/stores';
import type { PanelTab } from '@moonshot-ai/app-client/composables';
import type { PanelLauncherType } from '@moonshot-ai/app-client/panel';
import ContextInspectorDialog from '../../inspector/ContextInspectorDialog.vue';
import { Icon, IconButton } from '@moonshot-ai/app-ui';
import SessionInfoAttributes, { type SessionAttributes } from './SessionInfoAttributes.vue';
import SessionInfoContext from './SessionInfoContext.vue';
import SessionInfoFolder from './SessionInfoFolder.vue';
import SessionInfoTabs from './SessionInfoTabs.vue';
import type { SessionInfoMode } from '../../composables/useSessionInfoLayout';
import type { PanelLauncherItem } from '../../lib/panelLauncher';

const props = withDefaults(defineProps<{
  sessionId: string;
  mode: SessionInfoMode;
  ctxUsed?: number;
  ctxMax?: number;
  loopControl?: unknown;
  modelId?: string;
  running?: boolean;
  hasMessages?: boolean;
  compactPhase?: CompactPhase;
  tabs?: PanelTab[];
  available?: PanelLauncherItem[];
  attributes?: SessionAttributes;
}>(), {
  running: false,
  hasMessages: true,
  compactPhase: 'idle',
  tabs: () => [],
  available: () => [],
});

const emit = defineEmits<{
  close: [];
  closeTab: [id: string];
  projectInfo: [];
  openPr: [url: string];
  openDiff: [root: string];
  activate: [id: string];
  open: [type: PanelLauncherType];
  showTabs: [];
  compact: [];
}>();

const { t } = useI18n();
const { contextInspectorEnabled } = useContextInspector();
const store = sessionInfoStore();
const rows = computed(() => store.rows(props.sessionId));
const ownWorktreeSession = computed(() => {
  const session = sessionsStore().sessions.find((item) => item.id === props.sessionId);
  return session !== undefined && isWorktreeSession(session);
});
const contextState = computed(() => store.contextState?.(props.sessionId));
const showFolders = ref(false);
const inspectorOpen = ref(false);
const primaryRoot = computed(() => (rows.value.find((row) => row.primary) ?? rows.value[0])?.path ?? '');
let folderLoadingTimer: ReturnType<typeof setTimeout> | undefined;
watch(() => rows.value.map(row => row.state.status), (statuses) => {
  if (folderLoadingTimer !== undefined) clearTimeout(folderLoadingTimer);
  folderLoadingTimer = undefined;
  showFolders.value = statuses.some(status => status === 'ready' || status === 'error');
  if (showFolders.value || !statuses.includes('loading')) return;
  folderLoadingTimer = setTimeout(() => {
    showFolders.value = true;
    folderLoadingTimer = undefined;
  }, 150);
}, { immediate: true });
onScopeDispose(() => {
  if (folderLoadingTimer !== undefined) clearTimeout(folderLoadingTimer);
});
const folderSignature = computed(() =>
  JSON.stringify(store.foldersForSession(props.sessionId).map(folder => [folder.path, folder.primary])),
);

watch(
  [() => props.sessionId, folderSignature],
  ([sessionId], _previous, onCleanup) => {
    void store.observe(sessionId, store.foldersForSession(sessionId));
    onCleanup(() => store.unobserve(sessionId));
  },
  { immediate: true },
);

watch(
  [() => props.sessionId, contextInspectorEnabled],
  ([sessionId, enabled], _previous, onCleanup) => {
    if (!sessionId || !enabled) return;
    void store.observeContext?.(sessionId);
    onCleanup(() => store.unobserveContext?.(sessionId));
  },
  { immediate: true },
);

watch(
  () => [props.ctxUsed, props.ctxMax, props.modelId, props.running, props.compactPhase] as const,
  ([used, max, model, running, phase], [prevUsed, prevMax, prevModel, prevRunning, prevPhase]) => {
    if (!props.sessionId || !contextInspectorEnabled.value) return;
    const contextChanged = used !== prevUsed || max !== prevMax || model !== prevModel;
    const settled = (prevRunning === true && !running) || (prevPhase === 'compacting' && phase !== 'compacting');
    if (contextChanged || settled) {
      void store.refreshContext?.(props.sessionId);
    }
  },
);

watch([() => props.sessionId, contextInspectorEnabled], () => {
  inspectorOpen.value = false;
});

function retryFolders(): void {
  void store.refresh(props.sessionId);
}

function openChanges(): void {
  if (!primaryRoot.value) return;
  emit('openDiff', primaryRoot.value);
}
</script>

<template>
  <aside class="session-info" :class="`is-${mode}`" data-testid="sessionInfoPanel" role="complementary" :aria-label="t('header.sessionInfo')">
    <div class="si-body">
      <div class="si-head">
        <strong>{{ t('inspector.sessionInfo.title') }}</strong>
        <IconButton :label="t('header.hideSessionInfo')" @click="emit('close')">
          <Icon name="close" size="sm" />
        </IconButton>
      </div>
      <div v-if="showFolders" class="si-folders si-card">
        <div class="si-card-title"><Icon name="folder" size="sm" /> {{ t('inspector.sessionInfo.projectCard') }}</div>
        <SessionInfoFolder
          v-for="row in rows"
          :key="row.path"
          :row="row"
          :own-worktree="row.primary && ownWorktreeSession"
          :show-primary-badge="rows.length > 1"
          :show-path="mode === 'floating'"
          @open-pr="(url) => emit('openPr', url)"
          @open-diff="(root) => emit('openDiff', root)"
          @retry="retryFolders"
        />
        <div class="si-actions">
          <button type="button" class="si-action" :disabled="!primaryRoot" @click="openChanges">{{ t('inspector.sessionInfo.viewChanges') }}</button>
          <button type="button" class="si-action" :disabled="!available.some(item => item.type === 'files' && !item.disabled)" @click="emit('open', 'files')">{{ t('panel.projectInfoViewFiles') }}</button>
          <button type="button" class="si-action" @click="emit('projectInfo')">{{ t('panel.projectInfoTitle') }}</button>
        </div>
      </div>
      <SessionInfoContext
        v-if="sessionId && contextInspectorEnabled"
        :floating="mode === 'floating'"
        :state="contextState"
        :model-id="modelId"
        :ctx-used="ctxUsed"
        :ctx-max="ctxMax"
        :loop-control="loopControl"
        :can-compact="Boolean(sessionId) && hasMessages"
        :compact-phase="compactPhase"
        @compact="emit('compact')"
        @open-context="inspectorOpen = true"
      />
      <SessionInfoTabs
        :floating="mode === 'floating'"
        :tabs="tabs"
        :available="available"
        @activate="(id) => emit('activate', id)"
        @close-tab="id => emit('closeTab', id)"
        @open="(type) => emit('open', type)"
        @show-tabs="emit('showTabs')"
      />
      <SessionInfoAttributes v-if="sessionId" class="si-card" :session-id="sessionId" :running="running" :attributes="attributes" />
    </div>
    <ContextInspectorDialog
      v-if="inspectorOpen && sessionId"
      :session-id="sessionId"
      @close="inspectorOpen = false"
    />
  </aside>
</template>

<style scoped>
.session-info { box-sizing: border-box; flex: none; min-height: 0; color: var(--color-text); }
.session-info.is-sidebar {
  width: 280px;
  overflow-x: hidden;
  overflow-y: auto;
  border-left: var(--p-hairline) solid var(--color-line);
  background: var(--color-bg);
}
.session-info.is-sidebar > .si-body { width: calc(280px - var(--p-hairline)); }
.session-info.is-floating {
  position: absolute;
  z-index: var(--z-sticky);
  top: 6px;
  right: 14px;
  width: 300px;
  max-width: calc(100% - var(--space-6));
  max-height: calc(100% - var(--space-6));
  overflow-y: auto;
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-lg);
  background: var(--color-surface-raised);
  box-shadow: var(--sheet);
}
.si-body { display: grid; gap: var(--space-2); padding: var(--space-3); }
.si-head { display: flex; align-items: center; justify-content: space-between; min-height: 24px; font-size: var(--text-sm); }
.si-card { display: grid; gap: var(--space-2); padding: var(--space-2) var(--space-3); border: var(--p-hairline) solid var(--color-line); border-radius: var(--radius-md); background: var(--color-surface); }
.si-card-title { display: flex; align-items: center; gap: var(--space-1); color: var(--color-text); font-size: var(--text-xs); font-weight: var(--weight-medium); }
.si-folders { position: relative; min-height: 0; min-width: 0; }
.si-actions { display: flex; flex-wrap: wrap; gap: var(--space-1); }
.si-action { min-height: 26px; padding: 4px var(--space-2); border: var(--p-hairline) solid var(--color-line); border-radius: var(--radius-sm); background: transparent; color: var(--color-text); font: inherit; font-size: var(--text-xs); cursor: pointer; }
.si-action:hover:not(:disabled) { background: var(--color-hover); }
.si-action:disabled { color: var(--color-text-faint); cursor: default; }
.si-action:focus-visible { outline: none; box-shadow: var(--p-focus-ring); }
.session-info :deep(.sif) { padding: 0 var(--space-2); margin: 0; border: var(--p-hairline) solid var(--color-line); border-radius: var(--radius-md); background: var(--color-bg); }
.session-info :deep(.sif-line) { min-height: 24px; }
@media (max-width: 640px) {
  .session-info.is-floating { top: 6px; right: 8px; left: 8px; width: auto; max-width: none; max-height: calc(100% - 20px); }
}
</style>
