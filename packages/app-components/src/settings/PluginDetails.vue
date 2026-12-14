<script setup lang="ts">
import { computed, inject, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { Badge, Button, Icon, IconButton, Link, Spinner } from '@moonshot-ai/app-ui';
import {
  isKimiCuMacCapability,
  isKimiCuPermissionMissing,
  isWebBridgeExtensionDisconnected,
  pluginUsesInstalledCapabilities,
  readKimiCuPermissions,
  usePlugins,
  useMcpAuthorization,
  type PluginViewModel,
} from '@moonshot-ai/app-client/composables';
import { RevealInFolderKey } from '@moonshot-ai/app-client/contracts';
import type { AppPluginCapabilities, AppPluginInfo } from '@moonshot-ai/app-core/api';
import PluginActions from './PluginActions.vue';
import PluginCapabilities from './PluginCapabilities.vue';
import PluginIcon from './PluginIcon.vue';
import PluginStatus from './PluginStatus.vue';

const props = withDefaults(defineProps<{
  row: PluginViewModel;
  sourceView: 'marketplace' | 'installed';
  cuPermissionWaiting?: boolean;
}>(), {
  cuPermissionWaiting: false,
});
const emit = defineEmits<{
  back: [];
  installed: [row: PluginViewModel];
  openWebbridgeGuide: [];
  requestCuPermissions: [];
}>();
const { t, locale } = useI18n();
const { loadPluginCapabilities, pluginCommands, setMcpServerEnabled } = usePlugins({ locale });
const revealInFolder = inject(RevealInFolderKey, undefined);

const effectiveHomepage = computed(() => props.row.catalogEntry?.homepage ?? pluginInfo.value?.homepage);
const authorLabel = computed(() => {
  const author = pluginInfo.value?.author;
  if (author === undefined) return undefined;
  if (author.name && author.email) return `${author.name} <${author.email}>`;
  return author.name ?? author.email;
});

const originLabel = computed(() => {
  if (props.sourceView === 'installed' && props.row.installedPlugin?.origin === 'custom') {
    return t('settings.plugins.custom');
  }
  if (props.row.official) return t('settings.plugins.official');
  if (props.row.catalogEntry !== undefined) return t('settings.plugins.curated');
  if (props.row.installedPlugin?.origin === 'marketplace') {
    return t('settings.plugins.marketplaceGroup');
  }
  return t('settings.plugins.custom');
});
const breadcrumbParent = computed(() =>
  props.sourceView === 'installed'
    ? t('settings.plugins.myPlugins')
    : t('settings.plugins.marketplaceGroup'),
);
const officialBadge = computed(() => originLabel.value === t('settings.plugins.official'));
const showWebBridgeBadge = computed(() => isWebBridgeExtensionDisconnected(props.row));
const showCuWaitingBadge = computed(() =>
  props.cuPermissionWaiting &&
  isKimiCuMacCapability(props.row) &&
  props.row.installedPlugin?.enabled === true &&
  !readKimiCuPermissions(props.row).granted,
);
const showCuPermissionBadge = computed(() =>
  !showCuWaitingBadge.value && isKimiCuPermissionMissing(props.row),
);

const capabilities = ref<AppPluginCapabilities | AppPluginInfo>();
const capabilitiesLoading = ref(false);
const capabilitiesError = ref<string>();
const mcpBusy = ref<Record<string, boolean>>({});
let capabilitiesGeneration = 0;

const pluginInfo = computed<AppPluginInfo | undefined>(() =>
  capabilities.value !== undefined && 'diagnostics' in capabilities.value
    ? capabilities.value
    : undefined,
);

const commandsForPlugin = computed(() => {
  const id = pluginId.value;
  if (id === undefined) return [];
  return (pluginCommands?.value ?? []).filter((cmd) => cmd.pluginId === id);
});

const sourceSummary = computed(() => {
  const info = pluginInfo.value ?? props.row.installedPlugin;
  if (info === undefined) return undefined;
  if (info.github !== undefined) {
    return `${info.github.owner}/${info.github.repo} (${info.github.ref.kind}: ${info.github.ref.value})`;
  }
  return info.originalSource ?? info.source;
});

const summaryCounts = computed(() => {
  const info = pluginInfo.value ?? props.row.installedPlugin;
  if (info === undefined) return [];
  const parts: string[] = [];
  if (info.hookCount > 0) parts.push(t('settings.plugins.hooksCount', { count: info.hookCount }));
  if (info.commandCount > 0) parts.push(t('settings.plugins.commandsCount', { count: info.commandCount }));
  return parts;
});

function diagnosticVariant(severity: 'error' | 'warn' | 'info'): 'danger' | 'warning' | 'info' {
  if (severity === 'error') return 'danger';
  if (severity === 'warn') return 'warning';
  return 'info';
}

function diagnosticLabel(severity: 'error' | 'warn' | 'info'): string {
  if (severity === 'error') return t('settings.plugins.diagnosticError');
  if (severity === 'warn') return t('settings.plugins.diagnosticWarn');
  return t('settings.plugins.diagnosticInfo');
}

async function onToggleMcp(payload: { serverName: string; enabled: boolean }): Promise<void> {
  const id = pluginId.value;
  if (id === undefined || setMcpServerEnabled === undefined) return;
  mcpBusy.value = { ...mcpBusy.value, [payload.serverName]: true };
  try {
    const ok = await setMcpServerEnabled(id, payload.serverName, payload.enabled);
    if (ok && capabilities.value !== undefined) {
      capabilities.value = {
        ...capabilities.value,
        mcpServers: capabilities.value.mcpServers.map((srv) =>
          srv.name === payload.serverName ? { ...srv, enabled: payload.enabled } : srv,
        ),
      };
    }
  } finally {
    const next = { ...mcpBusy.value };
    delete next[payload.serverName];
    mcpBusy.value = next;
  }
}
const capabilitiesKey = computed(() =>
  [
    props.row.id,
    props.row.installedPlugin?.id ?? '',
    props.row.installedPlugin?.version ?? '',
    props.row.installedPlugin?.installedAt ?? '',
    props.row.installedPlugin?.github?.installedSha ?? '',
    props.row.catalogEntry?.version ?? '',
    props.sourceView,
    locale.value,
  ].join(':'),
);

async function loadCapabilities(): Promise<void> {
  const generation = ++capabilitiesGeneration;
  capabilitiesLoading.value = true;
  capabilitiesError.value = undefined;
  capabilities.value = undefined;
  try {
    const result = await loadPluginCapabilities(props.row, props.sourceView);
    if (generation === capabilitiesGeneration) capabilities.value = result;
  } catch (error) {
    if (generation !== capabilitiesGeneration) return;
    capabilitiesError.value = error instanceof Error ? error.message : String(error);
  } finally {
    if (generation === capabilitiesGeneration) capabilitiesLoading.value = false;
  }
}

watch(capabilitiesKey, loadCapabilities, { immediate: true });

const {
  states: authorization,
  refresh: refreshAuthorization,
  authorize,
  cancel,
  reset,
} = useMcpAuthorization();
const pluginId = computed(() =>
  pluginUsesInstalledCapabilities(props.row, props.sourceView)
    ? props.row.installedPlugin!.id
    : undefined,
);
const authorizationRefreshError = ref<string>();
const authorizationError = computed(() =>
  authorizationRefreshError.value ??
  (pluginId.value === undefined ? undefined : authorization[pluginId.value]?.discoveryError),
);

async function refreshAuthorizationStatuses(): Promise<void> {
  authorizationRefreshError.value = undefined;
  if (pluginId.value === undefined) return;
  try {
    await refreshAuthorization(pluginId.value);
  } catch (error) {
    authorizationRefreshError.value = error instanceof Error ? error.message : String(error);
  }
}

watch(
  [
    pluginId,
    () => props.row.installedPlugin?.version,
    () => props.row.installedPlugin?.installedAt,
  ],
  () => {
    void refreshAuthorizationStatuses();
  },
  { immediate: true },
);
</script>

<template>
  <section class="plugin-details">
    <header class="plugin-details__header">
      <IconButton
        size="sm"
        :label="t('settings.plugins.back')"
        :tooltip="t('settings.plugins.back')"
        @click="emit('back')"
      >
        <Icon name="arrow-left" size="md" />
      </IconButton>
      <h3 class="plugin-details__title">{{ breadcrumbParent }} / {{ row.displayName }}</h3>
    </header>

    <div class="plugin-details__hero">
      <PluginIcon :src="row.iconUrl" size="lg" />
      <div class="plugin-details__identity">
        <div class="plugin-details__name-line">
          <h4 class="plugin-details__name">{{ row.displayName }}</h4>
          <Badge size="sm" variant="neutral" :class="{ 'plugin-details__badge--official': officialBadge }">
            {{ originLabel }}
          </Badge>
          <Badge
            v-if="row.installedPlugin?.managed"
            size="sm"
            variant="info"
            :title="t('settings.plugins.managedReadonly')"
          >
            {{ t('settings.plugins.managed') }}
          </Badge>
          <button
            v-if="showWebBridgeBadge"
            type="button"
            class="plugin-details__status-badge"
            @click="emit('openWebbridgeGuide')"
          >
            <Badge size="sm" variant="warning">
              {{ t('settings.plugins.webbridgeDisconnected') }}
            </Badge>
          </button>
          <Badge
            v-else-if="showCuWaitingBadge"
            size="sm"
            variant="warning"
            class="plugin-details__status-waiting"
          >
            <Spinner size="sm" />
            {{ t('settings.plugins.cuPermissionWaiting') }}
          </Badge>
          <button
            v-else-if="showCuPermissionBadge"
            type="button"
            class="plugin-details__status-badge"
            @click="emit('requestCuPermissions')"
          >
            <Badge size="sm" variant="warning">
              {{ t('settings.plugins.cuPermissionMissing') }}
            </Badge>
          </button>
        </div>
        <p v-if="row.shortDescription" class="plugin-details__tagline">{{ row.shortDescription }}</p>
      </div>
      <PluginActions :row="row" @installed="emit('installed', $event)" />
    </div>

    <PluginStatus :row="row" />

    <div class="plugin-details__content">
      <section v-if="row.longDescription || effectiveHomepage" class="plugin-details__section">
        <h4 class="plugin-details__section-title">{{ t('settings.plugins.introduction') }}</h4>
        <p v-if="row.longDescription" class="plugin-details__description">{{ row.longDescription }}</p>
        <Link
          v-if="effectiveHomepage"
          :href="effectiveHomepage"
          external
          variant="muted"
          class="plugin-details__homepage"
        >
          {{ t('settings.plugins.homepage') }}
          <Icon name="external-link" size="sm" />
        </Link>
      </section>
      <PluginCapabilities
        :capabilities="capabilities"
        :loading="capabilitiesLoading"
        :error="capabilitiesError"
        :plugin-id="pluginId"
        :managed="row.installedPlugin?.managed === true"
        :mcp-busy="mcpBusy"
        :authorization="authorization"
        :authorization-error="authorizationError"
        @authorize="authorize"
        @cancel="cancel"
        @reset="reset"
        @retry="refreshAuthorizationStatuses"
        @retry-capabilities="loadCapabilities"
        @toggle-mcp="onToggleMcp"
      />
      <section v-if="commandsForPlugin.length > 0" class="plugin-details__section">
        <h4 class="plugin-details__section-title">{{ t('settings.plugins.commands') }}</h4>
        <ul class="plugin-details__meta-list">
          <li v-for="cmd in commandsForPlugin" :key="`${cmd.pluginId}:${cmd.name}`" class="plugin-details__meta-item">
            <code class="plugin-details__code">/{{ cmd.pluginId }}:{{ cmd.name }}</code>
            <span v-if="cmd.description" class="plugin-details__meta-value">{{ cmd.description }}</span>
          </li>
        </ul>
      </section>
      <section v-if="pluginInfo?.hooks?.length" class="plugin-details__section">
        <h4 class="plugin-details__section-title">{{ t('settings.plugins.hooks') }}</h4>
        <ul class="plugin-details__meta-list">
          <li
            v-for="(hook, idx) in pluginInfo.hooks"
            :key="`${idx}:${hook.event}:${hook.command}`"
            class="plugin-details__meta-item"
          >
            <Badge size="sm" variant="neutral">{{ hook.event }}</Badge>
            <Badge v-if="hook.matcher" size="sm" variant="info">{{ hook.matcher }}</Badge>
            <code class="plugin-details__code">{{ hook.command }}</code>
          </li>
        </ul>
      </section>
      <section v-if="pluginInfo?.agents?.length" class="plugin-details__section">
        <h4 class="plugin-details__section-title">{{ t('settings.plugins.agents') }}</h4>
        <ul class="plugin-details__meta-list">
          <li v-for="agent in pluginInfo.agents" :key="agent" class="plugin-details__meta-item">
            <code class="plugin-details__code">{{ agent }}</code>
          </li>
        </ul>
      </section>
      <section v-if="pluginInfo && pluginInfo.diagnostics.length > 0" class="plugin-details__section">
        <h4 class="plugin-details__section-title">{{ t('settings.plugins.diagnostics') }}</h4>
        <ul class="plugin-details__meta-list">
          <li
            v-for="(diag, idx) in pluginInfo.diagnostics"
            :key="`${idx}:${diag.message}`"
            class="plugin-details__diagnostic"
          >
            <Badge size="sm" :variant="diagnosticVariant(diag.severity)">
              {{ diagnosticLabel(diag.severity) }}
            </Badge>
            <span class="plugin-details__meta-value">{{ diag.message }}</span>
          </li>
        </ul>
      </section>
      <section
        v-if="pluginInfo || sourceSummary || summaryCounts.length > 0 || authorLabel"
        class="plugin-details__section"
      >
        <h4 class="plugin-details__section-title">{{ t('settings.plugins.detailsMeta') }}</h4>
        <dl class="plugin-details__dl">
          <template v-if="sourceSummary">
            <dt class="plugin-details__dt">{{ t('settings.plugins.sourceLabel') }}</dt>
            <dd class="plugin-details__dd">{{ sourceSummary }}</dd>
          </template>
          <template v-if="authorLabel">
            <dt class="plugin-details__dt">{{ t('settings.plugins.authorLabel') }}</dt>
            <dd class="plugin-details__dd">{{ authorLabel }}</dd>
          </template>
          <template v-if="pluginInfo?.license">
            <dt class="plugin-details__dt">{{ t('settings.plugins.licenseLabel') }}</dt>
            <dd class="plugin-details__dd">{{ pluginInfo.license }}</dd>
          </template>
          <template v-if="pluginInfo?.root">
            <dt class="plugin-details__dt">{{ t('settings.plugins.installPathLabel') }}</dt>
            <dd class="plugin-details__dd plugin-details__dd--with-action">
              <code class="plugin-details__code">{{ pluginInfo.root }}</code>
              <Button
                v-if="revealInFolder"
                size="xs"
                variant="ghost"
                @click="revealInFolder(pluginInfo.root)"
              >
                {{ t('settings.plugins.openFolder') }}
              </Button>
            </dd>
          </template>
          <template v-if="pluginInfo?.manifestPath">
            <dt class="plugin-details__dt">{{ t('settings.plugins.manifestPathLabel') }}</dt>
            <dd class="plugin-details__dd"><code class="plugin-details__code">{{ pluginInfo.manifestPath }}</code></dd>
          </template>
          <template v-if="pluginInfo?.shadowedManifestPath">
            <dt class="plugin-details__dt">{{ t('settings.plugins.shadowedManifestLabel') }}</dt>
            <dd class="plugin-details__dd"><code class="plugin-details__code">{{ pluginInfo.shadowedManifestPath }}</code></dd>
          </template>
        </dl>
        <div v-if="summaryCounts.length > 0" class="plugin-details__counts">
          <Badge v-for="label in summaryCounts" :key="label" size="sm" variant="neutral">
            {{ label }}
          </Badge>
        </div>
      </section>
    </div>
  </section>
</template>

<style scoped>
.plugin-details {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
  -webkit-user-select: text;
  user-select: text;
}

.plugin-details__header {
  display: flex;
  align-items: center;
  gap: var(--space-2);
}

.plugin-details__title,
.plugin-details__name,
.plugin-details__description,
.plugin-details__section-title {
  margin: 0;
}

.plugin-details__title {
  color: var(--color-text-muted);
  font-size: var(--text-base);
  font-weight: var(--weight-regular);
}

.plugin-details__hero {
  display: flex;
  align-items: flex-start;
  flex-wrap: wrap;
  gap: var(--space-3);
}

.plugin-details__hero > :deep(.plugin-actions) {
  flex: none;
  padding: 0;
}

.plugin-details__identity {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: var(--space-2);
  min-width: 0;
}

.plugin-details__name-line {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-2);
}

