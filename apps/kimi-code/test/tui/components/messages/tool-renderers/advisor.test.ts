import { afterEach, beforeEach, describe, expect, it } from 'bun:test';

import { stripTerminalSequences } from '@moonshot-ai/pi-tui';

import { getLocale, setLocale } from '#/i18n';
import { buildAdvisorHeader } from '#/tui/components/messages/tool-renderers/advisor';
import type { ToolCallBlockData, ToolResultBlockData } from '#/tui/types';

function makeCall(description?: string): ToolCallBlockData {
  return {
    id: 'tc-1',
    name: 'advisor',
    args: {},
    description,
  };
}

describe('buildAdvisorHeader', () => {
  const previousLocale = getLocale();
  beforeEach(() => {
    setLocale('en');
  });
  afterEach(() => {
    setLocale(previousLocale);
  });

  it('ignores non-advisor tool calls', () => {
    expect(
      buildAdvisorHeader({
        toolCall: { id: '1', name: 'Read', args: {} },
        result: undefined,
        bullet: '• ',
        chip: '',
      }),
    ).toBeUndefined();
  });

  it('renders consulting header with extracted model alias while running', () => {
    const header = buildAdvisorHeader({
      toolCall: makeCall('Consulting advisor (opus)'),
      result: undefined,
      bullet: '• ',
      chip: '',
    });
    expect(header).toBeDefined();
    expect(stripTerminalSequences(header!)).toBe('• Consulting advisor (opus)');
  });

  it('renders consulted and failed headers once result arrives', () => {
    const doneResult: ToolResultBlockData = {
      tool_call_id: 'tc-1',
      output: '1. Keep changes minimal.',
    };
    const doneHeader = buildAdvisorHeader({
      toolCall: makeCall('Consulting advisor (opus)'),
      result: doneResult,
      bullet: '• ',
      chip: '',
    });
    expect(stripTerminalSequences(doneHeader!)).toBe('• Consulted advisor (opus)');

    const errorResult: ToolResultBlockData = {
      tool_call_id: 'tc-1',
      output: 'unavailable',
      is_error: true,
    };
    const errHeader = buildAdvisorHeader({
      toolCall: makeCall('Consulting advisor (opus)'),
      result: errorResult,
      bullet: '• ',
      chip: '',
    });
    expect(stripTerminalSequences(errHeader!)).toBe('• Advisor consultation failed (opus)');
  });

  it('renders a spinner frame and live elapsed while running', () => {
    const header = buildAdvisorHeader({
      toolCall: makeCall('Consulting advisor (opus)'),
      result: undefined,
      bullet: '• ',
      chip: '',
      elapsedMs: 12_000,
    });
    const text = stripTerminalSequences(header!);
    expect(text).toContain('Consulting advisor (opus)');
    expect(text).toContain('12s');
    expect(text).not.toContain('•');
    expect(/[⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏]/u.test(text)).toBe(true);
  });

  it('adds the still-waiting hint after the limit-hint threshold', () => {
    const header = buildAdvisorHeader({
      toolCall: makeCall('Consulting advisor (opus)'),
      result: undefined,
      bullet: '• ',
      chip: '',
      elapsedMs: 40_000,
    });
    const text = stripTerminalSequences(header!);
    expect(text).toContain('40s');
    expect(text).toContain('Still waiting for the advisor…');
  });

  it('distinguishes truncated advice even when an omitted-messages note follows it', () => {
    const result: ToolResultBlockData = {
      tool_call_id: 'tc-1',
      output:
        "Advice body\n\n[The advice was cut off at the advisor model's output limit.]\n3 earlier messages omitted from advisor context",
    };
    const header = buildAdvisorHeader({
      toolCall: makeCall('Consulting advisor (opus)'),
      result,
      bullet: '• ',
      chip: '',
    });
    expect(stripTerminalSequences(header!)).toBe(
      '• Consulted advisor (opus) (advice truncated)',
    );
  });

  it('distinguishes steered, timed-out, overflow, and unavailable outcomes', () => {
    const steered = buildAdvisorHeader({
      toolCall: makeCall('Consulting advisor (opus)'),
      result: {
        tool_call_id: 'tc-1',
        output:
          'The user sent a new message, so this advisor consultation was interrupted. Read the new message and decide whether to consult the advisor again.',
      },
      bullet: '• ',
      chip: '',
    });
    expect(stripTerminalSequences(steered!)).toContain('(interrupted by a new message)');

    const timedOut = buildAdvisorHeader({
      toolCall: makeCall('Consulting advisor (opus)'),
      result: {
        tool_call_id: 'tc-1',
        output:
          'The advisor did not answer in time, so this consultation was stopped. Continue with your own judgement.',
        is_error: true,
      },
      bullet: '• ',
      chip: '',
    });
    expect(stripTerminalSequences(timedOut!)).toContain('Advisor consultation timed out');

    const overflow = buildAdvisorHeader({
      toolCall: makeCall('Consulting advisor (opus)'),
      result: {
        tool_call_id: 'tc-1',
        output:
          'The conversation exceeds the advisor model context window, so no advice was returned this time. Continue with your own judgement.',
        is_error: true,
      },
      bullet: '• ',
      chip: '',
    });
    expect(stripTerminalSequences(overflow!)).toContain('Advisor context exceeded');

    const unavailable = buildAdvisorHeader({
      toolCall: makeCall('Consulting advisor (opus)'),
      result: {
        tool_call_id: 'tc-1',
        output:
          'The advisor model selected for this session is currently unavailable. Continue with your own judgement.',
        is_error: true,
      },
      bullet: '• ',
      chip: '',
    });
    expect(stripTerminalSequences(unavailable!)).toContain('Advisor model unavailable');
  });
});
