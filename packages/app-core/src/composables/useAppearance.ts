
import { ref, watch } from 'vue';

export type ColorScheme = 'light' | 'dark' | 'system';

export type FontScale = 'small' | 'medium' | 'large' | 'xlarge';

/** 界面动效三档（基准 workbench.html:2/639/725-731）：full | light | off。 */
export type MotionMode = 'full' | 'light' | 'off';

const COLOR_SCHEME_VALUES: readonly string[] = ['light', 'dark', 'system'];
const FONT_SCALE_VALUES: readonly string[] = ['small', 'medium', 'large', 'xlarge'];
const MOTION_VALUES: ReadonlySet<string> = new Set(['full', 'light', 'off']);
const FONT_SCALE_DEFAULT: FontScale = 'medium';
const MOTION_DEFAULT: MotionMode = 'full';

const KEY_COLOR_SCHEME = 'kimi-web.color-scheme';
const KEY_FONT_SCALE = 'kimi-web.font-scale';
const KEY_MOTION = 'kimi-web.motion';
const KEY_MERMAID_ENABLED = 'kimi-web.mermaid-enabled';
const LEGACY_KEY_UI_FONT_SIZE = 'kimi-web.ui-font-size';

function storageGet(key: string): string | null {
  try {
    return globalThis.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function storageSet(key: string, value: string): void {
  try {
    globalThis.localStorage.setItem(key, value);
  } catch {}
}

function storageRemove(key: string): void {
  try {
    globalThis.localStorage.removeItem(key);
  } catch {}
}

function loadColorScheme(): ColorScheme {
  const v = storageGet(KEY_COLOR_SCHEME);
  if (v && COLOR_SCHEME_VALUES.includes(v)) return v as ColorScheme;
  return 'system';
}

const SCHEME_BG = { light: '#ffffff', dark: '#121212' } as const;

function applyColorScheme(c: ColorScheme): void {
  if (typeof document === 'undefined' || !document.documentElement) return;
  document.documentElement.dataset['colorScheme'] = c;

  const metas = document.querySelectorAll<HTMLMetaElement>('meta[name="theme-color"]');
  if (metas.length === 0) return;
  const pinned = c === 'dark' ? SCHEME_BG.dark : c === 'light' ? SCHEME_BG.light : null;
  metas.forEach((meta) => {
    const media = meta.getAttribute('media') ?? '';
    const systemValue = media.includes('dark') ? SCHEME_BG.dark : SCHEME_BG.light;
    meta.setAttribute('content', pinned ?? systemValue);
  });
}

function isFontScale(v: string): v is FontScale {
  return FONT_SCALE_VALUES.includes(v);
}

function pxToFontScale(px: number): FontScale {
  if (px <= 13) return 'small';
  if (px <= 15) return 'medium';
  if (px <= 17) return 'large';
  return 'xlarge';
}

function loadFontScale(): FontScale {
  const v = storageGet(KEY_FONT_SCALE);
  if (v === 'xxlarge') return 'xlarge';
  if (v !== null) return isFontScale(v) ? v : FONT_SCALE_DEFAULT;
  const legacy = storageGet(LEGACY_KEY_UI_FONT_SIZE);
  if (legacy === null) return FONT_SCALE_DEFAULT;
  const px = Number(legacy);
  const migrated = Number.isFinite(px) ? pxToFontScale(px) : FONT_SCALE_DEFAULT;
  storageSet(KEY_FONT_SCALE, migrated);
  storageRemove(LEGACY_KEY_UI_FONT_SIZE);
  return migrated;
}

function applyFontScale(scale: FontScale): void {
  if (typeof document === 'undefined' || !document.documentElement) return;
  document.documentElement.dataset['fontScale'] = scale;
}

function loadMermaidEnabled(): boolean {
  return storageGet(KEY_MERMAID_ENABLED) !== '0';
}

function loadMotion(): MotionMode {
  const v = storageGet(KEY_MOTION);
  return v && MOTION_VALUES.has(v) ? (v as MotionMode) : MOTION_DEFAULT;
}

function prefersReducedMotion(): boolean {
  return typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
}

/** 系统「减少动态效果」优先于用户设置（基准 workbench.html:1527-1540）。 */
function applyMotion(mode: MotionMode): void {
  if (typeof document === 'undefined' || !document.documentElement) return;
  document.documentElement.dataset['motion'] = prefersReducedMotion() ? 'off' : mode;
}

const colorScheme = ref<ColorScheme>(loadColorScheme());
const fontScale = ref<FontScale>(loadFontScale());
const motion = ref<MotionMode>(loadMotion());
const mermaidEnabled = ref(loadMermaidEnabled());
const KEY_DIFF_TINT = 'kimi-web.diff-tint';
const diffTint = ref(storageGet(KEY_DIFF_TINT) !== '0');

function setDiffTint(enabled: boolean): void {
  diffTint.value = enabled;
  storageSet(KEY_DIFF_TINT, enabled ? '1' : '0');
}

let started = false;
function startDomSync(): void {
  if (started) return;
  started = true;
  watch(colorScheme, applyColorScheme, { immediate: true });
  watch(fontScale, applyFontScale, { immediate: true });
  watch(motion, applyMotion, { immediate: true });
  watch(diffTint, (enabled) => {
    if (typeof document !== 'undefined' && document.documentElement) {
      document.documentElement.dataset['diffStyle'] = enabled ? 'tinted' : 'plain';
    }
  }, { immediate: true });
  if (typeof matchMedia === 'function') {
    const query = matchMedia('(prefers-reduced-motion: reduce)');
    if (typeof query.addEventListener === 'function') {
      query.addEventListener('change', () => {
        applyMotion(motion.value);
      });
    }
  }
}

function setColorScheme(c: ColorScheme): void {
  if (!COLOR_SCHEME_VALUES.includes(c)) return;
  colorScheme.value = c;
  storageSet(KEY_COLOR_SCHEME, c);
}

function setFontScale(scale: FontScale): void {
  if (!isFontScale(scale)) return;
  fontScale.value = scale;
  storageSet(KEY_FONT_SCALE, scale);
}

function setMermaidEnabled(enabled: boolean): void {
  mermaidEnabled.value = enabled;
  storageSet(KEY_MERMAID_ENABLED, enabled ? '1' : '0');
}

function setMotion(mode: MotionMode): void {
  if (!MOTION_VALUES.has(mode)) return;
  motion.value = mode;
  storageSet(KEY_MOTION, mode);
}

export function useAppearance() {
  startDomSync();
  return {
    colorScheme,
    fontScale,
    setColorScheme,
    setFontScale,
    motion,
    setMotion,
    mermaidEnabled,
    setMermaidEnabled,
    diffTint,
    setDiffTint,
  };
}