.plugin-details__name {
  color: var(--color-text);
  font-size: var(--text-lg);
  font-weight: var(--weight-medium);
}

.plugin-details__badge--official {
  background: var(--color-text);
  color: var(--color-surface);
}

.plugin-details__status-badge {
  display: inline-flex;
  padding: 0;
  border: none;
  border-radius: var(--radius-full);
  background: transparent;
  cursor: pointer;
}

.plugin-details__status-badge:hover :deep(.ui-badge) {
  border-color: var(--color-warning);
}

.plugin-details__status-badge:focus-visible {
  outline: none;
  box-shadow: var(--p-focus-ring);
}

.plugin-details__status-waiting {
  gap: var(--space-1);
}

.plugin-details__tagline {
  max-width: 760px;
  margin: 0;
  color: var(--color-text-muted);
  font-size: var(--text-sm);
  line-height: var(--leading-relaxed);
  overflow-wrap: anywhere;
}

.plugin-details__content,
.plugin-details__section {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}

.plugin-details__section-title {
  color: var(--color-text);
  font-size: var(--text-base);
  font-weight: var(--weight-medium);
}

.plugin-details__description {
  color: var(--color-text);
  font-size: var(--text-sm);
  line-height: var(--leading-relaxed);
  white-space: pre-wrap;
}

.plugin-details__homepage {
  display: inline-flex;
  align-items: center;
  align-self: flex-start;
  gap: var(--space-1);
}

.plugin-details > :deep(.plugin-status) {
  padding: 0 0 var(--space-4);
}

.plugin-details__meta-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  margin: 0;
  padding: 0;
  list-style: none;
}

.plugin-details__meta-item,
.plugin-details__diagnostic {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: var(--space-2);
  font-size: var(--text-xs);
  line-height: var(--leading-relaxed);
}

.plugin-details__meta-value {
  color: var(--color-text-muted);
  overflow-wrap: anywhere;
}

.plugin-details__code {
  font-family: var(--font-mono);
  font-size: var(--text-xs);
  color: var(--color-text);
  overflow-wrap: anywhere;
}

.plugin-details__dl {
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  gap: var(--space-2) var(--space-4);
  margin: 0;
  font-size: var(--text-xs);
}

.plugin-details__dt {
  color: var(--color-text-muted);
}

.plugin-details__dd {
  margin: 0;
  color: var(--color-text);
  overflow-wrap: anywhere;
}

.plugin-details__dd--with-action {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-2);
}

.plugin-details__counts {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
}
</style>
