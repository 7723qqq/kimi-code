<script setup lang="ts">
import { ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';

const props = defineProps<{
  events: { id: string; text: string; time: string }[];
  live: boolean;
  following: boolean;
  pending: number;
  emptyLabel: string;
}>();

const emit = defineEmits<{
  'update:following': [value: boolean];
}>();

const { t } = useI18n();

const BARS = 11;
const feedEl = ref<HTMLElement | null>(null);

function onScroll(): void {
  const el = feedEl.value;
  if (!el || !props.following || !props.live) return;
  if (el.scrollTop > 2) emit('update:following', false);
}

function followLabel(): string {
  if (props.following) return t('tasks.feedFollowPause');
  if (props.pending > 0) return t('tasks.feedFollowPending', { count: props.pending });
  return t('tasks.feedFollowResume');
}

watch(
  () => [props.events.length, props.following] as const,
  () => {
    const el = feedEl.value;
    if (!el || !props.following) return;
    el.scrollTop = 0;
  },
);
</script>

<template>
  <div class="feed-block">
    <div class="row section-title">
      <div class="flex">
        <strong>{{ t('tasks.feedTitle') }}</strong>
        <span class="signal" :class="{ 'is-flat': !live }" aria-hidden="true" data-testid="jobSignal">
          <i v-for="bar in BARS" :key="bar" :style="{ '--bar': bar - 1 }" />
        </span>
      </div>
      <button
        type="button"
        class="link"
        data-testid="follow"
        :disabled="!live && following"
        :data-new="String(!following && pending > 0)"
        @click="emit('update:following', !following)"
      >
        {{ followLabel() }}
      </button>
    </div>
    <div
      v-if="events.length > 0"
      ref="feedEl"
      class="feed"
      tabindex="0"
      role="log"
      data-testid="feed"
      :aria-label="t('tasks.feedAria')"
      @scroll="onScroll"
    >
      <div v-for="event in events" :key="event.id" class="event">
        <i class="dot" aria-hidden="true" />
        <span class="grow cut">{{ event.text }}</span>
        <time>{{ event.time }}</time>
      </div>
    </div>
    <p v-else class="empty" data-testid="idleFeed">{{ emptyLabel }}</p>
  </div>
</template>

<style scoped>
.feed-block {
  display: flex;
  flex-direction: column;
}

.row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.section-title {
  min-height: 26px;
  margin-bottom: 4px;
}

.section-title strong {
  font-size: 14px;
}

.flex {
  display: flex;
  align-items: center;
  gap: 8px;
}

.link {
  margin-left: auto;
  padding: 0;
  border: none;
  background: transparent;
  color: var(--accent);
  font: inherit;
  font-size: 12px;
  cursor: pointer;
}

.link:disabled {
  color: var(--muted);
  cursor: default;
}

.signal {
  display: flex;
  align-items: center;
  gap: 2px;
  width: 54px;
  height: 16px;
}

.signal i {
  width: 3px;
  height: 100%;
  border-radius: 2px;
  background: var(--accent);
  transform-origin: center;
  opacity: calc(0.35 + 0.06 * var(--bar));
  transition:
    transform 0.22s,
    opacity 0.22s;
  animation: equalize 1.1s ease-in-out infinite;
  animation-delay: calc(var(--bar) * -95ms);
}

.signal.is-flat i {
  animation: none;
  transform: scaleY(0.18);
  transition: none;
}

:root:not([data-motion='full']) .signal i {
  animation: none;
  transform: scaleY(0.35) !important;
}

.feed {
  max-height: 104px;
  padding-left: 2px;
  overflow: auto;
  overscroll-behavior: contain;
  overflow-anchor: none;
}

.event {
  position: relative;
  display: flex;
  align-items: center;
  gap: 7px;
  min-height: 26px;
  font-size: 12px;
}

.event::before {
  content: '';
  position: absolute;
  top: calc(50% + 3px);
  bottom: calc(-50% + 3px);
  left: 5px;
  width: 1px;
  background: var(--line);
}

.event:last-child::before {
  display: none;
}

.dot {
  flex: none;
  width: 6px;
  height: 6px;
  margin: 0 3px;
  border-radius: 50%;
  background: currentColor;
  color: var(--muted);
}

.event:first-child {
  color: var(--accent);
  animation: arrive 0.19s ease-out;
}

.event:first-child .dot {
  color: var(--accent);
  box-shadow: 0 0 0 4px var(--highlight);
}

.event:first-child time {
  color: var(--accent);
}

.event time {
  flex: none;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.grow {
  flex: 1;
  min-width: 0;
}

.cut {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.empty {
  margin: 0;
  padding: 8px 0;
  color: var(--muted);
  font-size: 12px;
}

@media (max-height: 840px) and (min-width: 860px) {
  .feed { max-height: 72px; }
  .event { min-height: 24px; }
  .section-title { margin-bottom: 0; }
}
</style>
