<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch, type ComponentPublicInstance } from 'vue';
import { useI18n } from 'vue-i18n';
import UserMenuWorkspaceItem from './UserMenuWorkspaceItem.vue';
import type { ManagedQuotaResult, ManagedWorkspace } from '../api/types';
import { showWorkspaceSwitchFailureToast } from '../lib/workspaceSwitchToast';
import { toast, useKimiWebClient, type ColorScheme } from '@moonshot-ai/app-client/client';
import { useConfirmDialog } from '@moonshot-ai/app-client/composables';
import { availableLocales, setLocale, type LocaleCode } from '../i18n';
import { resolvedBindingKeys } from '../composables/useShortcuts';
import { useInternalPage } from '../internal-page/useInternalPage';
import {
  formatQuotaLabel,
  formatResetAt,
  isRcLocation,
  managedWorkspaceDisplayName,
  quotaUsageRows,
  resolveSubmenuPlacement,
  shouldShowUpgrade,
  usagePercent,
} from '@moonshot-ai/app-core/lib';
import { track } from '@moonshot-ai/app-client/contracts';
import {
  Avatar,
  Badge,
  Button,
  focusMenuContainerItem,
  Icon,
  isImeKeyEvent,
  Kbd,
  Menu,
  MenuItem,
  MenuSearch,
  ScrollArea,
  Spinner,
} from '@moonshot-ai/app-ui';

const INLINE_WORKSPACE_LIMIT = 3;
const SUBMENU_CLOSE_DELAY_MS = 220;
const WORKSPACE_ROLE_PRIORITY = ['owner', 'member', 'guest'] as const;
type WorkspaceRole = (typeof WORKSPACE_ROLE_PRIORITY)[number];

const emit = defineEmits<{
  login: [];
  openSettings: [];
}>();

const { t, locale } = useI18n();
const client = useKimiWebClient();
const { confirm } = useConfirmDialog();
const internalPage = useInternalPage();

const signedIn = computed(() => client.managedProviderStatus.value === 'authenticated');
const rcMode = isRcLocation(window.location);
const userInfo = client.managedUserInfo;
const membership = client.managedMembership;
const managedWorkspaces = client.managedWorkspaces;
const workspacesLoading = client.managedWorkspacesLoading;
const workspacesError = client.managedWorkspacesError;
const showWorkspaceSection = computed(() => signedIn.value);
const recentWorkspaceKeys = client.recentWorkspaceKeys;
const switchingKey = client.switchingWorkspaceKey;
const isSwitchingWorkspace = computed(() => switchingKey.value !== null);

const nickname = computed(() => userInfo.value?.nickname || t('sidebar.defaultUserName'));
const showUpgrade = computed(() => membership.value === 'free' || shouldShowUpgrade(userInfo.value?.userLevel));
const showUsageRow = computed(() => membership.value !== 'free');
const accountLevel = computed(() => userInfo.value?.userLevelName?.trim() ?? '');
const triggerLabel = computed(() => (signedIn.value ? t('account.menuLabel') : t('sidebar.signIn')));

const primaryWorkspaces = computed<readonly ManagedWorkspace[]>(() => {
  const all = managedWorkspaces.value;
  if (all.length <= INLINE_WORKSPACE_LIMIT) return all;
  const picked: ManagedWorkspace[] = [];
  const pickedKeys = new Set<string>();
  const add = (entry: ManagedWorkspace | undefined): void => {
    if (!entry || pickedKeys.has(entry.key) || picked.length >= INLINE_WORKSPACE_LIMIT) return;
    picked.push(entry);
    pickedKeys.add(entry.key);
  };
  add(all.find((entry) => entry.current));
  for (const key of recentWorkspaceKeys.value) {
    add(all.find((entry) => entry.key === key));
  }
  for (const entry of all) {
    add(entry);
  }
  return picked;
});

const overflowWorkspaces = computed<readonly ManagedWorkspace[]>(() => {
  const all = managedWorkspaces.value;
  if (all.length <= INLINE_WORKSPACE_LIMIT) return [];
  const primaryKeys = new Set(primaryWorkspaces.value.map((entry) => entry.key));
  return all.filter((entry) => !primaryKeys.has(entry.key));
});

const switchingOverflowWorkspace = computed(
  () =>
    switchingKey.value !== null &&
    overflowWorkspaces.value.some((entry) => entry.key === switchingKey.value),
);

const workspaceQuery = ref('');
const workspaceSearchRef = ref<InstanceType<typeof MenuSearch> | null>(null);

const filteredWorkspaces = computed<readonly ManagedWorkspace[]>(() => {
  const q = workspaceQuery.value.trim().toLowerCase();
  if (!q) return managedWorkspaces.value;
  return managedWorkspaces.value.filter((entry) =>
    [managedWorkspaceDisplayName(entry, t), workspaceSubtitle(entry)].some((text) =>
      text.toLowerCase().includes(q),
    ),
  );
});

const WORKSPACE_ROLE_LABEL_KEYS: Record<WorkspaceRole, string> = {
  owner: 'account.roleOwner',
  member: 'account.roleMember',
  guest: 'account.roleGuest',
};

function normalizeWorkspaceRole(raw: string): WorkspaceRole | null {
  const token = raw.trim().toUpperCase().replace(/^ROLE_/, '');
  if (token === 'OWNER') return 'owner';
  if (token === 'MEMBER') return 'member';
  if (token === 'GUEST' || token === 'VISITOR') return 'guest';
  return null;
}

function workspaceRoleLabel(ws: ManagedWorkspace): string | null {
  const roles = new Set<WorkspaceRole>();
  for (const raw of ws.roles) {
    const role = normalizeWorkspaceRole(raw);
    if (role !== null) roles.add(role);
  }
  const matched = WORKSPACE_ROLE_PRIORITY.find((role) => roles.has(role));
  return matched === undefined ? null : t(WORKSPACE_ROLE_LABEL_KEYS[matched]);
}

