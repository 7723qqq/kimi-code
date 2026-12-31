<script setup lang="ts">
import { computed, inject, nextTick, onUnmounted, provide, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { Markdown } from '@moonshot-ai/app-markdown';
import type { FileData, FilePreviewRequest } from '@moonshot-ai/app-core/client/types';
import { copyTextToClipboard, fileTypeIcon, isFindKeyEvent, pathDirname, resolveRelativePath } from '@moonshot-ai/app-core/lib';
import { MAX_HIGHLIGHT_CHARS, FILE_PREVIEW_MAX_BYTES } from '@moonshot-ai/app-core/client';
import { OpenFileLinkKey, OpenMarkdownImageKey, ResolveImageKey } from '@moonshot-ai/app-core/contracts';
import { OpenInServiceKey, OpenWithDefaultAppKey } from '@moonshot-ai/app-client/contracts';
import { useWarningsStore, workspacesStore } from '@moonshot-ai/app-client/stores';
import { isOfficeDocumentPath } from '@moonshot-ai/app-core/preview';
import { Button, Icon, IconButton, isImeKeyEvent, Menu, MenuItem, PanelHeader, SegmentedControl, Spinner } from '@moonshot-ai/app-ui';
import { stripLeadingSlash } from './lib/displayPath';
import { fileSearch } from './lib/fileSearch';
import HighlightedCode from './HighlightedCode.vue';
import HtmlOpenActions from './HtmlOpenActions.vue';
import OpenInMenu from './chat/OpenInMenu.vue';
import FileTreePositionMenu from './FileTreePositionMenu.vue';
import type { FileTreePosition } from './composables/useFileTreePosition';

const { t } = useI18n();

const parentResolveImage = inject(ResolveImageKey, async (src: string) => src);
const markdownBaseDir = computed(() => pathDirname(props.file?.path ?? ''));
function resolveImageSrc(src: string): string {
  if (/^(https?:|data:|blob:)/i.test(src)) return src;
  if (src.startsWith('/') || /^[a-zA-Z]:[\\/]/.test(src) || src.startsWith('\\\\')) return src;
  const base = markdownBaseDir.value;
  if (!base) return src;
  return resolveRelativePath(src, base);
}
async function resolveMarkdownImage(src: string): Promise<string> {
  const resolved = resolveImageSrc(src);
  if (parentResolveImage) return parentResolveImage(resolved);
  return resolved;
}
provide(ResolveImageKey, resolveMarkdownImage);
const parentOpenImage = inject(OpenMarkdownImageKey);
provide(
  OpenMarkdownImageKey,
  parentOpenImage &&
    ((payload) => parentOpenImage({ ...payload, path: payload.path === undefined ? undefined : resolveImageSrc(payload.path) })),
);
provide(OpenFileLinkKey, undefined);

function resolveMarkdownLinkDir(href: string): string {
  if (href === '~' || href.startsWith('~/') || href.startsWith('/') || /^[a-zA-Z]:[\\/]/.test(href) || href.startsWith('\\\\')) {
    return href;
  }
  return resolveRelativePath(href, markdownBaseDir.value);
}

function resolveMarkdownFileTarget(target: { path: string; line?: number }): FilePreviewRequest {
  const path = resolveMarkdownLinkDir(target.path);
  return path === target.path ? target : { ...target, path };
}

const props = defineProps<{
  file: FileData | null;
  loading: boolean;
  error?: string | null;
  line?: number;
  downloadUrl?: string | null;
  mediaUrl?: string | null;
  displayPath?: string;
  closable?: boolean;
  externalActions?: boolean;
  assumed?: boolean;
  stale?: boolean;
  refreshing?: boolean;
  treeAvailable?: boolean;
  treeOpen?: boolean;
  treePosition?: FileTreePosition;
  openFile?: (target: FilePreviewRequest) => void;
}>();

const emit = defineEmits<{
  close: [];
  openExternal: [];
  reveal: [];
  refresh: [];
  toggleTree: [];
}>();

function handleMarkdownOpenFile(target: { path: string; line?: number }): void {
  props.openFile?.(resolveMarkdownFileTarget(target));
}

type ContentKind = 'markdown' | 'json' | 'html' | 'pdf' | 'csv' | 'image' | 'text' | 'binary';

const contentKind = computed<ContentKind>(() => {
  const f = props.file;
  if (!f) return 'binary';
  const mime = f.mime ?? '';
  const lang = f.languageId ?? '';
  const lowerPath = f.path.toLowerCase();

  if (mime === 'text/markdown' || lang === 'markdown' || lang === 'md' || lowerPath.endsWith('.mdx')) return 'markdown';
  if (mime === 'application/json' || lang === 'json') return 'json';
  if (mime === 'text/html' || lang === 'html' || lowerPath.endsWith('.html') || lowerPath.endsWith('.htm')) return 'html';
  if (mime === 'application/pdf' || lowerPath.endsWith('.pdf')) return 'pdf';
  if (mime === 'text/csv' || lang === 'csv' || lowerPath.endsWith('.csv')) return 'csv';
  if (mime.startsWith('image/')) return 'image';
  if (f.isBinary) return 'binary';
  if (mime.startsWith('text/') || lang !== '') return 'text';
  return 'binary';
});

function decodeBase64Utf8(b64: string): string {
  const binary = atob(b64);
  const bytes = Uint8Array.from(binary, (ch) => ch.charCodeAt(0));
  return new TextDecoder().decode(bytes);
}

const decodedContent = computed<string>(() => {
  const f = props.file;
  if (!f) return '';
  if (f.encoding === 'base64') {
    try {
      return decodeBase64Utf8(f.content);
    } catch {
      return f.content;
    }
  }
  return f.content;
});

const prettyJson = computed<string>(() => {
  if (contentKind.value !== 'json' || !props.file) return '';
  try {
    return JSON.stringify(JSON.parse(decodedContent.value), null, 2);
  } catch {
    return decodedContent.value;
  }
});

const sourceText = computed<string>(() => {
  if (!props.file) return '';
  if (contentKind.value === 'image' || contentKind.value === 'pdf') {
    return binarySourceText.value ?? binaryMetadataLines.value.join('\n');
  }
  return contentKind.value === 'json' ? prettyJson.value : decodedContent.value;
});

const jsonReformatted = computed<boolean>(
  () => contentKind.value === 'json' && prettyJson.value !== decodedContent.value,
);

const lines = computed(() => sourceText.value.split('\n'));
const MAX_STATIC_ROWS = 1000;
const virtualizeCode = computed(() =>
  sourceText.value.length > MAX_HIGHLIGHT_CHARS || lines.value.length > MAX_STATIC_ROWS,
);
const highlightPath = computed(() =>
  !virtualizeCode.value && !showsBinaryMetadata.value ? props.file?.path : undefined,
);

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

const copiedPath = ref(false);
let copiedPathTimer: ReturnType<typeof setTimeout> | null = null;

function copyPath(): void {
  const path = openTargetPath.value;
  if (!path) return;
  void copyTextToClipboard(path).then((ok) => {
    if (!ok) return;
    copiedPath.value = true;
    if (copiedPathTimer !== null) clearTimeout(copiedPathTimer);
    copiedPathTimer = setTimeout(() => {
      copiedPathTimer = null;
      copiedPath.value = false;
    }, 1400);
  });
}

type ViewMode = 'preview' | 'source';

const viewMode = ref<ViewMode>('preview');
const imageFit = ref<'fit' | 'actual'>('fit');
const codeWrap = ref(false);

const supportsViewToggle = computed(
  () =>
    contentKind.value === 'markdown' ||
    contentKind.value === 'html' ||
    contentKind.value === 'csv' ||
    contentKind.value === 'image' ||
    contentKind.value === 'pdf',
);

const showingSource = computed(() => {
  const kind = contentKind.value;
  if (kind === 'text' || kind === 'json') return true;
  return supportsViewToggle.value && viewMode.value === 'source';
});

function setViewMode(v: string): void {
  viewMode.value = v as ViewMode;
}
function setImageFit(v: string): void {
  imageFit.value = v as 'fit' | 'actual';
}

watch(contentKind, () => {
  viewMode.value = 'preview';
  imageFit.value = 'fit';
  codeWrap.value = false;
});

const imageSrc = computed<string | null>(() => {
  const f = props.file;
  if (!f || contentKind.value !== 'image') return null;
  if (props.mediaUrl) return props.mediaUrl;
  if (f.encoding === 'base64' && f.content !== '') return `data:${f.mime};base64,${f.content}`;
  if (f.mime === 'image/svg+xml' && f.encoding !== 'base64') {
    return `data:${f.mime};charset=utf-8,${encodeURIComponent(f.content)}`;
  }
  return null;
});

const imageFailed = ref(false);
watch(imageSrc, () => {
  imageFailed.value = false;
});
const imageVisible = computed(() => imageSrc.value !== null && !imageFailed.value);

const PDF_VIEWER_PARAMS = '#toolbar=0&navpanes=0';
let pdfObjectUrl: string | null = null;

function revokePdfObjectUrl(): void {
  if (pdfObjectUrl !== null) {
    URL.revokeObjectURL(pdfObjectUrl);
    pdfObjectUrl = null;
  }
}

function base64ToBlob(b64: string, mime: string): Blob | null {
  try {
    const binary = atob(b64);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    return new Blob([bytes], { type: mime });
  } catch {
    return null;
  }
}

const pdfSrc = ref<string | null>(null);

watch(
  () => [props.file, contentKind.value, props.mediaUrl, props.downloadUrl] as const,
  ([f, kind, mediaUrl, downloadUrl]) => {
    revokePdfObjectUrl();
    if (!f || kind !== 'pdf') {
      pdfSrc.value = null;
      return;
    }
    const appendParams = (url: string): string => (url.includes('#') ? url : `${url}${PDF_VIEWER_PARAMS}`);
    if (mediaUrl) {
      pdfSrc.value = appendParams(mediaUrl);
      return;
    }
    if (f.encoding === 'base64' && f.content !== '') {
      const blob = base64ToBlob(f.content, 'application/pdf');
      if (blob) {
        pdfObjectUrl = URL.createObjectURL(blob);
        pdfSrc.value = appendParams(pdfObjectUrl);
        return;
      }
      pdfSrc.value = f.content.length <= 1_500_000 ? `data:application/pdf;base64,${f.content}${PDF_VIEWER_PARAMS}` : (downloadUrl ? appendParams(downloadUrl) : null);
      return;
    }
    pdfSrc.value = downloadUrl ? appendParams(downloadUrl) : null;
  },
  { immediate: true },
);

const htmlSrcdoc = computed<string>(() => {
  if (!props.file) return '';
  return [
    '<!doctype html>',
    '<meta charset="utf-8">',
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; img-src data: blob:; style-src \'unsafe-inline\'; font-src data:;">',
    decodedContent.value,
  ].join('');
});

const CSV_MAX_ROWS = 200;

function parseCsvDocument(text: string, maxRows: number): { rows: string[][]; totalRows: number; truncated: boolean } {
  const rows: string[][] = [];
  let row: string[] = [];
  let cell = '';
  let quoted = false;
  let totalRows = 0;

  const pushRow = () => {
    totalRows += 1;
    if (rows.length < maxRows) rows.push(row);
    row = [];
  };

  for (let i = 0; i < text.length; i++) {
    const ch = text[i]!;
    if (quoted) {
      if (ch === '"' && text[i + 1] === '"') {
        cell += '"';
        i += 1;
      } else if (ch === '"') {
        quoted = false;
      } else {
        cell += ch;
      }
      continue;
    }
    if (ch === '"' && cell.length === 0) {
      quoted = true;
    } else if (ch === ',') {
      row.push(cell);
      cell = '';
    } else if (ch === '\r' || ch === '\n') {
      if (ch === '\r' && text[i + 1] === '\n') i += 1;
      row.push(cell);
      cell = '';
      pushRow();
    } else {
      cell += ch;
    }
  }
  if (cell.length > 0 || row.length > 0) {
    row.push(cell);
    pushRow();
  }
  return { rows, totalRows, truncated: totalRows > maxRows };
}

const csvParsed = computed(() =>
  contentKind.value === 'csv'
    ? parseCsvDocument(decodedContent.value, CSV_MAX_ROWS)
    : { rows: [] as string[][], totalRows: 0, truncated: false },
);
const csvRows = computed<string[][]>(() => csvParsed.value.rows);

const fileTitle = computed(() => stripLeadingSlash(props.displayPath || props.file?.path || ''));

const openTargetPath = computed(() => props.displayPath || props.file?.path || '');

const binarySourceText = computed<string | null>(() => {
  const f = props.file;
  if (!f || f.encoding === 'base64') return null;
  return decodedContent.value === '' ? null : decodedContent.value;
});

const binaryMetadataLines = computed<string[]>(() => {
  const f = props.file;
  if (!f) return [];
  return [
    `${t('filePreview.metaPath')}: ${openTargetPath.value}`,
    `${t('filePreview.metaMime')}: ${f.mime ?? '—'}`,
    `${t('filePreview.metaSize')}: ${formatSize(f.size)}`,
    `${t('filePreview.metaEncoding')}: ${f.encoding ?? '—'}`,
  ];
});

const showsBinaryMetadata = computed(
  () => (contentKind.value === 'image' || contentKind.value === 'pdf') && binarySourceText.value === null,
);

const codeRef = ref<InstanceType<typeof HighlightedCode> | null>(null);
const searchInput = ref<HTMLInputElement>();
const lineInput = ref<HTMLInputElement>();
const query = ref('');
const search = computed(() => fileSearch(lines.value, query.value));
const matchIndex = ref<number>();
const match = computed(() => matchIndex.value === undefined ? undefined : search.value.matchAt(matchIndex.value));
const targetLine = ref<number>();
const navigationId = ref(0);
const invalidLine = ref(false);
const status = computed(() => {
  const total = lines.value.length;
  const line = targetLine.value;
  if (invalidLine.value) return t('filePreview.invalidLine', { total });
  if (matchIndex.value !== undefined) {
    if (!match.value) return t('filePreview.noMatches');
    return t('filePreview.matchStatus', { current: matchIndex.value + 1, count: search.value.total, line });
  }
  return line ? t('filePreview.lineStatus', { line, total }) : t('filePreview.lineCount', { total });
});

function lineClass(lineNo: number): Record<string, boolean> {
  return { target: (showingSource.value ? targetLine.value : props.line) === lineNo };
}

function resetSearch(): void {
  if (matchIndex.value !== undefined) targetLine.value = undefined;
  matchIndex.value = undefined;
  invalidLine.value = false;
}

watch(query, resetSearch, { flush: 'sync' });
watch([() => props.file?.path, () => props.file?.content, () => props.line], () => {
  query.value = '';
  resetSearch();
  targetLine.value = props.line;
  navigationId.value++;
  if (lineInput.value) lineInput.value.value = '';
  if (props.line && supportsViewToggle.value) viewMode.value = 'source';
}, { immediate: true });

function find(direction: 1 | -1): void {
  if (!query.value) {
    searchInput.value?.focus();
    return;
  }
  const total = search.value.total;
  const from = matchIndex.value ?? (direction === 1 ? -1 : 0);
  matchIndex.value = total ? (from + direction + total) % total : -1;
  invalidLine.value = false;
  targetLine.value = match.value?.line;
  navigationId.value++;
}

function jump(): void {
  const line = lineInput.value?.valueAsNumber;
  if (line === undefined || !Number.isInteger(line) || line < 1 || line > lines.value.length) {
    invalidLine.value = true;
    lineInput.value?.focus();
    return;
  }
  resetSearch();
  targetLine.value = line;
  navigationId.value++;
}

function onKeydown(event: KeyboardEvent): void {
  if (!searchInput.value || isImeKeyEvent(event)) return;
  if (isFindKeyEvent(event)) {
    event.preventDefault();
    event.stopPropagation();
    searchInput.value.focus();
    searchInput.value.select();
  } else if (event.key === 'Enter' && (event.target === searchInput.value || event.target === lineInput.value)) {
    event.preventDefault();
    event.stopPropagation();
    if (event.target === lineInput.value) jump();
    else find(event.shiftKey ? -1 : 1);
  }
}

const openInService = inject(OpenInServiceKey);
const localFiles = computed(() => workspacesStore().isLocalWorkspace);
const hostActions = computed(() => Boolean(props.externalActions) && localFiles.value);
const openWithDefaultApp = inject(OpenWithDefaultAppKey);
const warningsStore = useWarningsStore();
const canOpenInDefaultApp = computed(
  () => openWithDefaultApp !== undefined && isOfficeDocumentPath(openTargetPath.value),
);

const unsupportedFileIsImage = computed(() => fileTypeIcon(openTargetPath.value) === 'ft-image');

async function openInDefaultApp(): Promise<void> {
  if (!canOpenInDefaultApp.value || openWithDefaultApp === undefined) return;
  try {
    const ok = await openWithDefaultApp(openTargetPath.value);
    if (!ok) warningsStore.pushWarning({ severity: 'error', title: t('filePreview.openFailed') });
  } catch {
    warningsStore.pushWarning({ severity: 'error', title: t('filePreview.openFailed') });
  }
}

const menuOpen = ref(false);
const menuTriggerRef = ref<InstanceType<typeof IconButton> | null>(null);
const menuRef = ref<InstanceType<typeof Menu> | null>(null);
const menuStyle = ref<Record<string, string>>({});
const downloadRef = ref<HTMLAnchorElement | null>(null);

const hasMenuItems = computed(
  () =>
    hostActions.value ||
    (props.file != null && !props.file.isBinary && contentKind.value !== 'image') ||
    Boolean(props.downloadUrl),
);

function onMenuDocClick(e: MouseEvent): void {
  const target = e.target as Node;
  if (menuRef.value?.el?.contains(target)) return;
  if ((menuTriggerRef.value?.$el as HTMLElement | undefined)?.contains(target)) return;
  closeMenu();
}

function onMenuScrollResize(): void {
  closeMenu();
}

function onMenuDocKeydown(e: KeyboardEvent): void {
  if (e.key !== 'Escape') return;
  e.stopPropagation();
  closeMenu();
}

async function openMenu(): Promise<void> {
  if (menuOpen.value) {
    closeMenu();
    return;
  }
  menuOpen.value = true;
  document.addEventListener('mousedown', onMenuDocClick);
  window.addEventListener('keydown', onMenuDocKeydown, true);
  window.addEventListener('resize', onMenuScrollResize);
  window.addEventListener('blur', closeMenu);
  await nextTick();
  const btn = (menuTriggerRef.value?.$el as HTMLElement | undefined) ?? null;
  const menu = menuRef.value?.el;
  if (!btn || !menu) return;
  const r = btn.getBoundingClientRect();
  const gap = 4;
  const margin = 8;
  const menuW = menu.offsetWidth;
  const menuH = menu.offsetHeight;
  let top = r.bottom + gap;
  if (top + menuH > window.innerHeight - margin) {
    top = Math.max(margin, r.top - menuH - gap);
  }
  let left = r.right - menuW;
  if (left < margin) left = margin;
  menuStyle.value = {
    top: `${Math.round(top)}px`,
    left: `${Math.round(left)}px`,
  };
}

function closeMenu(): void {
  menuOpen.value = false;
  document.removeEventListener('mousedown', onMenuDocClick);
  window.removeEventListener('keydown', onMenuDocKeydown, true);
  window.removeEventListener('resize', onMenuScrollResize);
  window.removeEventListener('blur', closeMenu);
}

onUnmounted(() => {
  revokePdfObjectUrl();
  if (copiedPathTimer !== null) clearTimeout(copiedPathTimer);
  copiedPathTimer = null;
  document.removeEventListener('mousedown', onMenuDocClick);
  window.removeEventListener('keydown', onMenuDocKeydown, true);
  window.removeEventListener('resize', onMenuScrollResize);
  window.removeEventListener('blur', closeMenu);
});

function menuOpenExternal(): void {
  closeMenu();
  emit('openExternal');
}

function menuCopyContent(): void {
  closeMenu();
  if (!props.file) return;
  void copyTextToClipboard(sourceText.value);
}

function menuDownload(): void {
  closeMenu();
  downloadRef.value?.click();
}
</script>

<template>
  <div class="file-preview panel-file-head" data-testid="filePreviewHost" :class="{ 'fp-refreshing': refreshing }">
    <PanelHeader v-if="file || loading || error" :title="fileTitle" :title-tooltip="openTargetPath" :closable="false">
        <IconButton
          v-if="treeAvailable"
          class="fp-tree-toggle tree-toggle-head"
          size="sm"
          :pressed="treeOpen"
          :label="treeOpen ? t('fileTree.treeHide') : t('fileTree.treeShow')"
          :tooltip="treeOpen ? t('fileTree.treeHide') : t('fileTree.treeShow')"
          @click="emit('toggleTree')"
        >
          <Icon name="folder-tree" size="md" />
        </IconButton>
        <div class="panel-file-head-actions">
          <Button
            variant="secondary"
            size="xs"
            :style="{ visibility: stale ? 'visible' : 'hidden' }"
            :aria-label="t('filePreview.refresh')"
            :disabled="!stale || refreshing"
            @click="emit('refresh')"
          >
            <Icon name="refresh" size="sm" />
            {{ t('filePreview.refresh') }}
          </Button>
          <SegmentedControl
            v-if="supportsViewToggle"
            :model-value="viewMode"
            size="xs"
            :options="[
              { value: 'preview', label: t('filePreview.preview') },
              { value: 'source', label: t('filePreview.source') },
            ]"
            @update:model-value="setViewMode"
          />
          <HtmlOpenActions v-if="contentKind === 'html'" :path="openTargetPath" />
          <SegmentedControl
            v-if="contentKind === 'image' && viewMode === 'preview'"
            :model-value="imageFit"
            size="xs"
            :options="[
              { value: 'fit', label: t('filePreview.fit') },
              { value: 'actual', label: t('filePreview.actual') },
            ]"
            @update:model-value="setImageFit"
          />
          <IconButton
            v-if="showingSource"
            size="sm"
            :label="codeWrap ? t('conversation.unwrapCode') : t('conversation.wrapCode')"
            :tooltip="codeWrap ? t('conversation.unwrapCode') : t('conversation.wrapCode')"
            :aria-pressed="codeWrap"
            @click="codeWrap = !codeWrap"
          >
            <Icon :name="codeWrap ? 'text-wrap-disabled' : 'text-wrap'" size="md" />
          </IconButton>
          <OpenInMenu v-if="openInService && localFiles" :file-path="openTargetPath" />
          <template v-else>
            <IconButton size="sm" :class="{ copied: copiedPath }" :label="copiedPath ? t('filePreview.copied') : t('filePreview.copyPath')" :tooltip="copiedPath ? t('filePreview.copied') : t('filePreview.copyPath')" @click="copyPath">
              <Icon v-if="!copiedPath" name="link" size="md" />
              <Icon v-else class="fp-check" name="check" size="md" />
            </IconButton>
            <IconButton v-if="hostActions" size="sm" :label="t('filePreview.reveal')" :tooltip="t('filePreview.reveal')" @click="emit('reveal')">
              <Icon name="folder" size="md" />
            </IconButton>
            <IconButton
              v-if="hasMenuItems"
              ref="menuTriggerRef"
              size="sm"
              :label="t('filePreview.moreActions')"
              :tooltip="t('filePreview.moreActions')"
              :aria-expanded="menuOpen"
              aria-haspopup="menu"
              @click="openMenu"
            >
              <Icon name="dots-horizontal" size="md" />
            </IconButton>
            <Menu
              v-if="menuOpen"
              ref="menuRef"
              class="ui-menu-floating fp-menu"
              :style="menuStyle"
              @click.stop
            >
              <MenuItem v-if="hostActions" @click="menuOpenExternal">
                <Icon name="external-link" size="sm" />
                {{ t('filePreview.openInEditor') }}
              </MenuItem>
              <MenuItem v-if="file && !file.isBinary && contentKind !== 'image'" @click="menuCopyContent">
                <Icon name="copy" size="sm" />
                {{ t('filePreview.copy') }}
              </MenuItem>
              <MenuItem v-if="downloadUrl" @click="menuDownload">
                <Icon name="download" size="sm" />
                {{ t('filePreview.download') }}
              </MenuItem>
            </Menu>
          </template>
          <FileTreePositionMenu v-if="treeAvailable" class="fp-tree-settings" />
        </div>
      </PanelHeader>
      <a ref="downloadRef" :href="downloadUrl ?? undefined" target="_blank" rel="noreferrer" download hidden />
      <div v-if="assumed && file" class="fp-assumed" :title="openTargetPath">{{ t('filePreview.assumedResolution', { path: openTargetPath }) }}</div>
      <div v-if="file?.truncated" class="fp-truncated">
        {{ t('filePreview.truncatedNotice', { shown: formatSize(FILE_PREVIEW_MAX_BYTES), total: formatSize(file.size) }) }}
      </div>

      <div class="fp-content" @keydown="onKeydown">
        <div v-if="error && !loading" class="fp-empty fp-error" data-panel-content>
          <span>{{ error }}</span>
          <Button v-if="canOpenInDefaultApp" variant="secondary" @click="openInDefaultApp">
            <Icon name="external-link" size="sm" />
            {{ t('conversation.openInDefaultApp') }}
          </Button>
          <Button v-if="closable" variant="secondary" @click="emit('close')">
            {{ t('filePreview.close') }}
          </Button>
        </div>

        <div v-else-if="!file && !loading" class="fp-empty" data-panel-content>
          <slot name="empty">{{ t('filePreview.empty') }}</slot>
        </div>

        <div v-else-if="loading" class="fp-loading" data-panel-content>
          <Spinner size="sm" aria-hidden="true" />
          <span>{{ t('filePreview.loading') }}</span>
        </div>

        <template v-else-if="file">
        <template v-if="showingSource">
          <div class="fp-tools" role="search" :aria-label="t('filePreview.content')">
            <div class="fp-search">
              <input
                ref="searchInput"
                v-model="query"
                type="search"
                data-testid="match"
                :aria-label="t('filePreview.findText')"
                :placeholder="t('filePreview.findText')"
                spellcheck="false"
              />
              <IconButton size="sm" :label="t('filePreview.previousMatch')" :tooltip="t('filePreview.previousMatch')" @click="find(-1)">
                <Icon name="chevron-up" size="sm" />
              </IconButton>
              <IconButton size="sm" :label="t('filePreview.nextMatch')" :tooltip="t('filePreview.nextMatch')" @click="find(1)">
                <Icon name="chevron-down" size="sm" />
              </IconButton>
            </div>
            <div class="fp-jump">
              <input
                ref="lineInput"
                type="number"
                min="1"
                :max="lines.length"
                data-testid="target"
                :aria-label="t('filePreview.goToLine')"
                :placeholder="t('filePreview.goToLine')"
                :aria-invalid="invalidLine || undefined"
                @input="invalidLine = false"
              />
              <Button variant="secondary" size="xs" data-testid="goLine" @click="jump">{{ t('filePreview.jump') }}</Button>
            </div>
          </div>
          <div
            :key="file.path"
            class="fp-body fp-code"
            data-testid="viewer"
            data-panel-content
            role="region"
            tabindex="0"
            :aria-label="t('filePreview.content')"
            :data-quote-display-lines="jsonReformatted || showsBinaryMetadata || undefined"
            @copy.self="codeRef?.onCopy($event)"
          >
            <HighlightedCode
              ref="codeRef"
              :code="lines"
              :path="highlightPath"
              line-numbers
              :framed="false"
              :line-class="lineClass"
              :wrap="codeWrap"
              :virtualize="virtualizeCode"
              :target-line="targetLine"
              :navigation-id="navigationId"
              :match="match"
            />
          </div>
          <p v-if="showsBinaryMetadata" class="fp-note">{{ t('filePreview.binarySourceNote') }}</p>
          <div class="fp-status" :class="{ invalid: invalidLine }">
            <span role="status" data-testid="stats">{{ status }}</span>
            <span v-if="codeRef?.windowInfo && !invalidLine" class="fp-window">
              {{ t('filePreview.windowStatus', codeRef.windowInfo) }}
            </span>
          </div>
        </template>

        <!-- Fenced code in rendered Markdown has block-relative line numbers. -->
        <div v-else-if="contentKind === 'markdown'" class="fp-body fp-markdown" data-testid="viewer" data-panel-content data-quote-display-lines>
          <Markdown
            :key="file.path"
            :text="decodedContent"
            :open-file="props.openFile ? handleMarkdownOpenFile : undefined"
            :resolve-mention-path="resolveMarkdownLinkDir"
          />
        </div>

        <div v-else-if="contentKind === 'html'" class="fp-body" data-testid="viewer" data-panel-content>
          <iframe class="fp-html-frame" sandbox="" :srcdoc="htmlSrcdoc" :title="file.path"></iframe>
        </div>

        <div v-else-if="contentKind === 'pdf'" class="fp-body" data-testid="viewer" :class="{ 'fp-pdf-wrap': viewMode === 'preview' }" data-panel-content>
          <iframe v-if="pdfSrc" class="fp-pdf-frame" :src="pdfSrc" :title="file.path"></iframe>
          <div v-else class="fp-binary-card">
            <span class="fp-binary-label">{{ t('filePreview.pdfNoPreview') }}</span>
          </div>
        </div>

        <div v-else-if="contentKind === 'csv'" class="fp-body" data-testid="viewer" :class="{ 'fp-table-wrap': viewMode === 'preview' }" data-panel-content>
          <div v-if="csvParsed.truncated" class="fp-truncated">
            {{ t('filePreview.csvTruncatedNotice', { shown: CSV_MAX_ROWS, total: csvParsed.totalRows }) }}
          </div>
          <table class="fp-table">
            <tbody>
              <tr v-for="(row, ri) in csvRows" :key="ri" :class="lineClass(ri + 1)" :data-line="ri + 1">
                <th>{{ ri + 1 }}</th>
                <td v-for="(cell, ci) in row" :key="ci">{{ cell }}</td>
              </tr>
            </tbody>
          </table>
        </div>

        <div v-else-if="contentKind === 'image'" class="fp-body" data-testid="viewer" :class="{ 'fp-image-wrap': viewMode === 'preview', 'fp-image-backdrop': imageVisible }" data-panel-content>
          <img
            v-if="imageSrc && !imageFailed"
            :src="imageSrc"
            :alt="file.path"
            class="fp-image"
            :class="{ actual: imageFit === 'actual' }"
            @error="imageFailed = true"
          />
          <div v-else class="fp-binary-card">
            <span class="fp-binary-icon">
              <Icon name="image-off" size="lg" />
            </span>
            <span class="fp-binary-label">{{ t('filePreview.unsupportedFormat') }}</span>
          </div>
        </div>

        <!-- Body: Binary / unknown -->
        <div v-else class="fp-body fp-binary-wrap" data-testid="viewer" data-panel-content>
          <div class="fp-binary-card">
            <span class="fp-binary-icon">
              <Icon :name="unsupportedFileIsImage ? 'image-off' : 'file-off'" size="lg" />
            </span>
            <span class="fp-binary-label">{{ t('filePreview.unsupportedFormat') }}</span>
            <Button v-if="canOpenInDefaultApp" variant="secondary" @click="openInDefaultApp">
              <Icon name="external-link" size="sm" />
              {{ t('conversation.openInDefaultApp') }}
            </Button>
          </div>
        </div>
        </template>
        <div v-if="treeOpen" class="fp-sidebar" :class="{ 'fp-sidebar-top': treePosition === 'top' }">
          <slot name="sidebar" />
        </div>
      </div>
  </div>
