<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import type { WorkspaceView } from '@moonshot-ai/app-core/client/types';
import { nativePath } from '@moonshot-ai/app-core/lib';
import { openHostSettings } from '@moonshot-ai/app-client/composables';
import { openWorktrees } from '@moonshot-ai/app-client/contracts';
import { hostsStore, workspacesStore } from '@moonshot-ai/app-client/stores';
import { Icon, Menu, MenuItem } from '@moonshot-ai/app-ui';
import { useAnchoredMenu } from '../composables/useAnchoredMenu';
import { useSidebarMenu } from './useSidebarMenu';

const { t } = useI18n();

const props = withDefaults(
  defineProps<{
    canEdit?: boolean;
    manualSort?: boolean;
    orderIds?: string[];
  }>(),
  { canEdit: false, manualSort: false, orderIds: () => [] },
);

const emit = defineEmits<{
  pin: [workspace: WorkspaceView];
  copyPath: [workspace: WorkspaceView];
  createSession: [workspace: WorkspaceView];
  rename: [workspace: WorkspaceView];
  edit: [workspace: WorkspaceView];
  moveUp: [workspace: WorkspaceView];
  moveDown: [workspace: WorkspaceView];
  remove: [workspace: WorkspaceView];
  'update:openId': [id: string | null];
}>();

const store = workspacesStore();
const target = ref<WorkspaceView | null>(null);
const via = ref<'toggle' | 'context'>('toggle');
const menuRef = ref<InstanceType<typeof Menu> | null>(null);
const { open, menuStyle, showAnchored, openAt, close } = useAnchoredMenu(menuRef);
const { focusMenu, onMenuKeydown } = useSidebarMenu(close);
const isRemoteTarget = computed(() => target.value?.hostId !== undefined);
const targetBlocked = computed(() => hostsStore().blocked(target.value?.hostId));
const canRenameTarget = computed(() => !targetBlocked.value);
const canEditTarget = computed(() => {
  const id = target.value?.id;
  if (!props.canEdit || id === undefined || targetBlocked.value) return false;
  return store.workspaces.some((workspace) => workspace.id === id);
});
const targetPinned = computed(() => {
  const id = target.value?.id;
  return id !== undefined && store.pinnedWorkspaceIds.includes(id);
});
const targetIndex = computed(() => {
  const id = target.value?.id;
  return id === undefined ? -1 : props.orderIds.indexOf(id);
});
const canMoveUp = computed(() => props.manualSort && targetIndex.value > 0);
const canMoveDown = computed(
  () => props.manualSort && targetIndex.value >= 0 && targetIndex.value < props.orderIds.length - 1,
);
const targetPath = computed(() => (target.value ? nativePath(target.value.root) : ''));

function report(): void {
  emit('update:openId', open.value && via.value === 'toggle' ? (target.value?.id ?? null) : null);
}
watch(open, report);

async function toggle(e: MouseEvent, ws: WorkspaceView): Promise<void> {
  if (open.value && via.value === 'toggle' && target.value?.id === ws.id) {
    close();
    return;
  }
  via.value = 'toggle';
  target.value = ws;
  const anchor = e.currentTarget instanceof HTMLElement ? e.currentTarget : null;
  await showAnchored(e, 'right');
  report();
  focusMenu(menuRef.value?.el, anchor);
}

async function openContext(e: MouseEvent, ws: WorkspaceView): Promise<void> {
  via.value = 'context';
  target.value = ws;
  const anchor = e.currentTarget instanceof HTMLElement ? e.currentTarget : null;
  await openAt(e.clientX, e.clientY);
  report();
  focusMenu(menuRef.value?.el, anchor);
}

function act(
  action: 'pin' | 'copyPath' | 'createSession' | 'rename' | 'edit' | 'moveUp' | 'moveDown' | 'remove',
): void {
  const ws = target.value;
  close();
  if (ws === null) return;
  if (action === 'pin') emit('pin', ws);
  else if (action === 'copyPath') emit('copyPath', ws);
  else if (action === 'createSession') emit('createSession', ws);
  else if (action === 'rename') emit('rename', ws);
  else if (action === 'edit') emit('edit', ws);
  else if (action === 'moveUp') emit('moveUp', ws);
  else if (action === 'moveDown') emit('moveDown', ws);
  else emit('remove', ws);
}

function openTargetHostSettings(): void {
  const hostId = target.value?.hostId;
  close();
  if (hostId !== undefined) openHostSettings(hostId);
}

function openTargetWorktrees(): void {
  const workspaceId = target.value?.id;
  close();
  if (workspaceId !== undefined) openWorktrees(workspaceId);
}

defineExpose({ toggle, openContext, close });
</script>

<template>
  <Transition name="ui-menu-pop">
    <Menu v-if="open && target" ref="menuRef" class="ui-menu-floating sidebar-menu workspace-menu" :style="menuStyle" :aria-label="t('sidebar.projectOptions', { name: target.name })" @keydown="onMenuKeydown" @click.stop>
      <div class="ws-menu-path" :title="targetPath">{{ targetPath }}</div>
      <MenuItem @click="act('pin')">
        <Icon :name="targetPinned ? 'unpin' : 'pin'" size="sm" />
        {{ targetPinned ? t('sidebar.unpin') : t('sidebar.pin') }}
      </MenuItem>
      <MenuItem @click="act('copyPath')">
        <Icon name="copy" size="sm" />
        {{ t('sidebar.copyPath') }}
      </MenuItem>
      <MenuItem :disabled="targetBlocked" @click="act('createSession')">
        <Icon name="chat-new" size="sm" />
        {{ t('sidebar.newChat') }}
      </MenuItem>
      <MenuItem v-if="canRenameTarget" @click="act('rename')">
        <Icon name="pencil" size="sm" />
        {{ t('sidebar.rename') }}
      </MenuItem>
      <MenuItem v-if="canEditTarget" @click="act('edit')">
        <Icon name="sliders" size="sm" />
        {{ t('workspace.dialog.editTitle') }}
      </MenuItem>
      <MenuItem v-if="isRemoteTarget" class="ws-menu-host-settings" @click="openTargetHostSettings">
        <Icon name="server" size="sm" />
        {{ t('workspace.hostNotice.settings') }}
      </MenuItem>
      <MenuItem v-else @click="openTargetWorktrees">
        <Icon name="folder-closed" size="sm" />
        {{ t('worktree.menu') }}
      </MenuItem>
      <MenuItem v-if="canMoveUp" @click="act('moveUp')">
        <Icon name="arrow-up" size="sm" />
        {{ t('sidebar.moveProjectUp') }}
      </MenuItem>
      <MenuItem v-if="canMoveDown" @click="act('moveDown')">
        <Icon name="arrow-down" size="sm" />
        {{ t('sidebar.moveProjectDown') }}
      </MenuItem>
      <MenuItem separator />
      <MenuItem danger @click="act('remove')">
        <Icon name="close" size="sm" />
        {{ t('sidebar.removeWorkspace') }}
      </MenuItem>
    </Menu>
  </Transition>
</template>

<style scoped src="./sidebar-menu.css"></style>
<style scoped>
.ws-menu-path {
  flex: none;
  max-width: 100%;
  padding: 6px 10px;
  color: var(--color-text-faint);
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  line-height: var(--leading-tight);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