function workspaceSubtitle(ws: ManagedWorkspace): string {
  if (ws.disabled) return t('account.workspaceDisabledHint');
  const role = workspaceRoleLabel(ws);
  if (role !== null) return role;
  return ws.kind === 'personal' ? t('account.personalWorkspace') : t('account.businessWorkspace');
}

function workspaceTooltip(ws: ManagedWorkspace): string {
  const name = managedWorkspaceDisplayName(ws, t);
  const kindText =
    ws.kind === 'personal' ? t('account.personalWorkspace') : t('account.businessWorkspace');
  if (ws.kind === 'business' && ws.disabled) {
    return `${name} · ${t('account.workspaceDisabledTitle')} (${t('account.workspaceDisabledHint')})`;
  }
  return `${name} · ${kindText}`;
}

async function onSelectWorkspace(ws: ManagedWorkspace): Promise<void> {
  if (ws.disabled || (!ws.current && !ws.switchable) || isSwitchingWorkspace.value) return;
  if (ws.current) {
    closeMenu(true);
    return;
  }
  const target =
    ws.kind === 'personal'
      ? ({ kind: 'personal' } as const)
      : ({ kind: 'business', businessId: ws.businessId } as const);
  const outcome = await client.switchManagedWorkspace(target, ws.name);
  if (outcome.ok) {
    usageResult.value = null;
    closeMenu(true);
    toast({
      variant: 'success',
      position: 'bottom-right',
      title: t('account.switchSuccessToast', { name: managedWorkspaceDisplayName(ws, t) }),
    });
    if (outcome.warning) {
      client.notify({ severity: 'warning', title: outcome.warning });
    }
    return;
  }
  showWorkspaceSwitchFailureToast(outcome, t);
}

function clearWorkspaceSearch(): void {
  workspaceQuery.value = '';
  void nextTick(() => workspaceSearchRef.value?.focus());
}

const colorScheme = client.colorScheme;
const themeLabel = computed(() => t(`theme.${colorScheme.value}`));
const themeIcon = computed(() =>
  colorScheme.value === 'light' ? 'light-mode' : colorScheme.value === 'dark' ? 'dark-mode' : 'follow-system',
);
const themeOptions: readonly { value: ColorScheme; labelKey: string; icon: string }[] = [
  { value: 'light', labelKey: 'theme.light', icon: 'light-mode' },
  { value: 'dark', labelKey: 'theme.dark', icon: 'dark-mode' },
  { value: 'system', labelKey: 'theme.system', icon: 'follow-system' },
];

function chooseColorScheme(scheme: ColorScheme): void {
  closeMenu(true);
  client.setColorScheme(scheme);
  track('settings_changed', { key: 'theme', value: scheme, source_panel: 'user_menu' });
}

const currentLanguageLabel = computed(
  () => availableLocales.find((l) => l.code === locale.value)?.label ?? locale.value,
);

function chooseLanguage(code: LocaleCode): void {
  closeMenu(true);
  if (locale.value !== code) {
    setLocale(code);
    track('settings_changed', { key: 'language', value: code, source_panel: 'user_menu' });
  }
}

const settingsShortcutKeys = computed(() => resolvedBindingKeys('openSettings'));

const menuOpen = ref(false);
const menuStyle = ref<Record<string, string>>({});
const menuRef = ref<InstanceType<typeof Menu> | null>(null);
const triggerRef = ref<HTMLElement | null>(null);
let triggerObserver: ResizeObserver | null = null;
const pendingFocusKey = ref<string | null>(null);

function isInsideMenuSurface(target: Element): boolean {
  return Boolean(
    target.closest('.user-menu') || target.closest('.user-submenu') || target.closest('.user-menu-trigger'),
  );
}

function onDocMousedown(e: MouseEvent): void {
  const target = e.target as Element;
  if (isInsideMenuSurface(target)) return;
  closeMenu();
}

function onDocFocusin(e: FocusEvent): void {
  const target = e.target;
  if (!(target instanceof Element)) return;
  if (isInsideMenuSurface(target)) return;
  closeMenu();
}

function onDocKeydown(e: KeyboardEvent): void {
  if (isImeKeyEvent(e) || e.key !== 'Escape') return;
  e.preventDefault();
  e.stopPropagation();
  if (openSubmenu.value !== null) {
    closeSubmenu(true);
    return;
  }
  closeMenu(true);
}

function onWindowResize(): void {
  closeMenu();
}

async function toggleMenu(): Promise<void> {
  if (menuOpen.value) {
    closeMenu(true);
    return;
  }
  menuOpen.value = true;
  if (signedIn.value && showUsageRow.value) void loadUsage();
  document.addEventListener('mousedown', onDocMousedown);
  document.addEventListener('focusin', onDocFocusin);
  document.addEventListener('keydown', onDocKeydown, true);
  window.addEventListener('resize', onWindowResize);
  await nextTick();
  if (!menuOpen.value) return;
  positionMenu();
  const btn = triggerRef.value;
  const menu = menuRef.value?.el;
  suppressRowFocusOpen = true;
  menu?.querySelector<HTMLButtonElement>('button:not(:disabled)')?.focus({ preventScroll: true });
  suppressRowFocusOpen = false;
  if (btn && menu && typeof ResizeObserver !== 'undefined') {
    triggerObserver = new ResizeObserver(syncMenuBox);
    triggerObserver.observe(btn);
    triggerObserver.observe(menu);
  }
}

