<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import type { ManagedWorkspace } from '../api/types';
import { managedWorkspaceDisplayName } from '@moonshot-ai/app-core/lib';
import { Icon, MenuItem, Spinner } from '@moonshot-ai/app-ui';

const props = withDefaults(
  defineProps<{
    workspace: ManagedWorkspace;
    subtitle: string;
    tooltip: string;
    disabled?: boolean;
    switching?: boolean;
    role?: 'menuitem' | 'menuitemradio' | 'button';
    selected?: boolean;
  }>(),
  { role: 'menuitem', disabled: false, switching: false, selected: false },
);

defineEmits<{
  select: [workspace: ManagedWorkspace];
  mouseenter: [event: MouseEvent];
}>();

const { t } = useI18n();
const displayName = computed(() => managedWorkspaceDisplayName(props.workspace, t));
</script>

<template>
  <MenuItem
    class="user-menu-ws-item"
    :role="props.role"
    :selected="props.selected"
    :disabled="props.disabled"
    :title="props.tooltip"
    :data-workspace-key="props.workspace.key"
    @mouseenter="$emit('mouseenter', $event)"
    @click="$emit('select', props.workspace)"
  >
    <Icon name="user" aria-hidden="true" />
    <span class="user-menu-ws-body">
      <span class="user-menu-ws-name">{{ displayName }}</span>
      <span class="user-menu-ws-type">{{ props.subtitle }}</span>
    </span>
    <span v-if="props.switching" class="user-menu-ws-status" aria-hidden="true">
      <Spinner size="sm" />
    </span>
  </MenuItem>
</template>

<style scoped>
.user-menu-ws-item {
  min-height: 32px;
  padding: 5px 9px;
  gap: 7px;
}
.user-menu-ws-body {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 7px;
}
.user-menu-ws-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font: inherit;
  color: inherit;
}
.user-menu-ws-type {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--text-xs);
  line-height: 18px;
  color: var(--muted);
  flex: none;
  max-width: 50%;
}
.user-menu-ws-status {
  width: 18px;
  height: 18px;
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
</style>
