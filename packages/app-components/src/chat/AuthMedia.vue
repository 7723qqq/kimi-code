<script setup lang="ts">
import { ref } from 'vue';
import { Icon } from '@moonshot-ai/app-ui';
import { useResolvedMedia } from './useResolvedMedia';

const props = withDefaults(
  defineProps<{
    url: string;
    kind: 'image' | 'video' | 'audio';
    alt?: string;
    fileId?: string;
    sessionId?: string;
    mediaClass?: string;
    controls?: boolean;
    muted?: boolean;
  }>(),
  { mediaClass: 'u-img', controls: true, muted: false },
);

const mediaEl = ref<HTMLElement | null>(null);
const { resolvedUrl, status, markLoaded, markError } = useResolvedMedia(
  () => ({
    url: props.url,
    fileId: props.fileId,
    sessionId: props.sessionId,
  }),
  mediaEl,
);
</script>

<template>
  <template v-if="kind === 'audio'">
    <span
      v-if="status === 'error'"
      ref="mediaEl"
      :class="[mediaClass, 'auth-media-fallback']"
      role="img"
      :aria-label="alt || ''"
    >
      <Icon name="volume-off" size="sm" />
    </span>
    <audio
      v-else
      ref="mediaEl"
      :class="mediaClass"
      :src="resolvedUrl || undefined"
      :controls="controls"
      preload="metadata"
      @loadeddata="markLoaded"
      @error="markError"
    />
  </template>
  <template v-else-if="kind === 'video'">
    <span
      v-if="status === 'error'"
      ref="mediaEl"
      :class="[mediaClass, 'auth-media-fallback']"
      role="img"
      :aria-label="alt || ''"
    >
      <Icon name="image-off" size="sm" />
    </span>
    <video
      v-else
      ref="mediaEl"
      :class="[mediaClass, { 'is-resolving': status !== 'ready' }]"
      :src="resolvedUrl || undefined"
      :controls="controls"
      :muted="muted"
      playsinline
      preload="metadata"
      @loadeddata="markLoaded"
      @error="markError"
    />
  </template>
  <template v-else>
    <span
      v-if="status === 'error'"
      :class="[mediaClass, 'auth-media-fallback']"
      role="img"
      :aria-label="alt || ''"
    >
      <Icon name="image-off" size="sm" />
    </span>
    <img
      v-show="status !== 'error'"
      ref="mediaEl"
      :class="[mediaClass, { 'is-resolving': status !== 'ready' }]"
      :src="resolvedUrl || undefined"
      :alt="alt || ''"
      loading="lazy"
      @load="markLoaded"
      @error="markError"
    />
  </template>
</template>

<style scoped>
.is-resolving {
  background: linear-gradient(
    90deg,
    var(--color-well) 25%,
    var(--color-fill-2, var(--color-surface-sunken)) 50%,
    var(--color-well) 75%
  );
  background-size: 200% 100%;
  animation: auth-media-shimmer 1.4s ease-in-out infinite;
}
.auth-media-fallback {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 24px;
  min-height: 24px;
  border-radius: var(--radius-sm);
  background: var(--color-well);
  border: var(--p-hairline) solid var(--color-line);
  color: var(--color-text-faint);
}
@keyframes auth-media-shimmer {
  0% { background-position: 200% 0; }
  100% { background-position: -200% 0; }
}
@media (prefers-reduced-motion: reduce) {
  .is-resolving {
    animation: none;
    background: var(--color-well);
  }
}
</style>
