import { afterEach, beforeEach, describe, expect, it, mock, spyOn } from 'bun:test';

import { getLocale, setLocale } from '#/i18n';

import {
  applyMermaidPreferenceChoice,
  applyToolResultMarkdownPreferenceChoice,
} from '#/tui/commands/config';
import * as tuiConfig from '#/tui/config';
import { ToolResultMarkdownPreferenceSelectorComponent } from '#/tui/components/dialogs/tool-result-markdown-preference-selector';
import { SettingsSelectorComponent } from '#/tui/components/dialogs/settings-selector';
import { darkColors } from '#/tui/theme/colors';
import {
  getToolResultMarkdownMode,
  setToolResultMarkdownMode,
} from '#/tui/utils/markdown-options';

const mocks = {
  saveTuiConfig: spyOn(tuiConfig, 'saveTuiConfig').mockImplementation(async () => {}),
};

const ANSI = /\[[0-9;]*m/g;
const strip = (s: string): string => s.replaceAll(ANSI, '');

function makeHost(toolResults: 'markdown' | 'plain', mermaid: 'off' | 'final' = 'final') {
  return {
    state: {
      appState: {
        theme: 'auto' as const,
        editorCommand: null,
        notifications: { enabled: true, condition: 'unfocused' as const },
        upgrade: { autoInstall: true },
        markdown: { mermaid, tool_results: toolResults },
      },
      theme: { palette: darkColors },
      transcriptContainer: { invalidate: mock() },
      ui: { requestRender: mock() },
    },
    setAppState: mock(),
    showStatus: mock(),
  };
}

const previousLocale = getLocale();

beforeEach(() => {
  setLocale('en');
});

afterEach(() => {
  setToolResultMarkdownMode('markdown');
  setLocale(previousLocale);
});

describe('ToolResultMarkdownPreferenceSelectorComponent', () => {
  it('maps the current mode onto the picker options with the current marker', () => {
    const selected: Array<'markdown' | 'plain'> = [];
    const markdownPicker = new ToolResultMarkdownPreferenceSelectorComponent({
      currentValue: 'markdown',
      onSelect: (value) => selected.push(value),
      onCancel: () => {},
    });
    const plainPicker = new ToolResultMarkdownPreferenceSelectorComponent({
      currentValue: 'plain',
      onSelect: (value) => selected.push(value),
      onCancel: () => {},
    });

    const markdownText = strip(markdownPicker.render(100).join('\n'));
    expect(markdownText).toContain('Tool result Markdown');
    expect(markdownText).toContain('Render compaction summaries and Markdown file bodies as Markdown.');
    expect(markdownText).toContain('Show tool result prose as plain text.');
    expect(markdownText).toContain('Markdown ← current');

    const plainText = strip(plainPicker.render(60).join('\n'));
    expect(plainText).toContain('Plain text ← current');

    markdownPicker.handleInput('\r');
    expect(selected).toEqual(['markdown']);
    plainPicker.handleInput('\r');
    expect(selected).toEqual(['markdown', 'plain']);
  });

  it('offers Tool result Markdown in settings right after Mermaid diagrams', () => {
    const picker = new SettingsSelectorComponent({ onSelect: () => {}, onCancel: () => {} });
    const text = strip(picker.render(60).join('\n'));

    const mermaidIndex = text.indexOf('Mermaid diagrams');
    const toolResultsIndex = text.indexOf('Tool result Markdown');
    const editorIndex = text.indexOf('Editor');
    expect(mermaidIndex).toBeGreaterThan(-1);
    expect(toolResultsIndex).toBeGreaterThan(mermaidIndex);
    expect(toolResultsIndex).toBeLessThan(editorIndex);
  });
});

describe('tool result markdown preference commands', () => {
  it('saves plain, mirrors appState, updates the live mode, and redraws the transcript', async () => {
    mocks.saveTuiConfig.mockClear();
    const host = makeHost('markdown');

    await applyToolResultMarkdownPreferenceChoice(host, 'plain');

    expect(mocks.saveTuiConfig).toHaveBeenCalledWith(
      expect.objectContaining({ markdown: { mermaid: 'final', tool_results: 'plain' } }),
    );
    expect(host.setAppState).toHaveBeenCalledWith({
      markdown: { mermaid: 'final', tool_results: 'plain' },
    });
    expect(getToolResultMarkdownMode()).toBe('plain');
    expect(host.state.transcriptContainer.invalidate).toHaveBeenCalled();
    expect(host.state.ui.requestRender).toHaveBeenCalledWith(true);
    expect(host.showStatus).toHaveBeenCalledWith('Tool result plain text enabled.');
  });

  it('switching mermaid preserves an existing tool_results plain choice', async () => {
    mocks.saveTuiConfig.mockClear();
    const host = makeHost('plain', 'final');

    await applyMermaidPreferenceChoice(host, false);

    expect(mocks.saveTuiConfig).toHaveBeenCalledWith(
      expect.objectContaining({ markdown: { mermaid: 'off', tool_results: 'plain' } }),
    );
    expect(host.setAppState).toHaveBeenCalledWith({
      markdown: { mermaid: 'off', tool_results: 'plain' },
    });
  });

  it('does not rewrite the config or redraw when the value is unchanged', async () => {
    mocks.saveTuiConfig.mockClear();
    const host = makeHost('markdown');

    await applyToolResultMarkdownPreferenceChoice(host, 'markdown');

    expect(mocks.saveTuiConfig).not.toHaveBeenCalled();
    expect(host.setAppState).not.toHaveBeenCalled();
    expect(host.state.transcriptContainer.invalidate).not.toHaveBeenCalled();
    expect(host.showStatus).toHaveBeenCalledWith('Tool result Markdown already enabled.');
  });

  it('reports a save failure without touching appState or the live mode', async () => {
    mocks.saveTuiConfig.mockRejectedValueOnce(new Error('disk full'));
    const host = makeHost('markdown');

    await applyToolResultMarkdownPreferenceChoice(host, 'plain');

    expect(host.setAppState).not.toHaveBeenCalled();
    expect(getToolResultMarkdownMode()).toBe('markdown');
    expect(host.state.transcriptContainer.invalidate).not.toHaveBeenCalled();
    expect(host.showStatus).toHaveBeenCalledWith(
      'Failed to save tool result Markdown setting: disk full',
      'error',
    );
  });
});
