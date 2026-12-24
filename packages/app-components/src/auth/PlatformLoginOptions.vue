<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import type { AppGoogleAIPlanLoginState, AppOpenPlatformModel } from '@moonshot-ai/app-core/api';
import { logWarn, OPEN_PLATFORM_LOGIN_OPTIONS, type OpenPlatformLoginOption } from '@moonshot-ai/app-core/lib';
import { getKimiWebApi } from '@moonshot-ai/app-client/client';
import { ActionCard, Banner, Button, Checkbox, Icon, Input, Spinner } from '@moonshot-ai/app-ui';

const emit = defineEmits<{ success: [] }>();

const { t } = useI18n();

type Mode = 'list' | 'google' | 'api-key' | 'api-models';

const mode = ref<Mode>('list');
const options = OPEN_PLATFORM_LOGIN_OPTIONS;

const googleState = ref<AppGoogleAIPlanLoginState | null>(null);
const googleBusy = ref(false);
const googleError = ref('');
let googlePollTimer: ReturnType<typeof setInterval> | null = null;
let googlePollFailures = 0;

const apiPlatform = ref<OpenPlatformLoginOption | null>(null);
const apiKey = ref('');
const apiModels = ref<AppOpenPlatformModel[]>([]);
const selectedModelId = ref('');
const thinkingEnabled = ref(true);
const apiBusy = ref(false);
const apiError = ref('');

const selectedModel = computed(
  () => apiModels.value.find((model) => model.id === selectedModelId.value) ?? null,
);

function errorMessageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function stopGooglePoll(): void {
  if (googlePollTimer !== null) {
    clearInterval(googlePollTimer);
    googlePollTimer = null;
  }
}

function openAuthUrl(url: string): void {
  window.open(url, '_blank', 'noopener,noreferrer');
}

