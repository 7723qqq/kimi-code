<script setup lang="ts">
import { computed, inject, onMounted, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { useUpdateStatus } from '@moonshot-ai/app-client/composables';
import { FONT_SIZE_MAX, FONT_SIZE_MIN, useFontPrefs } from '@moonshot-ai/app-core/composables';
import { copyTextToClipboard } from '@moonshot-ai/app-core/lib';
import { Button, Icon, SegmentedControl, Select, Switch } from '@moonshot-ai/app-ui';
import { selectTerminalRuntime, type TerminalProfile, type TerminalSource } from '../../../shared/terminal-activity';
import { useNativeTerminal, type TerminalPreferences } from '../../composables/useNativeTerminal';
import { useTerminalScreenReader } from '../../composables/useTerminalScreenReader';

const { t } = useI18n();
const store = useNativeTerminal();
const { runtimes, runtimeError, loadingRuntimes, preferences } = store;
const { fontPrefs, setFontPref: persistFont } = useFontPrefs();
const setFontPref = inject('terminal-font-preview', persistFont);
const { terminalScreenReader, setTerminalScreenReader } = useTerminalScreenReader();
const saveFailed = ref(false);
const managingPowerShell = ref(false);
const updateMessage = ref('');
const checking = ref(false);
const copyMessage = ref('');
const linkError = ref(false);
const command = 'kimi shells provision --pwsh';
const shells = ['pwsh', 'bash'] as const;
const windows = computed(() => runtimes.value?.windows === true);
const current = computed(() => runtimes.value && selectTerminalRuntime(runtimes.value, preferences.value.profile));
const shell = computed(() => preferences.value.profile?.shell ?? current.value?.shell ?? (windows.value ? 'pwsh' : 'default'));
const source = computed(() => preferences.value.profile?.source ?? (windows.value && shell.value !== 'default' ? 'internal' : 'system'));
const options = computed(() => {
  const choices = [{ value: 'pwsh', label: t('terminal.pwsh') }, { value: 'bash', label: t('terminal.bash') }];
  const login = runtimes.value?.runtimes.find(item => item.shell === 'default');
  if (login && (!windows.value || !runtime('system', 'pwsh') || shell.value === 'default')) {
    choices.unshift({ value: 'default', label: t('terminal.loginShell', { name: login.name }) });
  }
  return choices;
});
const sizes = computed(() => {
  const result = [{ value: '', label: t('terminal.autoSize') }];
  for (let size = FONT_SIZE_MIN; size <= FONT_SIZE_MAX; size++) {
    const value = String(size);
    result.push({ value, label: value });
  }
  return result;
});

function runtime(origin: TerminalSource, kind: TerminalProfile['shell']) {
  return runtimes.value?.runtimes.find(item => item.source === origin && item.shell === kind);
}
function version(origin: TerminalSource, kind: TerminalProfile['shell']): string {
  const installed = runtime(origin, kind);
  return installed ? installed.version ?? t('terminal.unknownVersion') : t('terminal.notInstalled');
}
function save(patch: Partial<TerminalPreferences>): void {
  saveFailed.value = !store.savePreferences({ ...preferences.value, ...patch });
}
function setProfile(kind: string, origin: string): void {
  if (kind !== 'pwsh' && kind !== 'bash' && kind !== 'default') return;
  if (origin !== 'internal' && origin !== 'system') return;
  save({ profile: { shell: kind, source: kind === 'default' ? 'system' : origin } });
}
async function copyCommand(): Promise<void> {
  copyMessage.value = await copyTextToClipboard(command) ? t('terminal.copied') : t('terminal.copyFailed');
}
async function checkDesktopUpdate(): Promise<void> {
  if (checking.value) return;
  checking.value = true;
  updateMessage.value = '';
  try {
    const result = await useUpdateStatus().checkAndOpen();
    switch (result.outcome) {
      case 'available': updateMessage.value = t('settings.updateCheckAvailable', { version: result.version ?? '' }); break;
      case 'latest': updateMessage.value = t('settings.updateCheckLatest'); break;
      case 'unsupported': updateMessage.value = t('settings.updateCheckUnsupported'); break;
      case 'error': updateMessage.value = t('settings.updateCheckFailed'); break;
    }
  } catch {
    updateMessage.value = t('settings.updateCheckFailed');
  } finally {
    checking.value = false;
  }
}
async function openGuide(kind: 'pwsh' | 'bash'): Promise<void> {
  const bridge = (window as { kimiDesktop?: { openExternal?: (url: string) => Promise<void> } }).kimiDesktop;
  const url = kind === 'pwsh' ? 'https://learn.microsoft.com/powershell/scripting/install/installing-powershell'
    : windows.value ? 'https://gitforwindows.org/' : 'https://www.gnu.org/software/bash/';
  linkError.value = false;
  if (!bridge?.openExternal) { linkError.value = true; return; }
  try { await bridge.openExternal(url); } catch { linkError.value = true; }
}

onMounted(() => { void store.refreshRuntimes(); });
</script>

<template>
  <div class="terminal-settings" data-testid="terminalSettings">
    <section>
      <h3 class="sec-title">{{ t('terminal.newTab') }}</h3>
      <div class="settings-group">
        <div class="row">
          <span class="rlabel">{{ t('terminal.defaultShell') }}<span class="hint">{{ t('terminal.defaultHint') }}</span></span>
          <SegmentedControl
            data-pf="shell" :aria-label="t('terminal.defaultShell')" :model-value="shell" :options="options"
            :disabled="!runtimes" @update:model-value="setProfile($event, source)"
          />
        </div>
        <div class="row">
          <span class="rlabel">{{ t('terminal.source') }}<span class="hint">{{ windows ? t('terminal.sourceHint') : t('terminal.windowsOnly') }}</span></span>
          <SegmentedControl
            data-pf="source" :aria-label="t('terminal.source')" :model-value="source"
            :disabled="!windows || shell === 'default'"
            :options="[{ value: 'internal', label: t('terminal.preferInternal') }, { value: 'system', label: t('terminal.preferSystem') }]"
            @update:model-value="setProfile(shell, $event)"
          />
        </div>
        <div class="row">
          <span class="rlabel">{{ t('terminal.dock') }}<span class="hint">{{ t('terminal.dockHint') }}</span></span>
          <SegmentedControl
            data-pf="terminal" :aria-label="t('terminal.dock')" :model-value="preferences.dock"
            :options="[{ value: 'bottom', label: t('terminal.bottom') }, { value: 'right', label: t('terminal.right'), icon: 'panel-expand-right' }]"
            @update:model-value="save({ dock: $event === 'right' ? 'right' : 'bottom' })"
          />
        </div>
        <div class="pf-next" role="status" :title="current?.path">
          <Icon name="terminal" size="sm" />
          <span v-if="loadingRuntimes">{{ t('terminal.detecting') }}</span>
          <span v-else-if="runtimeError">{{ t('terminal.probeFailed') }} · {{ runtimeError }}</span>
          <span v-else-if="current">
            {{ t('terminal.next', { name: current.name, source: current.source === 'internal' ? t('terminal.internal') : t('terminal.system') }) }}
            <strong v-if="current.version"> · {{ current.version }}</strong>
          </span>
          <span v-else>{{ runtimes ? t('terminal.missing') : t('terminal.unavailable') }}</span>
        </div>
        <p v-if="saveFailed" role="alert">{{ t('terminal.saveFailed') }}</p>
      </div>
    </section>
    <section v-if="windows">
      <h3 class="sec-title">{{ t('terminal.internalVersions') }}</h3>
      <div class="settings-group">
        <div class="row">
          <span class="rlabel" :title="runtime('internal', 'pwsh')?.path">
            {{ t('terminal.pwsh') }}<span class="hint">{{ version('internal', 'pwsh') }}</span>
          </span>
          <Button variant="outline" data-upgrade="pwsh" :aria-expanded="managingPowerShell" @click="managingPowerShell = !managingPowerShell">
            {{ runtime('internal', 'pwsh') ? t('terminal.upgrade') : t('terminal.install') }}
          </Button>
        </div>
        <div v-if="managingPowerShell" class="manage">
          <p>{{ t('terminal.manageHint') }}</p>
          <div class="command"><code>{{ command }}</code><Button variant="secondary" size="xs" @click="copyCommand">{{ t('terminal.copyCommand') }}</Button></div>
          <span role="status">{{ copyMessage }}</span>
        </div>
        <div class="row">
          <span class="rlabel" :title="runtime('internal', 'bash')?.path">
            {{ runtime('internal', 'bash')?.name ?? t('terminal.msysBash') }}<span class="hint">{{ version('internal', 'bash') }}</span>
          </span>
          <Button variant="outline" data-upgrade="bash" :loading="checking" @click="checkDesktopUpdate">
            {{ checking ? t('settings.updateChecking') : t('settings.checkUpdateBtn') }}
          </Button>
        </div>
        <p class="note">{{ t('terminal.updateHint') }}</p>
        <p v-if="updateMessage" role="status">{{ updateMessage }}</p>
      </div>
    </section>
    <section>
      <h3 class="sec-title">{{ t('terminal.display') }}</h3>
      <div class="settings-group">
        <div class="row">
          <span class="rlabel">{{ t('terminal.fontSize') }}<span class="hint">{{ t('terminal.fontHint') }}</span></span>
          <div class="select-wrap">
            <Select
              data-pf="termFont" :aria-label="t('terminal.fontSize')" :options="sizes" :model-value="fontPrefs.terminal.size ?? ''"
              @update:model-value="setFontPref('terminal', { size: $event ? Number($event) : null })"
            />
          </div>
        </div>
        <div class="row">
          <span class="rlabel">{{ t('settings.terminalScreenReader') }}<span class="hint">{{ t('settings.terminalScreenReaderHint') }}</span></span>
          <Switch data-pf="screenReader" :label="t('settings.terminalScreenReader')" :model-value="terminalScreenReader" @update:model-value="setTerminalScreenReader" />
        </div>
      </div>
      <p class="note">{{ t('terminal.versionNote') }}</p>
    </section>
    <section>
      <div class="heading">
        <h3 class="sec-title">{{ t('terminal.systemVersions') }}</h3>
        <Button variant="secondary" size="xs" :loading="loadingRuntimes" @click="store.refreshRuntimes()">{{ t('terminal.refresh') }}</Button>
      </div>
      <div v-if="runtimes" class="settings-group">
        <div v-for="kind in shells" :key="kind" class="row">
          <span class="rlabel">
            {{ runtime('system', kind)?.name ?? (kind === 'pwsh' ? t('terminal.pwsh') : windows ? t('terminal.gitBash') : t('terminal.bash')) }} · {{ version('system', kind) }}
            <span class="hint path">{{ runtime('system', kind)?.path }}</span>
          </span>
          <Button variant="secondary" size="xs" :title="t('terminal.official')" @click="openGuide(kind)">{{ t('terminal.manage') }}</Button>
        </div>
      </div>
      <p v-if="linkError" role="alert">{{ t('terminal.linkFailed') }}</p>
    </section>
  </div>
</template>

<style scoped src="@moonshot-ai/app-components/settings-common.css"></style>
<style scoped>
.terminal-settings { display: grid; grid-template-columns: minmax(0, 1fr); gap: 24px; container: terminal-settings / inline-size; }
.settings-group > .row { padding-block: 10px; }
.row > :last-child { flex-shrink: 0; }
.settings-group > .note, .manage { margin: 0 0 12px; font-size: var(--text-xs); }
.settings-group > [role='status']:not(.pf-next) { margin-bottom: 12px; color: var(--color-accent); }
.settings-group [data-upgrade] { color: var(--color-accent); }
.pf-next, .command, .heading { display: flex; align-items: center; gap: var(--space-2); }
.pf-next { margin: 0 0 14px; padding: 12px; background: var(--color-accent-soft); color: var(--color-accent); border-radius: 8px; overflow-wrap: anywhere; }
.command, .heading { justify-content: space-between; margin-bottom: 8px; flex-wrap: wrap; }
.path, .command code { user-select: text; overflow-wrap: anywhere; font-family: var(--font-mono); }
.note, .manage, [role='status'] { font-size: var(--text-sm); line-height: 1.5; }
.note, .manage { color: var(--color-text-muted); }
[role='alert'] { color: var(--color-danger); }
@container terminal-settings (max-width: 480px) {
  .settings-group > .row { flex-wrap: wrap; gap: var(--space-2); }
  .row > :last-child { flex-shrink: 1; }
}
</style>