function clampMenuLeft(anchorLeft: number, menuWidth: number): number {
  return Math.min(window.innerWidth - menuWidth - 10, Math.max(10, anchorLeft));
}

function positionMenu(): void {
  const btn = triggerRef.value;
  const menu = menuRef.value?.el;
  if (!btn || !menu) return;
  const r = btn.getBoundingClientRect();
  const gap = 8;
  const margin = 10;
  const menuH = menu.offsetHeight;
  const left = `${Math.round(clampMenuLeft(r.left, menu.offsetWidth))}px`;
  if (r.top - menuH - gap < margin) {
    menuStyle.value = {
      left,
      top: `${Math.round(Math.min(r.bottom + gap, window.innerHeight - menuH - margin))}px`,
      bottom: 'auto',
      transformOrigin: 'top left',
      '--menu-pop-shift': '-2px',
    };
  } else {
    menuStyle.value = {
      left,
      top: 'auto',
      bottom: `${Math.round(window.innerHeight - r.top + gap)}px`,
      transformOrigin: 'bottom left',
      '--menu-pop-shift': '2px',
    };
  }
}

function syncMenuBox(): void {
  positionMenu();
  if (openSubmenu.value) void nextTick(positionSubmenu);
}

function closeMenu(restoreFocus = false): void {
  menuOpen.value = false;
  openSubmenu.value = null;
  workspaceQuery.value = '';
  pendingFocusKey.value = null;
  cancelSubmenuClose();
  triggerObserver?.disconnect();
  triggerObserver = null;
  document.removeEventListener('mousedown', onDocMousedown);
  document.removeEventListener('focusin', onDocFocusin);
  document.removeEventListener('keydown', onDocKeydown, true);
  window.removeEventListener('resize', onWindowResize);
  if (restoreFocus) triggerRef.value?.focus({ preventScroll: true });
}

onBeforeUnmount(() => closeMenu());

type SubmenuTarget = 'workspaces' | 'usage' | 'theme' | 'language';

const openSubmenu = ref<SubmenuTarget | null>(null);
const submenuLabel = computed(() => {
  switch (openSubmenu.value) {
    case 'workspaces': return t('account.menuMoreWorkspaces');
    case 'usage': return t('settings.planUsage.title');
    case 'theme': return t('theme.colorSchemeLabel');
    case 'language': return t('sidebar.language');
    default: return;
  }
});
const submenuStyle = ref<Record<string, string>>({});
const submenuRef = ref<InstanceType<typeof Menu> | null>(null);
const rowEls: Record<SubmenuTarget, HTMLElement | null> = {
  workspaces: null,
  usage: null,
  theme: null,
  language: null,
};
let submenuCloseTimer: ReturnType<typeof setTimeout> | null = null;
let suppressRowFocusOpen = false;

function setRowRef(target: SubmenuTarget) {
  return (el: Element | ComponentPublicInstance | null): void => {
    rowEls[target] =
      el instanceof HTMLElement ? el : (((el as ComponentPublicInstance | null)?.$el as HTMLElement | undefined) ?? null);
  };
}

function focusSubmenuFirstItem(target: SubmenuTarget): void {
  const submenu = submenuRef.value?.el;
  if (!submenu) return;
  if (target === 'workspaces') {
    workspaceSearchRef.value?.focus();
    return;
  }
  const first = submenu.querySelector<HTMLElement>('.ui-menu-item:not(:disabled)');
  if (first) {
    first.focus({ preventScroll: true });
    return;
  }
  submenu.focus({ preventScroll: true });
}

function openSubmenuFor(target: SubmenuTarget, focusFirst = false): void {
  cancelSubmenuClose();
  openSubmenu.value = target;
  void nextTick(() => {
    positionSubmenu();
    if (focusFirst) focusSubmenuFirstItem(target);
  });
}

function closeSubmenu(restoreFocus = false): void {
  const target = openSubmenu.value;
  const anchor = target !== null ? rowEls[target] : null;
  cancelSubmenuClose();
  openSubmenu.value = null;
  workspaceQuery.value = '';
  if (!restoreFocus || !anchor) return;
  suppressRowFocusOpen = true;
  anchor.focus({ preventScroll: true });
  void nextTick(() => {
    suppressRowFocusOpen = false;
  });
}

function onParentRowFocus(target: SubmenuTarget): void {
  if (suppressRowFocusOpen) return;
  openSubmenuFor(target);
}

