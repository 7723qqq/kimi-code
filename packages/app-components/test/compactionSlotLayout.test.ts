import { afterEach, beforeAll, describe, expect, it } from 'vitest';
// @vitest-environment jsdom
import { createApp, h, nextTick, type App } from 'vue';

import chatPaneSource from '../src/chat/ChatPane.vue?raw';
import workingIndicatorSource from '../src/chat/WorkingIndicator.vue?raw';
import { resolveCompactPhase } from '../src/composer/compactPhase';

const styles = document.createElement('style');
let app: App | null = null;
let host: HTMLDivElement;

beforeAll(() => {
  styles.textContent = [chatPaneSource, workingIndicatorSource]
    .flatMap((source) =>
      Array.from(source.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g), (match) => match[1]),
    )
    .join('\n');
  document.head.append(styles);
});

afterEach(() => {
  app?.unmount();
  app = null;
  host?.remove();
});

describe('chat status slot layout', () => {
  it('keeps the sending placeholder and working indicator in a 48px centered slot', async () => {
    host = document.createElement('div');
    document.body.append(host);
    app = createApp({
      render: () =>
        h('div', { class: 'chat' }, [
          h('div', { class: 'chat-row' }),
          h('div', { class: 'sending-placeholder' }, [
            h('span', { class: 'ui-tip' }, [
              h('div', { class: 'working-indicator idle' }, [h('span', { class: 'wi-face' })]),
            ]),
          ]),
        ]),
    });
    app.mount(host);
    await nextTick();

    const placeholder = host.querySelector<HTMLElement>('.sending-placeholder')!;
    const placeholderStyle = getComputedStyle(placeholder);
    expect(placeholderStyle.boxSizing).toBe('border-box');
    expect(placeholderStyle.display).toBe('flex');
    expect(placeholderStyle.alignItems).toBe('center');
    expect(placeholderStyle.minHeight).toBe('48px');
    expect(placeholderStyle.paddingTop).toBe('0px');
    expect(placeholderStyle.paddingBottom).toBe('0px');

    const indicatorRule = Array.from(document.styleSheets)
      .flatMap((sheet) => Array.from(sheet.cssRules))
      .find(
        (rule): rule is CSSStyleRule =>
          rule instanceof CSSStyleRule &&
          rule.selectorText === '.sending-placeholder .working-indicator',
      );
    expect(indicatorRule?.style.getPropertyValue('align-self')).toBe('center');
  });
});

describe('compact phase resolution', () => {
  it('maps server-scheduled pending compaction objects and legacy queue arrays', () => {
    expect(
      resolveCompactPhase({ status: 'running' }, { promptId: 'c1', instruction: 'focus' }),
    ).toBe('compacting');
    expect(resolveCompactPhase(null, { promptId: 'c1', instruction: 'focus' })).toBe('queued');
    expect(resolveCompactPhase(undefined, null)).toBe('idle');
    expect(resolveCompactPhase(null, [{ kind: 'prompt' }])).toBe('idle');
    expect(resolveCompactPhase(null, [{ kind: 'compact' }])).toBe('queued');
  });
});
