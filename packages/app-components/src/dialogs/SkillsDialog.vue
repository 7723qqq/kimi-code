<script setup lang="ts">
import { computed, inject, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import type { AppSkill } from '@moonshot-ai/app-core/api';
import {
  SKILL_COMMAND_PREFIX,
  formatSkillSourceLabel,
  skillDirectoryName,
  skillSourceKind,
} from '@moonshot-ai/app-core/lib';
import { RevealInFolderKey } from '@moonshot-ai/app-client/contracts';
import { Badge, Button, Dialog, EmptyState, Input } from '@moonshot-ai/app-ui';

const props = defineProps<{
  open: boolean;
  skills: readonly AppSkill[];
}>();

const emit = defineEmits<{
  close: [];
  selectSkill: [cmd: string, skill: AppSkill];
}>();

const { t } = useI18n();
const revealInFolder = inject(RevealInFolderKey, undefined);
const query = ref('');

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) query.value = '';
  },
);

const entries = computed(() => {
  const q = query.value.trim().toLowerCase();
  const list = props.skills.map((skill) => {
    const kind = skillSourceKind(skill.source);
    const label = formatSkillSourceLabel(kind, skillDirectoryName(skill.workspaceDir), t);
    const command = skill.source === 'builtin' ? `/${skill.name}` : `/${SKILL_COMMAND_PREFIX}${skill.name}`;
    return {
      skill,
      command,
      sourceLabel: label,
      canReveal: skill.path.length > 0 && skill.source !== 'builtin',
    };
  });
  if (!q) return list;
  return list.filter((entry) =>
    [entry.skill.name, entry.command, entry.skill.description, entry.sourceLabel ?? '']
      .some((val) => val.toLowerCase().includes(q)),
  );
});
</script>

<template>
  <Dialog :open="open" :title="t('settings.toolsDialogs.skillsTitle')" @close="emit('close')">
    <div class="skills-dialog">
      <Input v-model="query" :placeholder="t('settings.toolsDialogs.skillsSearchPlaceholder')" />
      <EmptyState
        v-if="entries.length === 0"
        :title="t('settings.toolsDialogs.skillsEmpty')"
      />
      <div v-else class="skills-dialog__list">
        <div
          v-for="item in entries"
          :key="`${item.skill.source}:${item.skill.name}:${item.skill.path}`"
          class="skills-dialog__row"
        >
          <button
            type="button"
            class="skills-dialog__select"
            @click="emit('selectSkill', item.command, item.skill); emit('close')"
          >
            <div class="skills-dialog__head">
              <code class="skills-dialog__name">{{ item.command }}</code>
              <Badge v-if="item.sourceLabel" size="sm" variant="neutral">{{ item.sourceLabel }}</Badge>
            </div>
            <p v-if="item.skill.description" class="skills-dialog__desc">{{ item.skill.description }}</p>
            <code v-if="item.skill.path" class="skills-dialog__path">{{ item.skill.path }}</code>
          </button>
          <Button
            v-if="revealInFolder && item.canReveal"
            size="xs"
            variant="ghost"
            @click.stop="revealInFolder(item.skill.path)"
          >
            {{ t('settings.toolsDialogs.skillsRevealFolder') }}
          </Button>
        </div>
      </div>
    </div>
    <template #foot>
      <Button variant="secondary" @click="emit('close')">{{ t('settings.toolsDialogs.close') }}</Button>
    </template>
  </Dialog>
</template>

<style scoped>
.skills-dialog {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  min-width: 480px;
}

.skills-dialog__list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  max-height: 360px;
  overflow-y: auto;
}

.skills-dialog__row {
  display: flex;
  align-items: flex-start;
  gap: var(--space-2);
  padding: var(--space-2);
  border-radius: var(--radius-md);
  background: var(--color-surface);
}

.skills-dialog__row:hover {
  background: var(--color-surface-elevated);
}

.skills-dialog__select {
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: flex-start;
  gap: 2px;
  min-width: 0;
  padding: 0;
  border: none;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
}

.skills-dialog__head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-2);
}

.skills-dialog__name {
  font-weight: var(--weight-medium);
  color: var(--color-text);
}

.skills-dialog__desc {
  margin: 0;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
  line-height: var(--leading-relaxed);
  overflow-wrap: anywhere;
}

.skills-dialog__path {
  font-size: var(--text-xs);
  color: var(--color-text-faint);
  overflow-wrap: anywhere;
}
</style>