</template>

<style src="./lib/panel-file-head.css"></style>

<style scoped>
.file-preview {
  display: flex;
  flex-direction: column;
  height: 100%;
  background: var(--color-bg);
  font-family: var(--font-mono);
  min-width: 0;
  container-type: inline-size;
}

.fp-content {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.fp-content > .fp-body {
  flex: 1;
  min-width: 0;
  min-height: 0;
}

.fp-sidebar {
  flex: none;
  width: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.fp-sidebar-top {
  order: -1;
}

@container (max-width: 360px) {
  .fp-sidebar,
  .fp-tree-toggle,
  .fp-tree-settings {
    display: none;
  }
}

.fp-empty,
.fp-loading {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  color: var(--color-text-faint);
  font-size: var(--text-base);
}

.fp-assumed {
  flex: none;
  padding: 5px 12px;
  font-family: var(--font-ui);
  font-size: var(--text-base);
  color: var(--color-text-faint);
  background: var(--color-surface);
  border-bottom: var(--p-hairline) solid var(--color-subtle);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  direction: rtl;
  text-align: left;
}

.fp-truncated {
  flex: none;
  padding: 5px 12px;
  font-family: var(--font-ui);
  font-size: var(--text-base);
  color: var(--color-warning, var(--color-text-faint));
  background: var(--color-surface);
  border-bottom: var(--p-hairline) solid var(--color-subtle);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.fp-note {
  margin: 0;
  padding: 8px 12px;
  font-family: var(--font-ui);
  font-size: var(--text-xs);
  color: var(--color-text-faint);
}

.fp-check {
  color: var(--color-success);
}

.fp-body {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding-bottom: var(--pfc-host-h, 0px);
}

.file-preview.fp-refreshing .fp-body {
  opacity: 0.6;
}

.fp-markdown {
  padding: 16px 20px;
  --markdown-font-family: var(--font-ui);
}

.fp-tools,
.fp-search,
.fp-jump {
  display: flex;
  align-items: center;
  min-width: 0;
  gap: var(--space-1);
}
.fp-tools,
.fp-status {
  flex: none;
  padding: 6px 10px;
  font: var(--text-sm)/1.5 var(--font-ui);
  color: var(--color-text-muted);
  user-select: none;
}
.fp-tools {
  flex-wrap: wrap;
  gap: var(--space-2);
  border-bottom: var(--p-hairline) solid var(--color-line);
}
.fp-search { flex: 1 1 140px; }
.fp-jump { flex: 0 1 auto; }
.fp-tools input {
  background: var(--color-well);
  border: var(--p-hairline) solid var(--color-line);
  border-radius: var(--radius-sm);
  color: var(--color-text);
  font: inherit;
  padding: 4px 7px;
  min-width: 0;
  user-select: text;
}
.fp-search input { flex: 1; }
.fp-jump input { width: 86px; font-variant-numeric: tabular-nums; }
.fp-tools input:focus-visible { box-shadow: var(--p-focus-ring); }
.fp-tools input[aria-invalid] { border-color: var(--color-danger); }
.fp-status {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  gap: var(--space-2);
  border-top: var(--p-hairline) solid var(--color-line);
  font-variant-numeric: tabular-nums;
}
.fp-window {
  flex: 0 1 auto;
  color: var(--color-text-faint);
  text-overflow: ellipsis;
  overflow: hidden;
  white-space: nowrap;
}
.fp-status.invalid { color: var(--color-danger); }
.fp-code {
  background: var(--color-bg);
  overflow-anchor: none;
}

.fp-code :deep(.hl-row.target),
.fp-table tr.target th,
.fp-table tr.target td {
  background: var(--color-accent-soft);
}

.fp-html-frame,
.fp-pdf-frame {
  width: 100%;
  height: 100%;
  border: 0;
  background: var(--color-surface-raised);
}
.fp-pdf-wrap {
  background: var(--panel2);
}

.fp-table-wrap {
  background: var(--color-bg);
}
.fp-table {
  border-collapse: collapse;
  min-width: 100%;
  font: var(--code-font-size)/var(--leading-normal) var(--font-mono);
}
.fp-table th {
  position: sticky;
  left: 0;
  z-index: 1;
  width: 44px;
  min-width: 44px;
  padding: 2px 8px;
  text-align: right;
  color: var(--color-text-quaternary);
  background: var(--color-surface);
  border-right: var(--p-hairline) solid var(--color-subtle);
  user-select: none;
}
.fp-table td {
  padding: 2px 10px;
  border-right: var(--p-hairline) solid var(--color-subtle);
  border-bottom: var(--p-hairline) solid var(--color-subtle);
  white-space: pre;
}

.fp-image-wrap {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
}

.fp-image-backdrop {
  background: var(--panel2);
}

.fp-image {
  max-width: 100%;
  max-height: 100%;
  object-fit: contain;
  border: var(--p-hairline) solid var(--color-line);
  border-radius: 4px;
  background: var(--media-alpha-canvas);
}
.fp-image.actual {
  max-width: none;
  max-height: none;
}

.fp-binary-wrap {
  display: flex;
  align-items: center;
  justify-content: center;
}

.fp-binary-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
  padding: 20px 24px;
  color: var(--color-text-faint);
  font-size: var(--text-base);
  text-align: center;
  margin: 32px auto;
  max-width: 480px;
}

.fp-binary-icon {
  color: var(--color-text-quaternary);
  flex: none;
}

.fp-error {
  flex-direction: column;
  padding: 24px;
  text-align: center;
}

.fp-error :deep(.ui-button) {
  user-select: none;
}

@media (max-width: 640px) {
  .fp-markdown { padding: 14px 16px; }
  .fp-body.fp-code { -webkit-overflow-scrolling: touch; }
}

.fp-empty,
.fp-loading { font-family: var(--font-ui); }
.fp-binary-card { border: var(--p-hairline) solid var(--color-line); border-radius: var(--radius-md); }
.fp-binary-label { font-family: var(--font-ui); }
.fp-image { border-radius: var(--radius-md); }
.seg-btn { font-family: var(--font-ui); }
</style>