function onMenuKeydown(e: KeyboardEvent): void {
  if (isImeKeyEvent(e) || !['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
  if (openSubmenu.value !== null) closeSubmenu();
  suppressRowFocusOpen = true;
  const moved = focusMenuContainerItem(menuRef.value?.el, e.key, e.shiftKey);
  suppressRowFocusOpen = false;
  if (moved) {
    e.preventDefault();
    e.stopPropagation();
  }
}

function onSubmenuKeydown(e: KeyboardEvent): void {
  if (isImeKeyEvent(e)) return;
  if (e.key === 'Escape' || e.key === 'ArrowLeft') {
    const active = document.activeElement;
    if (e.key === 'ArrowLeft' && active instanceof HTMLInputElement && active.value.length > 0) return;
    e.preventDefault();
    e.stopPropagation();
    closeSubmenu(true);
    return;
  }
  if (e.key === 'Tab') return;
  if (e.target instanceof HTMLInputElement) {
    if (e.key === 'Home' || e.key === 'End') return;
    if (e.key === 'Enter' && openSubmenu.value === 'workspaces') {
      e.preventDefault();
      e.stopPropagation();
      submenuRef.value?.el?.querySelector<HTMLButtonElement>('.user-menu-ws-item:not(:disabled)')?.click();
      return;
    }
  }
  if (focusMenuContainerItem(submenuRef.value?.el, e.key, e.shiftKey)) {
    e.preventDefault();
    e.stopPropagation();
  }
}

function onSubmenuFocusOut(e: FocusEvent): void {
  const target = e.target;
  if (target instanceof Node && !submenuRef.value?.el?.contains(target)) {
    return;
  }
  const related = e.relatedTarget;
  if (related instanceof Node && submenuRef.value?.el?.contains(related)) {
    return;
  }
  scheduleSubmenuClose();
}

function onParentRowKeydown(e: KeyboardEvent, target: SubmenuTarget): void {
  if (e.key !== 'Enter' && e.key !== ' ' && e.key !== 'ArrowRight') return;
  e.preventDefault();
  openSubmenuFor(target, true);
}

function rememberActiveRow(): void {
  const active = document.activeElement;
  if (!(active instanceof HTMLElement)) {
    pendingFocusKey.value = null;
    return;
  }
  pendingFocusKey.value = active.dataset.account ?? active.dataset.workspaceKey ?? null;
}

function findFocusTarget(key: string): HTMLElement | null {
  const roots = [menuRef.value?.el, submenuRef.value?.el];
  for (const root of roots) {
    if (!root) continue;
    for (const node of root.querySelectorAll<HTMLElement>('[data-account], [data-workspace-key]')) {
      if (node.dataset.account === key || node.dataset.workspaceKey === key) return node;
    }
  }
  return null;
}

function restorePendingFocus(): void {
  const key = pendingFocusKey.value;
  if (key === null || !menuOpen.value || workspacesLoading.value) return;
  const target = findFocusTarget(key);
  pendingFocusKey.value = null;
  target?.focus({ preventScroll: true });
}

async function refreshWorkspaces(): Promise<void> {
  rememberActiveRow();
  await client.reloadManagedWorkspaces();
  await nextTick();
  restorePendingFocus();
}

function scheduleSubmenuClose(): void {
  cancelSubmenuClose();
  if (isSwitchingWorkspace.value && openSubmenu.value === 'workspaces') return;
  submenuCloseTimer = setTimeout(() => {
    closeSubmenu();
  }, SUBMENU_CLOSE_DELAY_MS);
}

function cancelSubmenuClose(): void {
  if (submenuCloseTimer !== null) {
    clearTimeout(submenuCloseTimer);
    submenuCloseTimer = null;
  }
}

function positionSubmenu(): void {
  const target = openSubmenu.value;
  const menu = menuRef.value?.el;
  const submenu = submenuRef.value?.el;
  const row = target !== null ? rowEls[target] : null;
  if (!menu || !submenu || !row) return;
  const gap = 4;
  const margin = 8;
  const menuR = menu.getBoundingClientRect();
  const rowR = row.getBoundingClientRect();
  const subH = submenu.offsetHeight;
  const subW = submenu.offsetWidth;
  const placement = resolveSubmenuPlacement(subW, rowR, window.innerWidth, gap, margin);
  const stacked = placement.maxWidth < subW;
  const flipped = !stacked && placement.flipped;
  const left = stacked ? clampMenuLeft(rowR.left, subW) : placement.left;
  const y = stacked
    ? menuR.bottom + gap + subH <= window.innerHeight - margin
      ? menuR.bottom + gap
      : menuR.top - subH - gap
    : rowR.top - gap;
  const top = Math.max(margin, Math.min(y, window.innerHeight - subH - margin));
  submenuStyle.value = {
    top: `${Math.round(top)}px`,
    left: `${Math.round(left)}px`,
    transformOrigin: flipped ? 'top right' : 'top left',
    '--menu-pop-shift': '-2px',
  };
}

const usageLoading = ref(false);
const usageResult = ref<ManagedQuotaResult | null>(null);
let usageFetchGeneration = 0;

async function loadUsage(): Promise<void> {
  const generation = ++usageFetchGeneration;
  usageLoading.value = true;
  try {
    const result = await client.getUsage();
    if (generation === usageFetchGeneration) usageResult.value = result;
  } catch {
    if (generation === usageFetchGeneration) usageResult.value = null;
  } finally {
    if (generation === usageFetchGeneration) usageLoading.value = false;
  }
}

watch([usageLoading, usageResult], async () => {
  if (openSubmenu.value !== 'usage') return;
  await nextTick();
  positionSubmenu();
});

watch(menuOpen, (open) => {
  workspaceQuery.value = '';
  if (open && signedIn.value && !isSwitchingWorkspace.value) {
    void client.probeManagedMembership();
  }
});

watch(overflowWorkspaces, (items) => {
  if (openSubmenu.value === 'workspaces' && items.length === 0 && !workspacesLoading.value && !workspacesError.value) {
    closeSubmenu();
    void nextTick(() => menuRef.value?.el?.querySelector<HTMLElement>('[data-account="wsRefresh"]')?.focus());
  }
});

watch(signedIn, (authenticated) => {
  if (authenticated) return;
  usageFetchGeneration += 1;
  usageLoading.value = false;
  usageResult.value = null;
  if (openSubmenu.value === 'workspaces' || openSubmenu.value === 'usage') closeSubmenu();
  if (menuOpen.value) void nextTick(syncMenuBox);
});

watch(client.businessMembershipRevokedOpen, (revokedOpen) => {
  if (menuOpen.value && revokedOpen) {
    closeMenu();
  }
});

watch(managedWorkspaces, async () => {
  if (!menuOpen.value) return;
  await nextTick();
  positionMenu();
  if (openSubmenu.value !== null) positionSubmenu();
});

watch([managedWorkspaces, workspacesLoading], async () => {
  if (pendingFocusKey.value === null) return;
  await nextTick();
  restorePendingFocus();
});

watch([workspaceQuery, workspacesLoading, workspacesError], async () => {
  if (openSubmenu.value !== 'workspaces') return;
  await nextTick();
  positionSubmenu();
});

const usageRows = computed(() => {
  if (usageResult.value?.kind !== 'ok') return [];
  return quotaUsageRows(usageResult.value.quota);
});

const usageErrorMessage = computed(() =>
  usageResult.value?.kind === 'error' ? usageResult.value.message : t('settings.planUsage.loadFailed'),
);

function resetHint(resetAt: string | undefined): string {
  return resetAt === undefined ? '' : formatResetAt(resetAt, t, locale.value);
}

function onUpgrade(): void {
  closeMenu(true);
  internalPage.open('/settings/account');
  track('upgrade_clicked', {});
}

function onLogin(): void {
  closeMenu(true);
  emit('login');
}

function onOpenSettings(): void {
  closeMenu(true);
  emit('openSettings');
}

async function onLogout(): Promise<void> {
  closeMenu(true);
  await confirm({
    title: t('sidebar.logoutConfirmTitle'),
    message: t('sidebar.logoutConfirmMessage'),
    variant: 'danger',
    initialFocus: 'cancel',
    confirmLabel: t('sidebar.signOut'),
    action: () => client.logout(),
  });
}
</script>

<template>
  <button
    ref="triggerRef"
    class="user-menu-trigger"
    data-testid="accountTrigger"
    type="button"
    aria-haspopup="menu"
    :aria-expanded="menuOpen"
    :aria-label="triggerLabel"
    :title="triggerLabel"
    @click.stop="toggleMenu"
    @keydown.down.prevent="!menuOpen && toggleMenu()"
  >
    <Avatar class="user-menu-avatar" :src="signedIn ? userInfo?.avatar : undefined" size="sm" shape="circle" aria-hidden="true">
      <template v-if="signedIn && !userInfo?.avatar">{{ Array.from(nickname.trim())[0]?.toUpperCase() }}</template>
    </Avatar>
    <template v-if="signedIn">
      <span class="user-menu-name">{{ nickname }}</span>
      <Badge v-if="accountLevel" variant="neutral" size="sm">{{ accountLevel }}</Badge>
    </template>
    <template v-else>
      <span class="user-menu-name">{{ t('sidebar.notSignedIn') }}</span>
    </template>
  </button>

  <!-- Teleport: the sidebar column's container-type would capture position:fixed and mis-anchor the menu. -->
  <Teleport to="body">
    <Transition name="ui-menu-pop">
      <Menu
        v-if="menuOpen"
        ref="menuRef"
        class="ui-menu-floating user-menu"
        data-testid="accountMenu"
        :aria-label="t('account.menuLabel')"
        :style="menuStyle"
        @scroll.passive="positionSubmenu"
        @click.stop
        @keydown="onMenuKeydown"
      >
        <template v-if="showWorkspaceSection">
          <div class="user-menu-ws-head">
            <div class="user-menu-section-title">{{ t('account.menuWorkspaces') }}</div>
            <button
              class="user-menu-ws-refresh ui-menu-item"
              role="menuitem"
              type="button"
              data-account="wsRefresh"
              :title="t('account.menuRefreshWorkspaces')"
              :aria-label="t('account.menuRefreshWorkspaces')"
              :disabled="isSwitchingWorkspace"
              @click="void refreshWorkspaces()"
              @mouseenter="scheduleSubmenuClose"
            >
              <Icon name="refresh" size="sm" />
            </button>
          </div>
          <template v-if="primaryWorkspaces.length > 0">
            <UserMenuWorkspaceItem
              v-for="ws in primaryWorkspaces"
              :key="ws.key"
              role="menuitemradio"
              data-account-option="workspace"
              :selected="ws.current"
              :workspace="ws"
              :subtitle="workspaceSubtitle(ws)"
              :tooltip="workspaceTooltip(ws)"
              :disabled="ws.disabled || (!ws.current && !ws.switchable) || isSwitchingWorkspace"
              :switching="switchingKey === ws.key"
              @mouseenter="scheduleSubmenuClose"
              @select="void onSelectWorkspace($event)"
            />
          </template>
          <div
            v-else-if="workspacesLoading"
            class="user-menu-ws-loading"
            role="status"
            :aria-label="t('account.loadingWorkspaces')"
          >
            <i></i><i></i><i></i>
          </div>
          <div v-else-if="!workspacesError" class="user-menu-ws-inline-state">
            {{ t('account.noWorkspaces') }}
          </div>
          <div v-if="workspacesError && !workspacesLoading" class="user-menu-ws-inline-state user-menu-ws-inline-state--error">
            <span>{{ t('account.loadWorkspacesFailed') }}</span>
            <Button
              variant="secondary"
              size="xs"
              data-account="wsRetry"
              :disabled="isSwitchingWorkspace"
              @click="void refreshWorkspaces()"
            >
              {{ t('account.retryWorkspaces') }}
            </Button>
          </div>

          <MenuItem
            v-if="overflowWorkspaces.length > 0"
            :ref="setRowRef('workspaces')"
            has-popup="menu"
            data-account="workspaces"
            :expanded="openSubmenu === 'workspaces'"
            @mouseenter="openSubmenuFor('workspaces')"
            @mouseleave="scheduleSubmenuClose"
            @focus="onParentRowFocus('workspaces')"
            @click="openSubmenuFor('workspaces', true)"
            @keydown="onParentRowKeydown($event, 'workspaces')"
          >
            <Icon name="grid-dots" size="sm" />
            <span class="user-menu-item-label">{{ t('account.menuMoreWorkspaces') }}</span>
            <Spinner v-if="switchingOverflowWorkspace" size="sm" />
            <Icon v-else name="chevron-right" size="sm" />
          </MenuItem>

          <MenuItem separator />
        </template>

        <template v-if="signedIn">
          <MenuItem
            v-if="showUsageRow"
            :ref="setRowRef('usage')"
            has-popup="menu"
            data-account="usage"
            :expanded="openSubmenu === 'usage'"
            @mouseenter="openSubmenuFor('usage')"
            @mouseleave="scheduleSubmenuClose"
            @focus="onParentRowFocus('usage')"
            @blur="scheduleSubmenuClose"
            @click="openSubmenuFor('usage', true)"
            @keydown="onParentRowKeydown($event, 'usage')"
          >
            <Icon name="histogram" size="sm" />
            <span class="user-menu-item-label">{{ t('settings.planUsage.title') }}</span>
            <Icon name="chevron-right" size="sm" />
          </MenuItem>
          <MenuItem v-if="showUpgrade" data-account="upgrade" @click="onUpgrade" @mouseenter="scheduleSubmenuClose">
            <Icon name="star-outline" size="sm" />
            <span class="user-menu-item-label">{{ t('sidebar.upgradeMembership') }}</span>
            <Icon name="external-link" size="sm" />
          </MenuItem>
          <MenuItem separator />
        </template>

        <MenuItem
          :ref="setRowRef('theme')"
          has-popup="menu"
          data-account="theme"
          :expanded="openSubmenu === 'theme'"
          @mouseenter="openSubmenuFor('theme')"
          @mouseleave="scheduleSubmenuClose"
          @focus="onParentRowFocus('theme')"
          @blur="scheduleSubmenuClose"
          @click="openSubmenuFor('theme', true)"
          @keydown="onParentRowKeydown($event, 'theme')"
        >
          <Icon :name="themeIcon" size="sm" />
          <span class="user-menu-item-label">{{ t('theme.colorSchemeLabel') }}</span>
          <span class="user-menu-row-value">{{ themeLabel }}</span>
          <Icon name="chevron-right" size="sm" />
        </MenuItem>
        <MenuItem
          :ref="setRowRef('language')"
          has-popup="menu"
          data-account="language"
          :expanded="openSubmenu === 'language'"
          @mouseenter="openSubmenuFor('language')"
          @mouseleave="scheduleSubmenuClose"
          @focus="onParentRowFocus('language')"
          @blur="scheduleSubmenuClose"
          @click="openSubmenuFor('language', true)"
          @keydown="onParentRowKeydown($event, 'language')"
        >
          <Icon name="translate" size="sm" />
          <span class="user-menu-item-label">{{ t('sidebar.language') }}</span>
          <span class="user-menu-row-value">{{ currentLanguageLabel }}</span>
          <Icon name="chevron-right" size="sm" />
        </MenuItem>
        <MenuItem data-account="settings" @click="onOpenSettings" @mouseenter="scheduleSubmenuClose">
          <Icon name="settings" size="sm" />
          <span class="user-menu-item-label">{{ t('settings.title') }}</span>
          <Kbd v-if="settingsShortcutKeys.length > 0" :keys="settingsShortcutKeys" />
        </MenuItem>
        <template v-if="signedIn && !rcMode">
          <MenuItem separator />
          <MenuItem
            class="user-menu-signout"
            danger
            data-account="signout"
            :disabled="isSwitchingWorkspace"
            @click="void onLogout()"
            @mouseenter="scheduleSubmenuClose"
          >
            <Icon name="log-out" size="sm" />
            {{ t('sidebar.signOut') }}
          </MenuItem>
        </template>
        <template v-else-if="!signedIn">
          <MenuItem separator />
          <MenuItem class="user-menu-login" data-account="signin" @click="onLogin" @mouseenter="scheduleSubmenuClose">
            <Icon name="log-in" size="sm" />
            <span class="user-menu-item-label user-menu-login-label">{{ t('sidebar.signIn') }}</span>
          </MenuItem>
        </template>
      </Menu>
    </Transition>
  </Teleport>

  <!-- Sibling teleport: stacks above the parent menu by DOM order at the same --z-dropdown tier. -->
  <Teleport to="body">
    <Transition name="ui-menu-pop">
      <Menu
        v-if="openSubmenu !== null"
        ref="submenuRef"
        class="ui-menu-floating user-submenu"
        data-testid="accountSubmenu"
        :aria-label="submenuLabel"
        :class="{ 'user-submenu--workspaces': openSubmenu === 'workspaces' }"
        :style="submenuStyle"
        :role="openSubmenu === 'usage' ? 'dialog' : 'menu'"
        tabindex="-1"
        @click.stop
        @mouseenter="cancelSubmenuClose"
        @mouseleave="scheduleSubmenuClose"
        @focusin="cancelSubmenuClose"
        @focusout="onSubmenuFocusOut"
        @keydown="onSubmenuKeydown"
      >
        <template v-if="openSubmenu === 'workspaces'">
          <MenuSearch
            ref="workspaceSearchRef"
            v-model="workspaceQuery"
            input-test-id="wsQuery"
            :placeholder="t('account.menuSearchWorkspaces')"
            @escape="closeSubmenu(true)"
          />
          <ScrollArea class="user-menu-ws-scroll">
            <div v-if="workspacesLoading && overflowWorkspaces.length === 0" class="user-menu-ws-panel-state">
              <Spinner size="sm" />
              <span>{{ t('account.loadingWorkspaces') }}</span>
            </div>
            <div v-else-if="workspacesError && overflowWorkspaces.length === 0" class="user-menu-ws-panel-state">
              <Icon name="warning" size="md" />
              <span>{{ t('account.loadWorkspacesFailed') }}</span>
              <Button
                variant="secondary"
                size="xs"
                data-account="wsRetry"
                :disabled="isSwitchingWorkspace"
                @click="void refreshWorkspaces()"
              >
                {{ t('account.retryWorkspaces') }}
              </Button>
            </div>
            <div v-else-if="filteredWorkspaces.length === 0" class="user-menu-ws-panel-state">
              <span>{{ t('account.noMatchingWorkspaces') }}</span>
              <Button variant="secondary" @click="clearWorkspaceSearch">
                {{ t('account.clearSearch') }}
              </Button>
            </div>
            <template v-else>
              <UserMenuWorkspaceItem
                v-for="ws in filteredWorkspaces"
                :key="ws.key"
                role="menuitemradio"
                data-account-option="workspace"
                :selected="ws.current"
                :workspace="ws"
                :subtitle="workspaceSubtitle(ws)"
                :tooltip="workspaceTooltip(ws)"
                :disabled="ws.disabled || (!ws.current && !ws.switchable) || isSwitchingWorkspace"
                :switching="switchingKey === ws.key"
                @select="void onSelectWorkspace($event)"
              />
            </template>
          </ScrollArea>
        </template>
        <template v-else-if="openSubmenu === 'usage'">
          <div class="user-menu-usage">
            <div v-if="usageLoading" class="user-menu-usage-state">
              <Spinner size="sm" />
            </div>
            <div v-else-if="usageResult?.kind !== 'ok'" class="user-menu-usage-state">
              <span class="user-menu-usage-error">{{ usageErrorMessage }}</span>
              <Button variant="secondary" size="xs" @click="void loadUsage()">{{ t('settings.planUsage.retry') }}</Button>
            </div>
            <span v-else-if="usageRows.length === 0" class="user-menu-usage-state user-menu-usage-empty">
              {{ t('settings.planUsage.empty') }}
            </span>
            <div v-for="row in usageRows" v-else :key="row.key" class="user-menu-usage-row">
              <span class="user-menu-usage-label">{{ formatQuotaLabel(row.key, t) }}</span>
              <span class="user-menu-usage-value">
                {{ t('settings.planUsage.usedPct', { pct: usagePercent(row.entry.usedRatio) }) }}
              </span>
              <span v-if="resetHint(row.entry.resetAt)" class="user-menu-usage-hint">{{ resetHint(row.entry.resetAt) }}</span>
            </div>
          </div>
        </template>
        <template v-else-if="openSubmenu === 'theme'">
          <MenuItem
            v-for="opt in themeOptions"
            :key="opt.value"
            role="menuitemradio"
            :selected="colorScheme === opt.value"
            data-account-option="theme"
            :data-value="opt.value"
            @click="chooseColorScheme(opt.value)"
          >
            <Icon :name="opt.icon" size="sm" />
            <span class="user-menu-item-label">{{ t(opt.labelKey) }}</span>
          </MenuItem>
        </template>
        <template v-else>
          <MenuItem
            v-for="opt in availableLocales"
            :key="opt.code"
            role="menuitemradio"
            :selected="locale === opt.code"
            data-account-option="language"
            :data-value="opt.code"
            @click="chooseLanguage(opt.code)"
          >
            <span class="user-menu-item-label">{{ opt.label }}</span>
          </MenuItem>
        </template>
      </Menu>
    </Transition>
  </Teleport>
</template>

<style scoped>
.user-menu-trigger {
  padding: 5px 8px;
  border: none;
  border-radius: 8px;
}
button.user-menu-trigger {
  gap: 8px;
  font-weight: 600;
}
.user-menu-trigger:hover,
.user-menu-trigger[aria-expanded='true'] {
  background: var(--sb-hover);
}
html.macos-desktop .user-menu-trigger {
  border-bottom-left-radius: var(--radius-window-chip);
}
html.macos-desktop.vibrancy .user-menu-trigger :deep(.ui-badge--neutral) {
  background: var(--color-selected);
}
.user-menu-trigger svg {
  flex: none;
}
.user-menu-trigger :deep(.ui-avatar) {
  width: 28px;
  height: 28px;
  font-size: 15px;
  font-weight: 600;
  background: var(--highlight);
  color: var(--accent);
}
.user-menu-trigger :deep(.ui-badge--neutral) {
  height: auto;
  padding: 1px 6px;
  font-size: 11px;
  background: var(--highlight);
  color: var(--accent);
  border-color: transparent;
}
html.macos-desktop.vibrancy .user-menu-trigger :deep(.ui-avatar) {
  background: var(--color-selected);
}
.user-menu-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.user-menu.ui-menu,
.user-submenu.ui-menu {
  --menu-item-padding-inline: 9px;
  --menu-item-padding-block: 5px;
  --radius-menu-item: 8px;
  --menu-pad: 4px;
  background: var(--bg);
  border: 1px solid var(--line);
  border-radius: 12px;
  box-sizing: border-box;
  max-width: min(260px, calc(100vw - 20px));
  max-height: calc(100dvh - 20px);
  font-size: var(--text-sm);
}
.user-menu.ui-menu { min-width: 0; }
:is(.user-menu, .user-submenu) :deep(.ui-menu-item:not(.user-menu-ws-refresh)) {
  flex: none;
  min-height: 32px;
  line-height: 16px;
  font-weight: 475;
}
:is(.user-menu, .user-submenu) :deep(.ui-menu-item svg) { color: inherit; }
:is(.user-menu, .user-submenu) :deep(.ui-menu-sep) { flex: none; }
.user-menu :deep(.user-menu-row-value + svg) { color: var(--muted); }
.user-menu .user-menu-login { color: var(--accent); }
@media (max-width: 640px), (pointer: coarse) {
  :is(.user-menu, .user-submenu) :deep(.ui-menu-item:not(.user-menu-ws-refresh)),
  button.user-menu-trigger { min-height: 44px; }
  .user-menu .user-menu-ws-refresh { width: 38px; min-height: 38px; }
}
.user-menu {
  --menu-pop-shift: 2px;
  width: min(232px, calc(100vw - 20px));
  max-height: calc(100vh - 16px);
  overflow-y: auto;
  overflow-x: hidden;
  overscroll-behavior: contain;
  user-select: none;
}
.user-submenu {
  --menu-pop-shift: 2px;
  z-index: calc(var(--z-dropdown) + 1);
  width: max-content;
  min-width: min(168px, calc(100vw - 20px));
  max-height: calc(100vh - 16px);
  overflow-y: auto;
  overflow-x: hidden;
  overscroll-behavior: contain;
  user-select: none;
}
.user-submenu--workspaces {
  width: 220px;
  overflow: hidden;
}
.user-menu-ws-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
}
.user-menu-section-title {
  padding: 6px 9px 3px;
  overflow-wrap: anywhere;
  font-size: var(--text-xs);
  font-weight: 400;
  line-height: 1.55;
  color: var(--muted);
}
.user-menu-ws-refresh {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  width: 24px;
  min-height: 24px;
  padding: 3px;
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--muted);
  cursor: pointer;
}
.user-menu-ws-refresh:hover:not(:disabled) {
  background: var(--dim);
  color: var(--fg);
}
.user-menu-ws-refresh:disabled {
  opacity: 0.5;
  cursor: default;
}
.user-menu-ws-refresh :deep(svg) {
  width: 14px;
  height: 14px;
}
.user-menu-ws-loading {
  display: flex;
  gap: 4px;
  padding: 6px 9px;
}
.user-menu-ws-loading i {
  width: 5px;
  height: 5px;
  border-radius: 50%;
  background: var(--muted);
  opacity: 0.4;
  animation: navdot 1s infinite;
}
@keyframes navdot {
  50% { opacity: 1; transform: translateY(-2px); }
}
@media (prefers-reduced-motion: reduce) {
  .user-menu-ws-loading i { animation: none; }
}
.user-menu-ws-loading i:nth-child(2) {
  animation-delay: 0.15s;
}
.user-menu-ws-loading i:nth-child(3) {
  animation-delay: 0.3s;
}
.user-menu :deep(.ui-menu-item[aria-checked='true']:not(:disabled)),
.user-submenu :deep(.ui-menu-item[aria-checked='true']:not(:disabled)) {
  color: var(--accent);
  background: var(--highlight);
}
.user-menu :deep(.ui-menu-item[aria-checked='true']:not(:disabled) .ui-menu-item__check),
.user-submenu :deep(.ui-menu-item[aria-checked='true']:not(:disabled) .ui-menu-item__check),
.user-menu :deep(.ui-menu-item[aria-checked='true']:not(:disabled):hover .ui-menu-item__check),
.user-submenu :deep(.ui-menu-item[aria-checked='true']:not(:disabled):hover .ui-menu-item__check) {
  color: var(--accent);
}
.user-menu :deep(.ui-menu-item.user-menu-signout:hover:not(:disabled):not(.is-active):not(.is-danger)),
.user-menu :deep(.ui-menu-item.user-menu-signout:hover:not(:disabled):not(.is-active):not(.is-danger) svg) {
  color: var(--red);
}
.user-submenu :deep(.ui-menu-search) {
  height: 30px;
  gap: 6px;
  padding: 0 8px;
  margin-bottom: 4px;
  border: 1px solid var(--line);
  border-radius: 8px;
  background: var(--side);
  color: var(--muted);
}
.user-submenu :deep(.ui-menu-search:focus-within) {
  border-color: var(--accent);
}
.user-submenu :deep(.ui-menu-search svg) {
  width: 14px;
  height: 14px;
  color: var(--muted);
}
.user-submenu :deep(.ui-menu-search__input) {
  font-size: 13px;
}
.user-menu-ws-inline-state {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  padding: 6px var(--menu-item-padding-inline);
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}
.user-menu-ws-inline-state--error {
  justify-content: space-between;
}
.user-menu-ws-scroll {
  max-height: min(220px, 40dvh);
}
.user-menu-ws-panel-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: var(--space-2-5);
  padding: var(--space-6) var(--space-3);
  text-align: center;
  font-size: var(--text-xs);
  line-height: 18px;
  color: var(--color-text-muted);
}
.user-menu-usage {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 190px;
  padding: 6px 9px;
}
.user-menu-usage-state {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: var(--space-2);
  padding: var(--space-1) 0;
  color: var(--color-text-muted);
  font-size: var(--text-sm);
}
.user-menu-usage-error {
  flex: 1;
  min-width: 0;
}
.user-menu-usage-empty {
  color: var(--color-text-faint);
}
.user-menu-usage-row {
  display: grid;
  grid-template-columns: auto 1fr;
  column-gap: var(--space-3);
  row-gap: var(--space-05);
}
.user-menu-usage-label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--text-sm);
  line-height: var(--leading-tight);
  color: var(--color-text);
}
.user-menu-usage-hint {
  grid-column: 1 / -1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--text-xs);
  line-height: var(--leading-tight);
  color: var(--color-text-muted);
}
.user-menu-usage-value {
  justify-self: end;
  font-size: var(--text-sm);
  line-height: var(--leading-tight);
  font-weight: var(--weight-medium);
  color: var(--color-text);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.user-menu-item-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.user-menu-login-label {
  color: var(--color-accent);
}

.user-menu-row-value {
  flex: none;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--text-xs);
  color: var(--color-text-muted);
}
</style>

<style scoped src="@moonshot-ai/app-components/sidebar-row-button.css"></style>
