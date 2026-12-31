<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { Icon, Kbd, MenuItem } from '@moonshot-ai/app-ui';
import type { PanelLauncherType } from '@moonshot-ai/app-client/panel';
import { useIsMobile } from '@moonshot-ai/app-client/composables';
import { panelLauncherItems } from '../../lib/panelLauncher';
import { panelQuickActionItems, type PanelQuickAction } from './panelQuickActions';

const props = defineProps<{
  inline?: boolean;
  canOpenDiff: boolean;
  canOpenFiles: boolean;
  canOpenTerm: boolean;
  canOpenBrowser: boolean;
  canOpenBtw: boolean;
  canOpenBottomTerm: boolean;
}>();

const emit = defineEmits<{
  open: [type: PanelLauncherType];
  quick: [action: PanelQuickAction];
}>();

const { t } = useI18n();
const isMobile = useIsMobile();

const items = computed(() =>
  panelLauncherItems(
    {
      activity: props.canOpenDiff,
      diff: props.canOpenDiff,
      files: props.canOpenFiles,
      browser: props.canOpenBrowser,
      term: props.canOpenTerm,
      btw: props.canOpenBtw,
    },
    t,
  ),
);

const quickItems = computed(() =>
  panelQuickActionItems(t, {
    canOpenBrowser: props.canOpenBrowser,
    canOpenBottomTerm: props.canOpenBottomTerm,
  }),
);
</script>

<template>
  <div class="pl" :class="{ 'pl-inline': inline }" data-testid="launchList" role="group" :aria-label="t('panel.launcherAria')">
    <div class="pl-title">{{ t('panel.launcherPanels') }}</div>
    <MenuItem
      v-for="item in items"
      :key="item.type"
      role="button"
      :size="isMobile ? 'lg' : 'md'"
      :disabled="item.disabled"
      @click="emit('open', item.type)"
    >
      <Icon :name="item.icon" size="sm" />
      {{ item.label }}
      <Kbd v-if="item.keys.length > 0" class="pl-kbd" :keys="item.keys" />
    </MenuItem>
    <div class="pl-title">{{ t('panel.launcherQuickActions') }}</div>
    <MenuItem
      v-for="item in quickItems"
      :key="item.action"
      role="button"
      :size="isMobile ? 'lg' : 'md'"
      :disabled="item.disabled"
      @click="emit('quick', item.action)"
    >
      <Icon :name="item.icon" size="sm" />
      {{ item.label }}
    </MenuItem>
  </div>
</template>

<style scoped>
.pl {
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: var(--space-3);
  height: 100%;
  box-sizing: border-box;
  width: min(var(--panel-launcher-w), 100%);
  margin-inline: auto;
  padding: var(--space-2) 0;
}
.pl-inline {
  width: 100%;
  height: auto;
  flex: none;
  gap: var(--space-1);
  border-top: 1px solid var(--line);
}
.pl-inline .pl-title {
  padding: 6px 0;
  font-size: var(--text-sm);
  font-weight: 600;
  color: var(--fg);
}
.pl-title {
  padding: 0 var(--space-2);
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}
.pl-kbd {
  margin-left: auto;
}
</style>
