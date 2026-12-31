<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { useKimiWebClient } from '@moonshot-ai/app-client/client';
import { isDaemonApiError } from '@moonshot-ai/app-core/api';
import type {
  AppGoalOptimizeAnswer,
  AppGoalOptimizeQuestion,
  QuestionAnswer,
  QuestionResponse,
} from '@moonshot-ai/app-core/api';
import type { UIQuestion } from '@moonshot-ai/app-core/client/types';
import { Button, Dialog, Spinner } from '@moonshot-ai/app-ui';

import QuestionCard from '../QuestionCard.vue';

const props = defineProps<{
  open: boolean;
  objective: string;
  completionCriterion?: string;
}>();

const emit = defineEmits<{
  'update:open': [value: boolean];
  accept: [payload: { objective: string; completionCriterion?: string }];
}>();

const { t } = useI18n();
const client = useKimiWebClient();

type GoalOptimizePhase = 'running' | 'ask' | 'review' | 'error';

const GOAL_OPTIMIZE_ERROR_KEYS: Record<number, string> = {
  40956: 'warnings.goal.optimizeBusy',
  40957: 'warnings.goal.optimizeDisabled',
  40958: 'warnings.goal.optimizeEmptyObjective',
  40959: 'warnings.goal.optimizeInputTooLong',
  40960: 'warnings.goal.optimizeInvalidOutput',
  40961: 'warnings.goal.optimizeTimeout',
};

const phase = ref<GoalOptimizePhase>('running');
const errorMessage = ref('');
const question = ref<UIQuestion | null>(null);
const result = ref<{ objective: string; completionCriterion?: string } | null>(null);

let questionSeq = 0;
let requestSeq = 0;
let pending: AbortController | null = null;

function describeError(error: unknown): string {
  if (isDaemonApiError(error) && error.code !== undefined) {
    const key = GOAL_OPTIMIZE_ERROR_KEYS[error.code];
    if (key !== undefined) return t(key);
  }
  const message = error instanceof Error ? error.message : String(error);
  return t('status.goalOptimizeFailed', { message });
}

function toUiQuestion(questions: AppGoalOptimizeQuestion[]): UIQuestion {
  questionSeq += 1;
  return {
    questionId: `goal-optimize-${questionSeq}`,
    sessionId: client.activeSessionId?.value ?? '',
    questions: questions.map((entry) => ({
      id: entry.id,
      question: entry.question,
      ...(entry.header === undefined ? {} : { header: entry.header }),
      options: entry.options.map((option) => ({
        id: option.id,
        label: option.label,
        ...(option.description === undefined ? {} : { description: option.description }),
      })),
      ...(entry.multiSelect === undefined ? {} : { multiSelect: entry.multiSelect }),
      ...(entry.allowOther === undefined ? {} : { allowOther: entry.allowOther }),
    })),
  };
}

function answerValues(answer: QuestionAnswer): string[] {
  if (answer.kind === 'single') return [answer.optionId];
  if (answer.kind === 'multi') return [...answer.optionIds];
  if (answer.kind === 'multiWithOther') {
    const other = answer.otherText.trim();
    return other === '' ? [...answer.optionIds] : [...answer.optionIds, other];
  }
  if (answer.kind === 'other') {
    const text = answer.text.trim();
    return text === '' ? [] : [text];
  }
  return [];
}

function toAnswers(response: QuestionResponse): AppGoalOptimizeAnswer[] {
  return Object.entries(response.answers).map(([questionId, answer]) => ({
    questionId,
    answers: answerValues(answer),
  }));
}

function fail(message: string): void {
  phase.value = 'error';
  errorMessage.value = message;
}

async function request(answers?: AppGoalOptimizeAnswer[]): Promise<void> {
  const seq = ++requestSeq;
  pending?.abort();
  const controller = new AbortController();
  pending = controller;
  phase.value = 'running';
  errorMessage.value = '';
  try {
    const res = await client.optimizeGoal(
      {
        objective: props.objective,
        ...(props.completionCriterion === undefined
          ? {}
          : { completionCriterion: props.completionCriterion }),
        ...(answers === undefined ? {} : { answers }),
      },
      { signal: controller.signal },
    );
    if (seq !== requestSeq || controller.signal.aborted) return;
    if (!res) {
      fail(t('status.goalOptimizeNoSession'));
      return;
    }
    if (res.kind === 'questions') {
      question.value = toUiQuestion(res.questions);
      result.value = null;
      phase.value = 'ask';
      return;
    }
    result.value = {
      objective: res.objective,
      ...(res.completionCriterion === undefined
        ? {}
        : { completionCriterion: res.completionCriterion }),
    };
    question.value = null;
    phase.value = 'review';
  } catch (error) {
    if (seq !== requestSeq || controller.signal.aborted) return;
    fail(describeError(error));
  } finally {
    if (pending === controller) pending = null;
  }
}