function reopenAuthUrl(): void {
  const url = googleState.value?.authUrl;
  if (url !== undefined && /^https?:\/\//.test(url)) openAuthUrl(url);
}

async function pollGoogleOnce(): Promise<void> {
  try {
    const state = await getKimiWebApi().pollGoogleAIPlanLogin();
    googlePollFailures = 0;
    googleState.value = state;
    if (state.status === 'authenticated') {
      stopGooglePoll();
      emit('success');
    } else if (state.status === 'failed' || state.status === 'cancelled') {
      stopGooglePoll();
    }
  } catch (error) {
    googlePollFailures += 1;
    if (googlePollFailures >= 3) {
      stopGooglePoll();
      googleError.value = errorMessageOf(error);
    }
  }
}

async function startGoogle(): Promise<void> {
  mode.value = 'google';
  googleError.value = '';
  googlePollFailures = 0;
  googleBusy.value = true;
  stopGooglePoll();
  try {
    const state = await getKimiWebApi().startGoogleAIPlanLogin();
    googleState.value = state;
    if (state.status === 'authenticated') {
      emit('success');
      return;
    }
    if (state.status === 'pending' && state.authUrl !== undefined) openAuthUrl(state.authUrl);
    googlePollTimer = setInterval(() => {
      void pollGoogleOnce();
    }, 1500);
  } catch (error) {
    googleError.value = errorMessageOf(error);
  } finally {
    googleBusy.value = false;
  }
}

async function cancelGoogle(): Promise<void> {
  stopGooglePoll();
  const pending = googleState.value?.status === 'pending';
  googleState.value = null;
  googleError.value = '';
  mode.value = 'list';
  if (pending) {
    try {
      await getKimiWebApi().cancelGoogleAIPlanLogin();
    } catch (error) {
      logWarn('[login] failed to cancel Google AI plan login', error);
    }
  }
}

function chooseApiPlatform(platform: OpenPlatformLoginOption): void {
  apiPlatform.value = platform;
  apiKey.value = '';
  apiModels.value = [];
  selectedModelId.value = '';
  apiError.value = '';
  mode.value = 'api-key';
}

function backToList(): void {
  apiError.value = '';
  apiModels.value = [];
  mode.value = 'list';
}

async function verifyApiKey(): Promise<void> {
  const platform = apiPlatform.value;
  const key = apiKey.value.trim();
  if (platform === null || apiBusy.value) return;
  if (key.length === 0) {
    apiError.value = t('login.apiKeyRequired');
    return;
  }
  apiError.value = '';
  apiBusy.value = true;
  try {
    const models = await getKimiWebApi().listOpenPlatformModels(platform.id, key);
    if (models.length === 0) {
      apiError.value = t('login.apiKeyNoModels');
      return;
    }
    apiModels.value = models;
    selectedModelId.value = models[0]!.id;
    thinkingEnabled.value = models[0]!.supportsReasoning;
    mode.value = 'api-models';
  } catch (error) {
    apiError.value = t('login.apiKeyFailed', { error: errorMessageOf(error) });
  } finally {
    apiBusy.value = false;
  }
}

async function applyApiKey(): Promise<void> {
  const platform = apiPlatform.value;
  const model = selectedModel.value;
  const key = apiKey.value.trim();
  if (platform === null || model === null || apiBusy.value) return;
  apiError.value = '';
  apiBusy.value = true;
  try {
    const effort =
      thinkingEnabled.value && model.supportEfforts !== undefined && model.supportEfforts.length > 0
        ? (model.defaultEffort ?? model.supportEfforts[0])
        : undefined;
    await getKimiWebApi().applyOpenPlatformLogin({
      platformId: platform.id,
      apiKey: key,
      modelId: model.id,
      thinking: thinkingEnabled.value,
      ...(effort === undefined ? {} : { effort }),
    });
    emit('success');
  } catch (error) {
    apiError.value = t('login.apiKeyFailed', { error: errorMessageOf(error) });
  } finally {
    apiBusy.value = false;
  }
}

watch(selectedModelId, () => {
  const model = selectedModel.value;
  if (model !== null) thinkingEnabled.value = model.supportsReasoning;
});

onUnmounted(() => {
  stopGooglePoll();
  if (googleState.value?.status === 'pending') {
    void getKimiWebApi().cancelGoogleAIPlanLogin().catch(() => {});
  }
});
</script>

<template>
  <div v-if="mode === 'list'" class="plo">
    <div class="plo-label">{{ t('login.morePlatformsLabel') }}</div>
    <ActionCard @select="startGoogle">
      <template #leading><span class="plo-icon"><Icon name="sparkles" size="lg" /></span></template>
      {{ t('login.googleAIPlanTitle') }}
      <template #hint>{{ t('login.googleAIPlanHint') }}</template>
    </ActionCard>
    <ActionCard v-for="opt in options" :key="opt.id" @select="chooseApiPlatform(opt)">
      <template #leading><span class="plo-icon"><Icon name="globe" size="lg" /></span></template>
      {{ opt.name }}
    </ActionCard>
  </div>

  <div v-else-if="mode === 'google'" class="plo plo-flow">
    <div class="plo-center">
      <Spinner v-if="googleBusy || googleState?.status === 'pending' || googleState === null" size="md" />
      <div class="plo-title">
        {{ googleState?.status === 'failed' || googleError ? t('login.failedTitle') : t('login.googleAIPlanWaitingTitle') }}
      </div>
      <div class="plo-hint">
        {{ googleState?.status === 'failed' || googleError ? '' : t('login.googleAIPlanWaitingHint') }}
      </div>
      <Banner v-if="googleError || googleState?.error" variant="danger">
        {{ googleError || t('login.googleAIPlanFailed', { error: googleState?.error ?? '' }) }}
      </Banner>
      <Banner v-else-if="googleState?.status === 'cancelled'" variant="info">
        {{ t('login.googleAIPlanCancelled') }}
      </Banner>
    </div>
    <div class="plo-actions">
      <Button variant="secondary" @click="cancelGoogle">{{ t('login.loginBack') }}</Button>
      <Button
        v-if="googleState?.status === 'pending' && googleState.authUrl"
        variant="primary"
        @click="reopenAuthUrl"
      >
        {{ t('login.googleAIPlanOpenBrowser') }}
        <Icon name="external-link" size="sm" />
      </Button>
      <Button
        v-if="googleState?.status === 'failed' || googleError || googleState?.status === 'cancelled'"
        variant="primary"
        @click="startGoogle"
      >
        {{ t('login.retry') }}
      </Button>
    </div>
  </div>

  <div v-else-if="mode === 'api-key' && apiPlatform" class="plo plo-flow">
    <div class="plo-api-head">
      <div class="plo-title">{{ t('login.openPlatformKeyTitle', { name: apiPlatform.name }) }}</div>
      <div class="plo-hint">{{ apiPlatform.consoleHost }}</div>
    </div>
    <div class="plo-field">
      <div class="plo-label">{{ t('login.apiKeyLabel') }}</div>
      <Input
        :model-value="apiKey"
        type="password"
        :placeholder="t('login.apiKeyPlaceholder')"
        @update:model-value="(val: string) => (apiKey = val)"
        @keydown.enter="(e: KeyboardEvent) => { if (!e.isComposing && e.keyCode !== 229) verifyApiKey(); }"
      />
    </div>
    <Banner v-if="apiError" variant="danger">{{ apiError }}</Banner>
    <div class="plo-actions">
      <Button variant="secondary" :disabled="apiBusy" @click="backToList">{{ t('login.loginBack') }}</Button>
      <Button variant="primary" :disabled="apiBusy" @click="verifyApiKey">
        {{ apiBusy ? t('login.apiKeyVerifying') : t('login.apiKeyVerify') }}
      </Button>
    </div>
  </div>

  <div v-else-if="mode === 'api-models' && apiPlatform" class="plo plo-flow">
    <div class="plo-api-head">
      <div class="plo-title">{{ t('login.apiKeyModelsTitle') }}</div>
      <div class="plo-hint">{{ apiPlatform.name }}</div>
    </div>
    <div class="plo-models">
      <button
        v-for="model in apiModels"
        :key="model.id"
        type="button"
        class="plo-model"
        :class="{ selected: model.id === selectedModelId }"
        @click="selectedModelId = model.id"
      >
        <span class="plo-model-name">{{ model.displayName ?? model.id }}</span>
        <span class="plo-model-id">{{ model.id }}</span>
      </button>
    </div>
    <Checkbox
      v-if="selectedModel?.supportsReasoning"
      v-model="thinkingEnabled"
      :label="t('login.apiKeyThinkingLabel')"
    />
    <Banner v-if="apiError" variant="danger">{{ apiError }}</Banner>
    <div class="plo-actions">
      <Button variant="secondary" :disabled="apiBusy" @click="mode = 'api-key'">
        {{ t('login.loginBack') }}
      </Button>
      <Button variant="primary" :disabled="apiBusy || selectedModel === null" @click="applyApiKey">
        {{ apiBusy ? t('login.apiKeyApplying') : t('login.apiKeyApply') }}
      </Button>
    </div>
  </div>
</template>

<style scoped>
.plo {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.plo-label {
  font-size: var(--text-xs);
  font-weight: var(--weight-medium);
  color: var(--color-text-muted);
}
.plo-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 40px;
  height: 40px;
  color: var(--color-text-muted);
}
.plo-center {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--space-3);
  padding: var(--space-6) 0 var(--space-2);
  text-align: center;
}
.plo-title {
  font-size: var(--text-base);
  font-weight: var(--weight-medium);
  color: var(--color-text);
}
.plo-hint {
  font-size: var(--text-sm);
  color: var(--color-text-muted);
}
.plo-flow {
  padding: var(--space-2) 0 var(--space-2);
}
.plo-api-head {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}
.plo-field {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}
.plo-models {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  max-height: 260px;
  overflow-y: auto;
}
.plo-model {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: var(--space-3);
  padding: var(--space-2) var(--space-3);
  border: 1px solid var(--color-line);
  border-radius: var(--radius-md);
  background: transparent;
  color: var(--color-text);
  cursor: pointer;
  text-align: left;
}
.plo-model.selected {
  border-color: var(--color-accent);
  background: var(--color-surface-raised);
}
.plo-model-name {
  font-size: var(--text-sm);
  font-weight: var(--weight-medium);
}
.plo-model-id {
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}
.plo-actions {
  display: flex;
  justify-content: flex-end;
  gap: var(--space-3);
  flex-wrap: wrap;
}
</style>