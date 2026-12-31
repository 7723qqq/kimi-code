<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import type { WorkspaceGroup, WorkspaceView } from '@moonshot-ai/app-core/client/types';
import { nativePath } from '@moonshot-ai/app-core/lib';
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import { hostsStore, workspacesStore } from '@moonshot-ai/app-client/stores';
import WorkspaceIcon from '../WorkspaceIcon.vue';
import { useWorkspaceRename } from './useWorkspaceRename';
import { useSessionDrag } from '../composables/useSessionDrag';
import { Icon, IconButton, isImeKeyEvent } from '@moonshot-ai/app-ui';
import { computed } from 'vue';

const { t } = useI18n();

const props = defineProps<{
  groups: WorkspaceGroup[];
  query: string;
  picked: number;
  reorderable: boolean;
  wsMenuOpenId: string | null;
  workspaceHoverEnabled?: boolean;
}>();

const emit = defineEmits<{
  createInWorkspace: [workspaceId: string];
  dragOver: [event: DragEvent, workspaceId: string];
  dropGroup: [workspaceId: string];
  openMenu: [workspace: WorkspaceView, event: MouseEvent];
  toggleMenu: [workspace: WorkspaceView, event: MouseEvent];
  workspaceHoverStart: [workspace: WorkspaceView, anchor: { right: number; top: number }];
  workspaceHoverEnd: [];
}>();

const workspaces = workspacesStore();
const { startWorkspaceDrag, endWorkspaceDrag, workspaceDragOver, workspaceDragId } = useSessionDrag();
function canMove(id: string): boolean {
  return props.reorderable && !workspaces.pinnedWorkspaceIds.includes(id) && renamingId.value === null;
}
const client = useKimiWebClient();

const pickedId = computed(() => props.groups.filter((g) => !hostsStore().blocked(g.workspace.hostId))[props.picked]?.workspace.id);
const activeWorkspaceId = computed(() => workspaces.activeWorkspaceId);

const {
  renamingId,
  renameValue,
  renameInputRef,
  confirmRenameWorkspace,
  cancelRenameWorkspace,
} = useWorkspaceRename();

function onDirRenameEnter(e: KeyboardEvent): void {
  if (isImeKeyEvent(e)) return;
  confirmRenameWorkspace();
}

function setRenameInputRef(el: unknown): void {
  renameInputRef.value = el instanceof HTMLInputElement ? el : null;
}

function onWorkspaceMouseEnter(workspace: WorkspaceView, event: MouseEvent): void {
  if (!props.workspaceHoverEnabled || props.wsMenuOpenId !== null || renamingId.value === workspace.id) return;
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  emit('workspaceHoverStart', workspace, { right: rect.right, top: rect.top });
}

function onWorkspaceMouseLeave(): void {
  emit('workspaceHoverEnd');
}

function onDirClick(workspace: WorkspaceView): void {
  emit('workspaceHoverEnd');
  if (hostsStore().blocked(workspace.hostId)) {
    client.notify({ severity: 'warning', title: t('sidebar.remoteHostUnavailable') });
    return;
  }
  emit('createInWorkspace', workspace.id);
}
</script>

