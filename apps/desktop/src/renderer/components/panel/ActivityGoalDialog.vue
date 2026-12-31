<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { Button, Dialog, Textarea } from '@moonshot-ai/app-ui';
import { GOAL_OBJECTIVE_MAX_LENGTH } from '@moonshot-ai/app-core/api';
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import { GoalOptimizeDialog } from '@moonshot-ai/app-components';

const props = defineProps<{
  open: boolean;
  mode: 'create' | 'edit';
  objective: string;
  criterion?: string;
}>();

const emit = defineEmits<{
  'update:open': [value: boolean];
}>();

const { t } = useI18n();
const client = useKimiWebClient();

const draftObjective = ref('');
const draftCriterion = ref('');
const saving = ref(false);
const optimizeOpen = ref(false);

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    draftObjective.value = props.objective;
    draftCriterion.value = props.criterion ?? '';
    saving.value = false;
  },
  { immediate: true },
);

const trimmedLength = computed(() => draftObjective.value.trim().length);
const tooLong = computed(() => trimmedLength.value > GOAL_OBJECTIVE_MAX_LENGTH);
const canSave = computed(() => !saving.value && trimmedLength.value > 0 && !tooLong.value);

function close(): void {
  if (saving.value) return;
  emit('update:open', false);
}

async function save(): Promise<void> {
  if (!canSave.value) return;
  const objective = draftObjective.value.trim();
  const criterion = draftCriterion.value.trim();
  saving.value = true;
  try {
    if (props.mode === 'create') {
      const created = await client.createGoal(objective, criterion === '' ? {} : { completionCriterion: criterion });
      if (created.sessionId !== null) emit('update:open', false);
      return;
    }
    const ok = await client.editGoalObjective(objective, criterion === '' ? undefined : criterion);
    if (ok) emit('update:open', false);
  } finally {
    saving.value = false;
  }
}

function applyOptimized(payload: { objective: string; completionCriterion?: string }): void {
  draftObjective.value = payload.objective;
  if (payload.completionCriterion !== undefined) draftCriterion.value = payload.completionCriterion;
  optimizeOpen.value = false;
}
</script>

<template>
  <Dialog
    :open="open"
    :title="mode === 'create' ? t('status.goalDialogCreate') : t('status.goalDialogEdit')"
    initial-focus=".goal-dialog textarea"
    @close="close"
  >
    <div class="goal-dialog" data-testid="navForm">
      <div class="goal-dialog__row">
        <label class="goal-dialog__field">
          <span class="goal-dialog__label">{{ t('status.goalDialogObjective') }}</span>
          <Textarea
            v-model="draftObjective"
            size="sm"
            :rows="1"
            autosize
            data-testid="goalInput"
            :placeholder="t('status.goalPlaceholder')"
            :readonly="saving"
            :error="tooLong"
            :aria-label="t('status.goalDialogObjective')"
          />
        </label>
        <Button variant="secondary" data-testid="goalOptimize" :disabled="!canSave" @click="optimizeOpen = true">
          {{ t('status.goalOptimize') }}
        </Button>
      </div>
      <p v-if="tooLong" class="goal-dialog__error">
        {{ t('status.goalEditTooLong', { count: trimmedLength, max: GOAL_OBJECTIVE_MAX_LENGTH }) }}
      </p>
      <label class="goal-dialog__field">
        <span class="goal-dialog__label">{{ t('status.goalDialogCriterion') }}</span>
        <Textarea
          v-model="draftCriterion"
          size="sm"
          :rows="1"
          autosize
          data-testid="goalCriterion"
          :readonly="saving"
          :placeholder="t('status.goalDialogCriterionPlaceholder')"
          :aria-label="t('status.goalDialogCriterion')"
        />
      </label>
    </div>
    <template #foot>
      <div class="goal-dialog__foot">
        <span class="goal-dialog__spacer" />
        <Button variant="secondary" :disabled="saving" @click="close">{{ t('status.goalDialogCancel') }}</Button>
        <Button :disabled="!canSave" :loading="saving" @click="save">{{ t('status.goalDialogSave') }}</Button>
      </div>
    </template>
  </Dialog>
  <GoalOptimizeDialog
    v-model:open="optimizeOpen"
    :objective="draftObjective"
    :completion-criterion="draftCriterion === '' ? undefined : draftCriterion"
    @accept="applyOptimized"
  />
</template>

<style scoped>
.goal-dialog {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  min-width: 0;
}

.goal-dialog__row {
  display: flex;
  align-items: flex-end;
  gap: var(--space-2);
}

.goal-dialog__row > button { min-height: 40px; }
.goal-dialog :deep(.ui-textarea) {
  min-height: 40px;
  background: var(--color-sidebar-bg);
}

.goal-dialog__field {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}

.goal-dialog__label {
  color: var(--color-text-muted);
  font-size: var(--text-xs);
  font-weight: 600;
}

.goal-dialog__error {
  margin: 0;
  color: var(--color-danger);
  font-size: var(--text-sm);
}

.goal-dialog__foot {
  display: flex;
  flex: 1;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-1-5);
}

.goal-dialog__spacer {
  flex: 1;
}
</style>
