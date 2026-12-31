<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { Icon } from '@moonshot-ai/app-ui';
import { panelRegistry } from '@moonshot-ai/app-client/panel';
import type { PanelTab } from '@moonshot-ai/app-client/composables';
import type { PanelLauncherType } from '@moonshot-ai/app-client/panel';
import type { PanelLauncherItem } from '../../lib/panelLauncher';

const props = defineProps<{
  tabs: PanelTab[];
  available: PanelLauncherItem[];
  floating?: boolean;
}>();

const emit = defineEmits<{
  activate: [id: string];
  open: [type: PanelLauncherType];
  closeTab: [id: string];
  showTabs: [];
}>();

const { t } = useI18n();
const visibleTabs = computed(() => props.tabs.slice(0, 5));
const availableItems = computed(() => {
  const opened = new Set(props.tabs.map(tab => tab.type));
  return props.available.filter(item =>
    item.type !== 'inspector' && (props.floating || item.type !== 'diff') && !opened.has(item.type),
  );
});
</script>

<template>
  <div class="sit">
    <div class="sit-title"><Icon name="grid-dots" size="sm" />{{ t('inspector.sessionInfo.tabsCard') }}</div>
    <section class="sit-section">
      <div class="sit-label">{{ t('header.sessionInfoOpenedTabs') }} <span>{{ tabs.length }}</span></div>
      <div v-if="!tabs.length" class="sit-empty">{{ t('inspector.sessionInfo.emptyTabs') }}</div>
      <div v-else class="sit-chips">
        <div v-for="tab in visibleTabs" :key="tab.id" class="sit-chip">
          <button type="button" class="sit-link sit-opened" @click="emit('activate', tab.id)">
            <Icon :name="panelRegistry[tab.type].icon" size="sm" />
            <span class="sit-name">{{ tab.presentation?.title ?? tab.title }}</span>
          </button>
          <button
            type="button"
            class="sit-link sit-close"
            :aria-label="`${t('panel.closeTab')} · ${tab.presentation?.title ?? tab.title}`"
            @click="emit('closeTab', tab.id)"
          >
            <Icon name="close" size="sm" />
          </button>
        </div>
        <button
          v-if="tabs.length > visibleTabs.length"
          type="button"
          class="sit-link sit-more"
          @click="emit('showTabs')"
        >
          <span class="sit-name">{{ t('header.sessionInfoMore', { count: `${tabs.length}+` }) }}</span>
        </button>
      </div>
    </section>

    <section v-if="available.length" class="sit-section">
      <div class="sit-label">{{ t('header.sessionInfoAvailableTabs') }} <span>{{ availableItems.length }}</span></div>
      <div v-if="!availableItems.length" class="sit-empty">{{ t('inspector.sessionInfo.allOpened') }}</div>
      <div v-else class="sit-chips">
        <button
          v-for="item in availableItems"
          :key="item.type"
          type="button"
          class="sit-link sit-available"
          :disabled="item.disabled"
          @click="emit('open', item.type)"
        >
          <Icon :name="item.icon" size="sm" />
          <span class="sit-name">{{ item.label }}</span>
        </button>
      </div>
    </section>
  </div>
</template>

<style scoped>
.sit { min-width: 0; display: grid; gap: var(--space-2); padding: var(--space-2) var(--space-3) var(--space-3); border: var(--p-hairline) solid var(--color-line); border-radius: var(--radius-md); background: var(--color-surface); }
.sit-title { display: flex; align-items: center; gap: var(--space-1); font-size: var(--text-xs); font-weight: var(--weight-medium); }
.sit-section { position: relative; display: grid; gap: var(--space-1); min-width: 0; }
.sit-label span, .sit-empty { color: var(--color-text-muted); font-size: var(--text-xs); }
.sit-chip { display: inline-flex; min-width: 0; max-width: 100%; border: var(--p-hairline) solid var(--color-line); border-radius: var(--radius-md); background: var(--color-bg); }
.sit-chip .sit-link { border: 0; background: transparent; padding-right: var(--space-1); }
.sit-chip .sit-close { flex: none; justify-content: center; width: 24px; padding: 0; }
.sit-chips { display: flex; flex-wrap: wrap; gap: var(--space-1); min-width: 0; }
.sit-label { min-height: 24px; display: flex; align-items: center; gap: var(--space-2); color: var(--color-text); font-size: var(--text-xs); font-weight: var(--weight-regular); }
.sit-link {
  min-width: 0;
  min-height: 26px;
  display: inline-flex;
  align-items: center;
  gap: var(--space-1);
  padding: 4px 7px;
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-md);
  background: var(--color-bg);
  color: var(--color-text);
  text-align: left;
  font-size: var(--text-xs);
  cursor: pointer;
}
.sit-link:hover:not(:disabled) { background: var(--color-hover); }
.sit-link:focus-visible { outline: none; box-shadow: var(--p-focus-ring); }
.sit-link:disabled { color: var(--color-text-faint); cursor: default; }
.sit-link > .kw-icon { flex: none; color: var(--color-text-muted); }
.sit-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sit-more { color: var(--color-text-faint); font-size: var(--text-xs); }
</style>
