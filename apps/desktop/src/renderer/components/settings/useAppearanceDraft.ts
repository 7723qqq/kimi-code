import {
  FONT_TARGETS,
  sanitizeFontPrefs,
  useAppearance,
  useFontPrefs,
  type ColorScheme,
  type FontPrefs,
  type FontScale,
  type FontTarget,
} from '@moonshot-ai/app-core';
import { computed, onBeforeUnmount, shallowRef, watch, type Ref } from 'vue';

import { track } from '../../lib/track';

const BASE_FONT_SIZE: Record<FontScale, number> = { small: 12, medium: 14, large: 16, xlarge: 18 };

// Preview through the same reactive values as the rest of the app. Only the
// public setters persist to storage; never call them when cancelling a preview.
function previewValue<T extends string>(source: Ref<T>, initial: T) {
  const saved: Ref<T> = shallowRef(initial);
  const draft: Ref<T> = shallowRef(initial);
  const changed = computed(() => draft.value !== saved.value);
  watch(source, (value) => {
    if (value !== draft.value) saved.value = draft.value = value;
  }, { flush: 'sync' });
  function preview(value: T): void {
    draft.value = value;
    source.value = value;
  }
  function reset(): void {
    if (changed.value) preview(saved.value);
  }
  function commit(save: (value: T) => void): void {
    if (!changed.value) return;
    save(draft.value);
    saved.value = draft.value;
  }
  return { draft, changed, preview, reset, commit };
}

/** Dialog-local edits. The underlying refs drive CSS, native theme and font specimens. */
export function useAppearanceDraft(props: { colorScheme: ColorScheme; fontScale: FontScale }) {
  const appearance = useAppearance();
  const scheme = previewValue(appearance.colorScheme, props.colorScheme);
  const scale = previewValue(appearance.fontScale, props.fontScale);
  const motion = previewValue(appearance.motion, appearance.motion.value);
  const { fontPrefs, setFontPref } = useFontPrefs();
  const savedFonts = shallowRef(fontPrefs.value);
  let previewing = false;
  watch(fontPrefs, (next) => {
    // Don't roll back a newer preference pushed by another window.
    if (!previewing) savedFonts.value = next;
  }, { flush: 'sync' });
  const changedFonts = computed(() => FONT_TARGETS.filter((target) => {
    const saved = savedFonts.value[target];
    const draft = fontPrefs.value[target];
    return saved.mode !== draft.mode || saved.size !== draft.size ||
      saved.families.length !== draft.families.length ||
      saved.families.some((name, index) => name !== draft.families[index]);
  }));
  const count = computed(() => changedFonts.value.length +
    Number(scheme.changed.value) + Number(scale.changed.value) + Number(motion.changed.value));
  const baseSize = computed(() => BASE_FONT_SIZE[scale.draft.value]);

  function previewFont(target: FontTarget, patch: Partial<FontPrefs>): void {
    const prefs = sanitizeFontPrefs({ ...fontPrefs.value[target], ...patch }, target);
    previewing = true;
    try {
      fontPrefs.value = { ...fontPrefs.value, [target]: prefs };
    } finally {
      previewing = false;
    }
  }

  function reset(): void {
    scheme.reset();
    scale.reset();
    motion.reset();
    if (changedFonts.value.length > 0) fontPrefs.value = savedFonts.value;
  }
  onBeforeUnmount(reset);

  function save(setScheme: (value: ColorScheme) => void, setScale: (value: FontScale) => void): void {
    scheme.commit(setScheme);
    scale.commit(setScale);
    motion.commit(appearance.setMotion);
    const original = savedFonts.value;
    for (const target of changedFonts.value) {
      const prefs = fontPrefs.value[target];
      setFontPref(target, prefs);
      if (prefs.mode !== original[target].mode) {
        track('settings_changed', { key: `font-${target}`, value: prefs.mode, source_panel: 'settings' });
      }
      if (target === 'terminal' && prefs.size !== original[target].size) {
        track('settings_changed', {
          key: 'font-terminal-size',
          value: prefs.size === null ? 'default' : String(prefs.size),
          source_panel: 'settings',
        });
      }
    }
  }

  return { scheme, scale, motion, baseSize, count, previewFont, reset, save };
}
