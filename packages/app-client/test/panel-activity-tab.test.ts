import { describe, expect, it } from 'vitest';
import { panelRegistry } from '../src/panel/panelRegistry';
import {
  readPanelSnapshot,
  writePanelSnapshot,
  type PanelStorage,
  type StoredPanelSnapshot,
} from '../src/panel/panelPersistence';

function memoryStorage(): PanelStorage & { values: Map<string, string> } {
  const values = new Map<string, string>();
  return {
    values,
    get length() {
      return values.size;
    },
    key: (index: number) => [...values.keys()][index] ?? null,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => {
      values.set(key, value);
    },
    removeItem: (key: string) => {
      values.delete(key);
    },
  };
}

describe('activity panel tab', () => {
  it('registers a restorable singleton titled from its i18n key', () => {
    const def = panelRegistry.activity;
    expect(def.type).toBe('activity');
    expect(def.policy).toBe('singleton');
    expect(def.restorable).toBe(true);
    expect(def.i18nKey).toBe('status.activityViewTitle');
    expect(def.title(undefined, (key: string) => key)).toBe('status.activityViewTitle');
  });

  it('round-trips through panel persistence with a normalized payload', () => {
    const storage = memoryStorage();
    const snapshot: StoredPanelSnapshot = {
      tabs: [{ type: 'activity', payload: { stray: 'value' } }],
      activeIndex: 0,
      visible: true,
      expanded: false,
    };
    writePanelSnapshot(storage, 'session-1', snapshot);
    expect(readPanelSnapshot(storage, 'session-1')).toEqual({
      tabs: [{ type: 'activity', payload: {} }],
      activeIndex: 0,
      visible: true,
      expanded: false,
    });
  });
});
