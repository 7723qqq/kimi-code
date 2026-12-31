import { describe, expect, it, mock } from 'bun:test';

import type { TUI } from '@moonshot-ai/pi-tui';
import type { BackgroundTaskInfo } from '@moonshot-ai/kimi-code-sdk';

import { t } from '#/i18n';
import { AgentActivityViewer } from '@/tui/components/dialogs/agent-activity-viewer';
import { TasksPanelComponent, type TasksPanelProps } from '@/tui/components/dialogs/tasks-browser';
import { AgentGroupComponent } from '@/tui/components/messages/agent-group';
import { ToolCallComponent } from '@/tui/components/messages/tool-call';
import type { SubagentActivityRecord } from '@/tui/controllers/subagent-activity-store';

import { createFakeClock } from '../helpers/fake-clock';

const ANSI_SGR = /\[[0-9;]*m/g;
function strip(text: string): string {
  return text.replaceAll(ANSI_SGR, '');
}

function task(overrides: Partial<BackgroundTaskInfo> = {}): BackgroundTaskInfo {
  return {
    taskId: 'bash-aaaaaaaa',
    kind: 'process',
    command: 'npm run dev',
    description: 'dev server',
    status: 'running',
    pid: 1234,
    exitCode: null,
    startedAt: Date.now() - 60_000,
    endedAt: null,
    ...overrides,
  } as BackgroundTaskInfo;
}

function makeProps(overrides: Partial<TasksPanelProps> = {}): TasksPanelProps {
  return {
    tasks: [],
    tab: 'all',
    selectedTaskId: undefined,
    height: 30,
    output: undefined,
    outputLoading: false,
    activity: undefined,
    cwd: undefined,
    flashMessage: undefined,
    availableModels: {},
    onSelect: () => {},
    onTabChange: () => {},
    onRefresh: () => {},
    onCancel: () => {},
    onStop: () => {},
    onStopIgnored: () => {},
    ...overrides,
  } as TasksPanelProps;
}

describe('subagent panel UI', () => {
  it('shows running/finished counts in the title row and status tags in detail', () => {
    const tasks = [
      task({ taskId: 'bash-running', description: 'web server', status: 'running' }),
      task({ taskId: 'bash-done', description: 'test runner', status: 'completed', exitCode: 0 }),
    ];
    const panel = new TasksPanelComponent(makeProps({ tasks, selectedTaskId: 'bash-running' }));
    const out = strip(panel.render(120).join('\n'));
    expect(out).toContain(t('tui.dialogs.tasksBrowser.summary', { running: 1, finished: 1 }));
    expect(out).toContain(`${t('tui.dialogs.tasksBrowser.labelStatus')}:`);
    expect(out).toContain(t('tui.dialogs.tasksBrowser.statusRunning'));
  });

  it('shows model and status in the activity header and keeps step dividers', () => {
    const record: SubagentActivityRecord = {
      agentId: 'agent-1',
      agentName: 'explore',
      description: 'find things',
      parentToolCallId: 'tc-1',
      model: 'kimi-code/k3',
      steps: [{ step: 0, textTail: 'working', toolCalls: [] }],
      totalSteps: 1,
      status: 'running',
      version: 1,
    };
    const viewer = new AgentActivityViewer({ record, workspaceDir: '/repo', expanded: false });
    const text = strip(viewer.renderLines(120, 8).join('\n'));
    expect(text).toContain('explore › find things');
    expect(text).toContain('kimi-code/k3');
    expect(text).toContain('── step 0 ──');
  });

  it('marks grouped agent rows with status glyphs and keeps protocol-style expert ids', () => {
    const clock = createFakeClock(0);
    const ui = { terminal: { rows: 40 }, requestRender: mock() } as unknown as TUI;
    const group = new AgentGroupComponent(ui, clock);
    const running = new ToolCallComponent(
      { id: 'call_running', name: 'Agent', args: { description: '审查配置' } },
      undefined,
      ui,
      undefined,
      clock,
    );
    running.onSubagentSpawned({
      agentId: 'sub_running',
      agentName: 'wb-software-company-lead',
      runInBackground: false,
    });
    running.onSubagentStarted({
      agentId: 'sub_running',
      agentName: 'wb-software-company-lead',
      runInBackground: false,
    });
    const waiting = new ToolCallComponent(
      { id: 'call_waiting', name: 'Agent', args: { description: '回归测试' } },
      undefined,
      ui,
      undefined,
      clock,
    );
    waiting.onSubagentSpawned({
      agentId: 'sub_waiting',
      agentName: 'coder',
      runInBackground: false,
    });
    const done = new ToolCallComponent(
      { id: 'call_done', name: 'Agent', args: { description: '修复逻辑' } },
      undefined,
      ui,
      undefined,
      clock,
    );
    done.onSubagentSpawned({
      agentId: 'sub_done',
      agentName: 'coder',
      runInBackground: false,
    });
    done.onSubagentStarted({
      agentId: 'sub_done',
      agentName: 'coder',
      runInBackground: false,
    });
    done.onSubagentCompleted({ resultSummary: 'done' });

    group.attach('call_running', running);
    group.attach('call_waiting', waiting);
    group.attach('call_done', done);

    const out = strip(group.render(120).join('\n'));
    expect(out).toContain('├─ ⠋ wb-software-company-lead · 审查配置');
    expect(out).toContain('├─ ○ coder · 回归测试');
    expect(out).toContain('└─ ● coder · 修复逻辑');

    group.dispose();
    running.dispose();
    waiting.dispose();
    done.dispose();
  });

  it('keeps protocol-style agent ids intact in the single agent card header', () => {
    const clock = createFakeClock();
    const component = new ToolCallComponent(
      { id: 'call_expert', name: 'Agent', args: { description: '审查专家配置' } },
      undefined,
      undefined,
      undefined,
      clock,
    );
    component.onSubagentSpawned({
      agentId: 'sub_expert',
      agentName: 'wb-software-company-lead',
      runInBackground: false,
    });

    const out = strip(component.render(120).join('\n'));
    expect(out).toContain(
      `wb-software-company-lead ${t('tui.messages.toolCall.singleSubagent.queued')}`,
    );
    expect(out).not.toContain('Wb Software Company Lead Agent');
    component.dispose();
  });
});