function stop(): void {
  requestSeq += 1;
  pending?.abort();
  pending = null;
}

function close(): void {
  stop();
  emit('update:open', false);
}

function cancel(): void {
  close();
}

function discard(): void {
  close();
}

function reask(): void {
  void request();
}

function skipQuestions(): void {
  void request();
}

function onAnswer(questionId: string, response: QuestionResponse): void {
  void questionId;
  void request(toAnswers(response));
}

function onDismiss(questionId: string): void {
  void questionId;
  skipQuestions();
}

function accept(): void {
  const current = result.value;
  if (current === null) return;
  emit('accept', {
    objective: current.objective,
    ...(current.completionCriterion === undefined
      ? {}
      : { completionCriterion: current.completionCriterion }),
  });
}

watch(
  () => props.open,
  (open) => {
    if (open) {
      question.value = null;
      result.value = null;
      void request();
      return;
    }
    stop();
    phase.value = 'running';
    errorMessage.value = '';
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  stop();
});
</script>

<template>
  <Dialog
    :open="open"
    size="xl"
    :title="t('status.goalOptimizeTitle')"
    :close-on-overlay="phase !== 'running'"
    :hide-close="phase === 'running'"
    @close="phase === 'running' ? cancel() : discard()"
  >
    <div class="goal-opt" data-testid="goalOpt">
      <div v-if="phase === 'running'" class="goal-opt__running">
        <Spinner size="sm" />
        <span>{{ t('status.goalOptimizeRunning') }}</span>
      </div>
      <div v-else-if="phase === 'ask' && question" class="goal-opt__ask">
        <div class="goal-opt__hint">{{ t('status.goalOptimizeClarify') }}</div>
        <QuestionCard :question="question" other-test-id="goalOptOther" @answer="onAnswer" @dismiss="onDismiss" />
      </div>
      <template v-else-if="phase === 'review' && result">
        <div class="goal-opt__panes">
          <div class="goal-opt__pane">
            <div class="goal-opt__label">{{ t('status.goalOptimizeReviewOriginal') }}</div>
            <div class="goal-opt__text">{{ objective }}</div>
          </div>
          <div class="goal-opt__pane">
            <div class="goal-opt__label">{{ t('status.goalOptimizeReviewOptimized') }}</div>
            <div class="goal-opt__text">{{ result.objective }}</div>
            <template v-if="result.completionCriterion">
              <div class="goal-opt__label">{{ t('status.goalOptimizeReviewCriterion') }}</div>
              <div class="goal-opt__text">{{ result.completionCriterion }}</div>
            </template>
          </div>
        </div>
        <div class="goal-opt__hint">{{ t('status.goalOptimizeReviewHint') }}</div>
      </template>
      <div v-else class="goal-opt__error">{{ errorMessage }}</div>
    </div>
    <template #foot>
      <div class="goal-opt__foot">
        <template v-if="phase === 'running'">
          <Button variant="secondary" @click="cancel">{{ t('status.goalOptimizeCancel') }}</Button>
        </template>
        <template v-else-if="phase === 'ask'">
          <Button variant="secondary" @click="skipQuestions">{{ t('status.goalOptimizeSkip') }}</Button>
        </template>
        <template v-else-if="phase === 'review'">
          <Button variant="secondary" @click="discard">{{ t('status.goalOptimizeDiscard') }}</Button>
          <Button variant="secondary" @click="reask">{{ t('status.goalOptimizeReask') }}</Button>
          <Button variant="primary" @click="accept">{{ t('status.goalOptimizeAccept') }}</Button>
        </template>
        <template v-else>
          <Button variant="secondary" @click="discard">{{ t('status.goalOptimizeDiscard') }}</Button>
          <Button variant="primary" @click="reask">{{ t('status.goalOptimizeRetry') }}</Button>
        </template>
      </div>
    </template>
  </Dialog>
</template>

<style scoped>
.goal-opt {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-height: 180px;
}

.goal-opt__running {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  color: var(--color-text-muted);
  font-size: var(--text-sm, 13px);
}

.goal-opt__ask {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.goal-opt__panes {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 12px;
}

.goal-opt__pane {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}

.goal-opt__label {
  color: var(--color-text-muted);
  font-size: var(--text-xs, 12px);
  font-weight: 600;
}

.goal-opt__text {
  padding: 10px 12px;
  border: 1px solid var(--color-line);
  border-radius: var(--radius-md, 8px);
  background: var(--color-surface, var(--color-bg));
  color: var(--color-text);
  font-family: var(--font-ui);
  font-size: var(--text-sm, 13px);
  line-height: 1.55;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.goal-opt__hint {
  color: var(--color-text-muted);
  font-size: var(--text-xs, 12px);
}

.goal-opt__error {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  text-align: center;
  color: var(--color-danger);
  font-size: var(--text-sm, 13px);
  padding: 8px 12px;
  overflow-wrap: anywhere;
}

.goal-opt__foot {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
