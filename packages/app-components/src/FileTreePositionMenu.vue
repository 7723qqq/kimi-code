<script setup lang="ts">
import { ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { Icon, IconButton, Menu, MenuItem } from '@moonshot-ai/app-ui';
import { useAnchoredMenu } from './composables/useAnchoredMenu';
import { useFileTreePosition, type FileTreePosition } from './composables/useFileTreePosition';

const { t } = useI18n();

const { position, setPosition } = useFileTreePosition();

const menuRef = ref<InstanceType<typeof Menu> | null>(null);
const { open, menuStyle, toggleAnchored, close } = useAnchoredMenu(menuRef);

function pick(next: FileTreePosition): void {
  setPosition(next);
  close();
}
</script>

<template>
  <div class="ftpm">
    <IconButton
      size="sm"
      :label="t('fileTree.settings')"
      :tooltip="t('fileTree.settings')"
      :aria-expanded="open"
      aria-haspopup="menu"
      @click="toggleAnchored($event, 'right')"
    >
      <Icon name="settings" size="md" />
    </IconButton>
    <Transition name="ui-menu-pop">
      <Menu v-if="open" ref="menuRef" class="ui-menu-floating ftpm-menu" :style="menuStyle" @click.stop>
        <div class="anchored-menu-head">{{ t('fileTree.positionTitle') }}</div>
        <MenuItem role="menuitemradio" :aria-checked="position === 'top'" @click="pick('top')">
          <Icon v-if="position === 'top'" name="check" size="sm" />
          <span v-else class="ftpm-check-slot" />
          {{ t('fileTree.positionTop') }}
        </MenuItem>
        <MenuItem role="menuitemradio" :aria-checked="position === 'bottom'" @click="pick('bottom')">
          <Icon v-if="position === 'bottom'" name="check" size="sm" />
          <span v-else class="ftpm-check-slot" />
          {{ t('fileTree.positionBottom') }}
        </MenuItem>
      </Menu>
    </Transition>
  </div>
</template>

<style scoped>
.ftpm-check-slot {
  width: 16px;
  flex: none;
}
</style>

<style src="./lib/anchored-menu.css"></style>
