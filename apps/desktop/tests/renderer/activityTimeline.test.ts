import { describe, expect, it } from 'vitest';
import { activityTimeline } from '../../src/renderer/components/panel/activityTimeline';

const entry = (i: number) => ({
  type: 'tool_call', item_id: String(i), created_at: String(i), name: `job ${i}`,
});
const entries = (length: number) => Array.from({ length }, (_, i) => entry(i));

describe('activity timeline', () => {
  it('counts arrivals past the display cap and preserves the snapshot until resume', () => {
    const frozen = activityTimeline([{ items: entries(60) }], 'thinking', String, null).events;
    const turns = [{ items: entries(135) }];
    expect(activityTimeline(turns, 'thinking', String, frozen).pending).toBe(75);
    expect(frozen[0]?.id).toBe('59');
    const resumed = activityTimeline(turns, 'thinking', String, null);
    expect(resumed.events).toHaveLength(60);
    expect(resumed.events[0]?.id).toBe('134');
    expect(resumed.pending).toBe(0);
  });

  it('shows descriptions for distinct calls and falls back to names without rendering arguments', () => {
    const items = [
      { ...entry(0), name: 'Agent', input: { description: ' 预览渲染 ', prompt: 'private' } },
      { ...entry(1), name: 'Bash', input: { description: ' ', command: 'private' } },
    ];
    expect(activityTimeline([{ items }], 'thinking', String, null).events.map(row => row.text))
      .toEqual(['Bash', '预览渲染']);
  });

  it('does not count older pages or updates as arrivals, or expose raw reasoning text', () => {
    const items = [{ type: 'reasoning', text: 'private', item_id: 'new', created_at: 'now' }];
    const frozen = activityTimeline([{ items }], 'thinking', String, null).events;
    expect(frozen).toEqual([{ id: 'new', text: 'thinking', time: 'now' }]);
    expect(activityTimeline([{ items: entries(12) }, { items }], 'thinking', String, frozen).pending).toBe(0);
    expect(activityTimeline([{ items }], 'thinking', String, []).pending).toBe(1);
  });
});