<template>
  <div
    v-for="g in groups"
    :key="g.workspace.id"
    class="ws-dir"
    :data-ws-id="g.workspace.id"
    :class="{
      on: g.workspace.id === activeWorkspaceId || pickedId === g.workspace.id,
      'host-unavailable': hostsStore().unavailable(g.workspace.hostId),
      dragging: workspaceDragId === g.workspace.id,
      'drop-before': workspaceDragOver?.id === g.workspace.id && workspaceDragOver.position === 'before',
      'drop-after': workspaceDragOver?.id === g.workspace.id && workspaceDragOver.position === 'after',
    }"
    :draggable="canMove(g.workspace.id)"
    @dragstart="canMove(g.workspace.id) && startWorkspaceDrag(g.workspace.id, $event)"
    @dragover="canMove(g.workspace.id) && emit('dragOver', $event, g.workspace.id)"
    @drop="canMove(g.workspace.id) && emit('dropGroup', g.workspace.id)"
    @dragend="endWorkspaceDrag"
    @mouseenter="onWorkspaceMouseEnter(g.workspace, $event)"
    @mouseleave="onWorkspaceMouseLeave"
    @contextmenu="emit('openMenu', g.workspace, $event)"
  >
    <div class="ws-dir-row">
      <input
        v-if="renamingId === g.workspace.id"
        :ref="setRenameInputRef"
        v-model="renameValue"
        class="ws-dir-rename"
        type="text"
        @keydown.enter.stop="onDirRenameEnter"
        @keydown.esc.stop="!isImeKeyEvent($event) && cancelRenameWorkspace()"
        @blur="confirmRenameWorkspace()"
        @click.stop
      />
      <button
        v-else
        type="button"
        class="ws-dir-open"
        :title="nativePath(g.workspace.root)"
        :aria-label="t('sidebar.newInProject', { name: g.workspace.name })"
        :disabled="hostsStore().blocked(g.workspace.hostId)"
        @click="onDirClick(g.workspace)"
      >
        <WorkspaceIcon class="ws-dir-icon" :host-id="g.workspace.hostId" status="all" />
        <span class="ws-dir-caption">
          <span class="ws-dir-name">{{ g.workspace.name }}</span>
          <small class="ws-dir-sub">{{ nativePath(g.workspace.root) }}</small>
        </span>
      </button>
      <span class="ws-dir-act">
        <IconButton
          v-if="renamingId !== g.workspace.id"
          class="gh-more"
          :class="{ open: wsMenuOpenId === g.workspace.id }"
          size="sm"
          :label="t('sidebar.projectOptions', { name: g.workspace.name })"
          :tooltip="t('sidebar.options')"
          aria-haspopup="menu"
          :aria-expanded="wsMenuOpenId === g.workspace.id"
          @click.stop="emit('toggleMenu', g.workspace, $event)"
        >
          <Icon name="dots-horizontal" />
        </IconButton>
      </span>
    </div>
    <div class="ws-dir-count">
      {{ hostsStore().unavailable(g.workspace.hostId) ? t('sidebar.remoteHostUnavailable') : t('sidebar.projectCount', { count: g.workspace.sessionCount }) }}
    </div>
  </div>
  <div v-if="groups.length === 0" class="empty">
    {{ query ? t('sidebar.searchNoResults') : t('workspace.noWorkspace') }}
  </div>
</template>

<style scoped>
.ws-dir {
  display: block;
  user-select: none;
}
.ws-dir.on .ws-dir-row { background: var(--highlight); }
.ws-dir.dragging { opacity: 0.5; }
.ws-dir.drop-before { box-shadow: inset 0 2px var(--accent); }
.ws-dir.drop-after { box-shadow: inset 0 -2px var(--accent); }
.ws-dir + .ws-dir {
  margin-top: 9px;
}
.ws-dir-row {
  display: flex;
  align-items: center;
  gap: 1px;
  padding: 4px;
  min-width: 0;
  border-radius: 10px;
  background: color-mix(in oklch, var(--bg) 56%, transparent);
  border: 1px solid var(--line);
}
.ws-dir-open {
  display: flex;
  gap: 7px;
  align-items: center;
  flex: 1;
  min-width: 0;
  padding: 4px 5px;
  text-align: left;
  background: transparent;
  border: none;
  border-radius: 7px;
  cursor: pointer;
}
.ws-dir-open:disabled { opacity: 0.55; cursor: not-allowed; }
.ws-dir-open:hover:not(:disabled) { background: var(--dim); }
.ws-dir-caption { display: grid; min-width: 0; gap: 2px; }
.ws-dir-icon {
  flex: none;
  color: var(--color-text-muted);
}
.ws-dir.host-unavailable .ws-dir-name { color: var(--color-text-faint); }
.ws-dir-name {
  flex: 1;
  min-width: 0;
  font-size: var(--text-sm);
  font-weight: 600;
  line-height: 1.55;
  color: var(--fg);
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.ws-dir-act .gh-more {
  width: var(--sb-btn);
  height: var(--sb-btn);
}
.ws-dir-rename {
  flex: 1;
  min-width: 0;
  font-family: var(--font-ui);
  font-size: var(--text-sm);
  font-weight: var(--weight-caption);
  color: var(--color-text);
  background: var(--color-bg);
  border: var(--p-hairline) solid var(--color-accent);
  border-radius: var(--radius-sm);
  padding: 2px 5px;
  outline: none;
}
.ws-dir-sub,
.ws-dir-count {
  color: var(--muted);
  font: 400 var(--text-xs)/1.55 var(--font-ui);
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.ws-dir-count { margin: 2px 0 4px 8px; }
.host-unavailable .ws-dir-count { color: var(--red); }
</style>

<style scoped src="./sidebar-empty.css"></style>
