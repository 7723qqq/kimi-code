import { describe, expect, it, spyOn } from 'bun:test';

import type { Event, ResumedSessionState } from '@moonshot-ai/kimi-code-sdk';
import {
  Container,
  Text,
  TuiMainScreen,
  TuiAltScreen,
  VStack,
  ScrollView,
  type Component,
  type Terminal,
} from '@moonshot-ai/pi-tui';

import { NotifyPanelComponent } from '#/tui/components/chrome/notify-panel';
import { StatusSurfaceComponent } from '#/tui/components/chrome/status-surface/index';
import { UpdatesRegion } from '#/tui/components/chrome/status-surface/regions/updates-region';
import { CustomEditor } from '#/tui/components/editor/custom-editor';
import { NotifyController } from '#/tui/controllers/notify';

import { renderLayoutFrame } from '../../../../../packages/pi-tui/src/layout';

/** Drop SGR sequences so assertions can match the visible text. */
function strip(text: string): string {
  return text.replaceAll(/\u001B\[[0-9;]*m/g, '');
}

function makeHarness(enabled = true, fullscreen = false) {
  let input: ((data: string) => void) | undefined;
  const terminal: Terminal = {
    start: (onInput) => {
      input = onInput;
    },
    stop: () => {},
    drainInput: async () => {},
    write: () => {},
    columns: 100,
    rows: 24,
    kittyProtocolActive: false,
    moveBy: () => {},
    hideCursor: () => {},
    showCursor: () => {},
    clearLine: () => {},
    clearFromCursor: () => {},
    clearScreen: () => {},
    setTitle: () => {},
    setProgress: () => {},
  };
  const ui = fullscreen ? new TuiAltScreen(terminal) : new TuiMainScreen(terminal);
  const editor = new CustomEditor(ui);
  editor.setText('unsent draft');
  const transcriptContent = new Text('earlier output\n'.repeat(80), 0, 0);
  const transcript = new ScrollView(transcriptContent, { primary: true });
  const notifyPanel = new NotifyPanelComponent();
  // The controller no longer mounts the panel itself: the panel is a region of
  // the status surface, and the region is the thing whose emptiness decides
  // whether any rows are drawn. The harness keeps a container around so the
  // layout cases below can still mount the panel, but the controller talks to
  // the region.
  const notifyPanelContainer = new Container();
  const updatesRegion = new UpdatesRegion(notifyPanel);
  // The surface owns focus for the whole strip, so the harness gives the
  // controller a real one holding this region.
  const statusSurface = new StatusSurfaceComponent({ terminalRows: () => 40 });
  statusSurface.setRegion(updatesRegion);
  const requestRender = spyOn(ui, 'requestRender').mockImplementation(() => {});
  const root = new VStack();
  root.addChild(transcript, { basis: 0, grow: 1, shrink: 1, minSize: 1 });
  root.addChild(notifyPanelContainer);
  root.addChild(editor);
  notifyPanelContainer.addChild(notifyPanel);
  if (ui instanceof TuiAltScreen) ui.setLayoutRoot(root);
  else {
    ui.addChild(transcriptContent);
    ui.addChild(notifyPanelContainer);
    ui.addChild(editor);
  }
  ui.setFocus(editor);
  const controller = new NotifyController({
    notifyPanel,
    updatesRegion,
    statusSurface,
    ui,
    editor,
  } as never);
  controller.setEnabled(enabled);
  editor.onStatusSurfaceKey = (key) => {
    if (key === 'focus') return controller.toggleFocus();
    if (key === 'cycleColumn') return false;
    switch (key) {
      case 'toggle':
      case 'enter':
      case 'digit1':
      case 'digit2':
      case 'digit3':
      case 'digit4':
      case 'digit5':
      case 'digit6':
      case 'digit7':
      case 'digit8':
      case 'digit9':
        return false;
      default:
        return controller.handlePanelKey(key);
    }
  };
  const emit = (
    type: string,
    fields: Record<string, unknown> = {},
    agentId = 'main',
    turnId = 1,
  ) => {
    controller.handleEvent({ type, sessionId: 's1', agentId, turnId, ...fields } as Event);
  };
  if (enabled) emit('turn.started');
  requestRender.mockClear();
  const send = (id: string, message: string, agentId = 'main', turnId = 1) => {
    emit(
      'tool.call.started',
      { toolCallId: id, name: 'NotifyUser', args: { message } },
      agentId,
      turnId,
    );
    emit('tool.result', { toolCallId: id, output: 'Update shown to the user.' }, agentId, turnId);
  };
  const texts = () => notifyPanel.getEntries().map((entry) => entry.text);
  const rendered = () => notifyPanel.render(150).join('\n');
  return {
    updatesRegion,
    statusSurface,
    controller,
    ui,
    editor,
    root,
    transcript,
    input: (data: string) => input?.(data),
    emit,
    send,
    texts,
    rendered,
    notifyPanel,
    notifyPanelContainer,
    requestRender,
  };
}

function snapshot(): ResumedSessionState {
  return {
    sessionMetadata: { agents: {} },
    agents: {
      main: { config: { profileName: 'agent' }, background: [], replay: [] },
      'agent-1': { config: { profileName: 'coder' }, background: [], replay: [] },
    },
  } as unknown as ResumedSessionState;
}

describe('NotifyController', () => {
  it('does nothing when disabled, including replay, layout and keyboard', () => {
    const h = makeHarness(false);
    h.emit('turn.started');
    h.emit('subagent.spawned', { subagentId: 'agent-1', subagentName: 'coder' });
    h.send('n1', 'invisible');
    h.controller.restore(snapshot());
    expect(h.texts()).toEqual([]);
    expect(h.notifyPanel.isEmpty()).toBe(true);
    expect(h.controller.toggleFocus()).toBe(false);
    expect(h.requestRender).not.toHaveBeenCalled();
  });

  it('waits for the successful result before displaying authoritative arguments', () => {
    const h = makeHarness();
    h.emit('tool.call.delta', {
      toolCallId: 'n1',
      name: 'NotifyUser',
      argumentsPart: '{"message":"Reading the',
    });
    expect(h.texts()).toEqual([]);
    h.emit('tool.call.delta', { toolCallId: 'n1', argumentsPart: ' parser."}' });
    expect(h.texts()).toEqual([]);
    h.emit('tool.call.started', {
      toolCallId: 'n1',
      name: 'NotifyUser',
      args: { message: 'Parser reviewed.' },
    });
    expect(h.texts()).toEqual([]);
    expect(h.notifyPanel.isEmpty()).toBe(true);
    h.emit('tool.result', { toolCallId: 'n1', output: 'Update shown to the user.' });
    expect(h.texts()).toEqual(['Parser reviewed.']);
    expect(h.notifyPanel.isEmpty()).toBe(false);
  });

  it('carries the update title to the panel entry and ignores a blank one', () => {
    const h = makeHarness();
    h.emit('tool.call.started', {
      toolCallId: 'titled',
      name: 'NotifyUser',
      args: { title: '  Root cause found  ', message: 'Two refreshes reuse one token.' },
    });
    h.emit('tool.result', { toolCallId: 'titled', output: 'Update shown to the user.' });
    h.emit('tool.call.started', {
      toolCallId: 'blank',
      name: 'NotifyUser',
      args: { title: '   ', message: 'Untitled detail.' },
    });
    h.emit('tool.result', { toolCallId: 'blank', output: 'Update shown to the user.' });

    expect(h.notifyPanel.getEntries().map(({ title, text }) => ({ title, text }))).toEqual([
      { title: 'Root cause found', text: 'Two refreshes reuse one token.' },
      { title: undefined, text: 'Untitled detail.' },
    ]);
  });

  it.each([
    { output: 'Permission denied', isError: true },
    { output: 'Update shown to the user.', synthetic: true },
    { output: 'Notifications are disabled; the update was not displayed.' },
    { output: 'Unrecognized success' },
  ])('never displays rejected, suppressed or unconfirmed updates: %j', (result) => {
    const h = makeHarness();
    h.emit('tool.call.delta', {
      toolCallId: 'blocked',
      name: 'NotifyUser',
      argumentsPart: '{"message":"Private finding',
    });
    expect(h.notifyPanel.isEmpty()).toBe(true);
    h.emit('tool.call.started', {
      toolCallId: 'blocked',
      name: 'NotifyUser',
      args: { message: 'Private finding' },
    });
    expect(h.notifyPanel.isEmpty()).toBe(true);
    h.emit('tool.result', { toolCallId: 'blocked', ...result });
    expect(h.texts()).toEqual([]);
    expect(h.notifyPanel.isEmpty()).toBe(true);
  });

  it('scrolls the update with the mouse wheel without stealing keyboard focus', () => {
    // End-to-end through the real alt-screen. Two things must hold at once:
    // the wheel must not fall through to the primary scroll view, and it must
    // not grab keyboard focus — browsing is not `Ctrl+N`, and taking focus
    // would swallow the user's next keystroke into the panel.
    const h = makeHarness(true, true);
    h.send('u1', Array.from({ length: 30 }, (_, i) => `- line ${String(i + 1)}`).join('\n'));
    h.ui.start();
    h.ui.renderNow();
    const transcriptBefore = h.transcript.scrollTop;
    // Button 65 is wheel-down in SGR encoding. The panel's screen row is not a
    // constant (the transcript flexes), so ask the layout where the box landed
    // rather than guessing a row — a wrong row sends the wheel to the transcript
    // and this test would fail for the wrong reason.
    expect(h.ui).toBeInstanceOf(TuiAltScreen);
    const rootComponent = (h.ui as TuiAltScreen).getLayoutRoot();
    expect(rootComponent).toBeDefined();
    const frame = renderLayoutFrame(rootComponent!, 100, 24, () => {});
    const box = frame.root.children.find((child) => child.component === h.notifyPanelContainer);
    expect(box).toBeDefined();
    const panelRow = box!.rect.y + 2; // +1 past the blank spacer, +1 for 1-based SGR
    h.input(`\u001B[<65;40;${String(panelRow)}M`);
    h.ui.renderNow();

    expect(h.transcript.scrollTop).toBe(transcriptBefore);
    expect(h.notifyPanel.isFocused()).toBe(false);
  });

  it('folds finished subagents so a fan-out cannot collapse the tab strip', () => {
    // End-to-end through the controller: five short-lived subagents are spawned,
    // all post an update, then all finish. Before folding, the strip exceeded the
    // width budget and `title()` dropped it, leaving `explore(5)` alone.
    const h = makeHarness(true);
    for (let i = 1; i <= 5; i++) {
      h.emit('subagent.spawned', { subagentId: `agent-${String(i)}`, subagentName: 'explore' });
      h.send(`u${String(i)}`, `update ${String(i)}`, `agent-${String(i)}`);
    }
    expect(h.notifyPanel.render(150)[0]).toContain('explore(5)');

    for (let i = 1; i <= 5; i++) h.emit('subagent.completed', { subagentId: `agent-${String(i)}` });

    const title = strip(h.notifyPanel.render(150)[0]!);
    // All five are finished, but the view is still on the last one, so that
    // channel keeps its own tab and the other four fold — the current position
    // is never hidden behind the aggregate.
    expect(title).toContain('explore(5)');
    expect(title).toContain('+4 done');
    // The strip survived: individual tabs for the folded ones are gone.
    expect(title).not.toContain('explore(2)');
    expect(title).not.toContain('explore(3)');
  });

  it.each([false, true])(
    'keeps a foreground descendant alive under a background parent, detached later: %s',
    (detachLater) => {
      const h = makeHarness();
      h.emit('subagent.spawned', {
        subagentId: 'agent-7',
        parentAgentId: 'main',
        subagentName: 'coder',
        runInBackground: !detachLater,
      });
      h.emit('turn.started', {}, 'agent-7');
      h.emit(
        'subagent.spawned',
        {
          subagentId: 'agent-29',
          parentAgentId: 'agent-7',
          subagentName: 'coder',
          runInBackground: false,
        },
        'agent-7',
      );
      h.emit('turn.started', {}, 'agent-29');
      h.emit(
        'tool.call.started',
        { toolCallId: 'pending-child', name: 'NotifyUser', args: { message: 'Child finding' } },
        'agent-29',
      );
      if (detachLater)
        h.emit('background.task.started', {
          info: { kind: 'agent', agentId: 'agent-7', status: 'running' },
        });
      h.emit('turn.ended', { reason: 'completed' });
      h.emit(
        'tool.result',
        { toolCallId: 'pending-child', output: 'Update shown to the user.' },
        'agent-29',
      );
      h.send('later-child', 'More child findings', 'agent-29');
      expect(h.texts()).toEqual(['Child finding', 'More child findings']);
      h.emit('turn.ended', { reason: 'completed' }, 'agent-29');
      h.send('late-event', 'Stale finding', 'agent-29');
      expect(h.texts()).toEqual(['Child finding', 'More child findings']);
    },
  );

  it('clears updates at each new main turn but not at child turn boundaries', () => {
    const h = makeHarness();
    h.emit('turn.started');
    h.send('same', 'first turn');
    h.emit('turn.ended', { reason: 'completed' });
    for (const [i, kind] of ['user', 'cron_job', 'background_task'].entries()) {
      h.emit('turn.started', { origin: { kind } }, 'main', i + 2);
      expect(h.texts()).toEqual([]);
      h.send('same', kind, 'main', i + 2);
      h.emit('turn.started', {}, 'agent-1', i + 2);
      expect(h.texts()).toEqual([kind]);
      h.emit('turn.ended', { reason: 'completed' }, 'main', i + 2);
    }
    expect(h.texts()).toEqual(['background_task']);
    expect(h.notifyPanel.isEmpty()).toBe(false);
  });

  it('isolates identical call ids by agent and labels channels by agent name', () => {
    const h = makeHarness();
    h.emit('subagent.spawned', {
      subagentId: 'agent-1',
      subagentName: 'explore',
      description: 'Authentication checks',
      runInBackground: false,
    });
    h.send('same', 'main findings');
    h.send('same', 'child findings', 'agent-1');
    expect(h.texts()).toEqual(['main findings', 'child findings']);
    expect(h.notifyPanel.getEntries()[0]!.agentId).toBe('main');
    expect(h.notifyPanel.getEntries()[1]!.agentId).toBe('agent-1');
    expect(h.rendered()).toContain('explore');
    expect(h.rendered()).not.toContain('Authentication checks');
    h.emit('subagent.completed', { subagentId: 'agent-1' });
    expect(h.rendered()).toContain('explore');
  });

  it('keeps background agents working after the main agent ends', () => {
    const h = makeHarness();
    h.emit('turn.started');
    h.emit('subagent.spawned', {
      subagentId: 'agent-1',
      subagentName: 'coder',
      description: 'Run tests',
      runInBackground: true,
    });
    h.emit('turn.started', {}, 'agent-1');
    h.send('n1', 'main done');
    h.emit('turn.ended', { reason: 'completed' });
    expect(h.rendered()).toContain('ctrl+n');
    h.controller.toggleFocus();
    expect(h.rendered()).toContain('main done');
    h.send('n2', 'background finding', 'agent-1');
    expect(h.texts()).toEqual(['main done', 'background finding']);
    expect(h.rendered()).toContain('coder●');
    h.controller.handlePanelKey('right');
    expect(h.rendered()).toContain('background finding');
    h.emit('subagent.completed', { subagentId: 'agent-1' });
    expect(h.rendered()).toContain('background finding');
  });

  it('keeps child turns active until their own end events, including detached tasks', () => {
    const h = makeHarness();
    for (const subagentId of ['agent-7', 'agent-29']) {
      h.emit('subagent.spawned', { subagentId, subagentName: 'coder', runInBackground: false });
      h.emit('turn.started', {}, subagentId);
      h.emit(
        'tool.call.started',
        {
          toolCallId: 'pending',
          name: 'NotifyUser',
          args: { message: 'Working' },
        },
        subagentId,
      );
    }
    h.emit('background.task.started', {
      info: { kind: 'agent', agentId: 'agent-29', status: 'running' },
    });
    h.emit('turn.ended', { reason: 'completed' });
    expect(h.texts()).toEqual([]);
    h.emit('turn.ended', { reason: 'cancelled' }, 'agent-7');
    h.emit(
      'tool.result',
      { toolCallId: 'pending', output: 'Update shown to the user.' },
      'agent-7',
    );
    expect(h.texts()).toEqual([]);
    h.emit(
      'tool.result',
      { toolCallId: 'pending', output: 'Update shown to the user.' },
      'agent-29',
    );
    expect(h.texts()).toEqual(['Working']);
    expect(h.rendered()).toContain('coder');
  });

  it('uses real agent ids regardless of creation order, updates or turn boundaries', () => {
    const h = makeHarness();
    for (const subagentId of ['agent-7', 'agent-29', 'agent-105']) {
      h.emit('subagent.spawned', {
        subagentId,
        subagentName: 'coder',
        description: 'The same long task description for every worker',
        runInBackground: true,
      });
    }
    h.send('b', 'Second worker reports first', 'agent-29');
    h.send('c', 'Third worker reports next', 'agent-105');
    h.send('a', 'First worker reports last', 'agent-7');
    expect(h.notifyPanel.getChannels().map((ch) => ch.label)).toEqual([
      'coder',
      'coder(2)',
      'coder(3)',
    ]);
    h.emit('background.task.started', {
      info: { kind: 'agent', agentId: 'agent-29', description: 'Changed task', status: 'running' },
    });
    h.emit('subagent.started', { subagentId: 'agent-29' });
    h.emit('turn.started', {}, 'main', 2);
    h.send('again', 'Second worker continues', 'agent-29');
    expect(h.rendered()).toContain('coder');
    expect(h.rendered()).not.toContain('Changed task');
    h.controller.clear();
    h.send('c-again', 'Third worker continues', 'agent-105');
    expect(h.notifyPanel.getEntries()[0]!.agentId).toBe('agent-105');
    expect(h.rendered()).toContain('coder');
    h.controller.reset();
    h.send('new-session', 'A new session', 'agent-105');
    expect(h.notifyPanel.getEntries()[0]!.agentId).toBe('agent-105');
    expect(h.rendered()).toContain('agent-105');
  });

  it('uses the same agent id before lifecycle metadata arrives and after toggling the feature', () => {
    const h = makeHarness();
    h.send('first', 'Early update', 'agent-29');
    h.emit('subagent.spawned', { subagentId: 'agent-29', subagentName: 'coder' });
    h.send('second', 'Later update', 'agent-29');
    expect(h.rendered()).toContain('agent-29');
    h.controller.setEnabled(false);
    h.emit('subagent.spawned', { subagentId: 'hidden', subagentName: 'coder' });
    h.controller.setEnabled(true);
    h.send('third', 'After enabling', 'agent-29');
    expect(h.rendered()).toContain('agent-29');
  });

  it.each([
    'tool.result',
    'turn.step.interrupted',
    'turn.step.retrying',
    'turn.step.completed',
    'turn.ended',
    'subagent.failed',
  ])('retracts only unfinished child updates on %s', (type) => {
    const h = makeHarness();
    h.send('kept', 'delivered', 'agent-1');
    h.emit('turn.step.started', { step: 2 }, 'agent-1');
    h.emit(
      'tool.call.started',
      { toolCallId: 'failed', name: 'NotifyUser', args: { message: 'unfinished' } },
      'agent-1',
    );
    h.emit(
      type,
      {
        toolCallId: 'failed',
        isError: true,
        reason: 'failed',
        step: 2,
        finishReason: 'truncated',
        providerFinishReason: 'truncated',
        subagentId: 'agent-1',
      },
      'agent-1',
    );
    h.emit('tool.result', { toolCallId: 'failed', output: 'Update shown to the user.' }, 'agent-1');
    expect(h.texts()).toEqual(['delivered']);
  });

  it('ignores duplicate and late events for completed or withdrawn calls', () => {
    const h = makeHarness();
    h.send('done', 'Confirmed update');
    h.emit('tool.call.delta', {
      toolCallId: 'done',
      name: 'NotifyUser',
      argumentsPart: '{"message":"stale partial',
    });
    expect(h.texts()).toEqual(['Confirmed update']);
    h.emit('tool.call.delta', {
      toolCallId: 'cut',
      name: 'NotifyUser',
      argumentsPart: '{"message":"unfinished',
    });
    h.emit('turn.step.completed', { step: 0, finishReason: 'truncated', providerFinishReason: 'truncated' });
    h.emit('tool.call.started', {
      toolCallId: 'cut',
      name: 'NotifyUser',
      args: { message: 'late start' },
    });
    expect(h.texts()).toEqual(['Confirmed update']);
  });

  it('retains independent agent status when the main turn ends', () => {
    const h = makeHarness();
    h.emit('turn.started');
    h.emit('turn.started', {}, 'independent-1');
    h.send('note', 'Checking another question', 'independent-1');
    h.emit('turn.ended', { reason: 'completed' });
    expect(h.notifyPanel.isEmpty()).toBe(false);
  });

  it('clears only entries on clear, and all session state on reset', () => {
    const h = makeHarness();
    h.emit('subagent.spawned', {
      subagentId: 'agent-1',
      subagentName: 'coder',
      description: 'Tests',
      runInBackground: true,
    });
    h.send('n1', 'earlier');
    h.controller.clear();
    h.send('n2', 'later', 'agent-1');
    expect(h.texts()).toEqual(['later']);
    expect(h.notifyPanel.isEmpty()).toBe(false);
    h.controller.reset();
    h.send('n3', 'another session');
    expect(h.texts()).toEqual(['another session']);
    expect(h.rendered()).toContain('another session');
  });

  it('disabling removes state and re-enabling does not replay buffered events', () => {
    const h = makeHarness();
    h.send('n1', 'enabled');
    h.controller.setEnabled(false);
    h.requestRender.mockClear();
    h.send('n2', 'disabled');
    h.controller.restore(snapshot());
    expect(h.notifyPanel.isEmpty()).toBe(true);
    expect(h.requestRender).not.toHaveBeenCalled();
    h.controller.setEnabled(true);
    expect(h.texts()).toEqual([]);
    h.send('n3', 'enabled again');
    expect(h.texts()).toEqual(['enabled again']);
  });

  it('starts with an empty panel when a session is restored', () => {
    const h = makeHarness();
    h.send('old', 'previous session');
    h.controller.restore(snapshot());
    expect(h.texts()).toEqual([]);
    expect(h.notifyPanel.isEmpty()).toBe(true);
  });

  it('restores background metadata and status independently of agent enumeration order', () => {
    const state = snapshot();
    Object.assign(state.agents['main']!, {
      background: [
        { kind: 'agent', agentId: 'agent-1', description: 'Background tests', status: 'running' },
      ],
    });
    const h = makeHarness();
    h.controller.restore(state);
    expect(h.texts()).toEqual([]);
    h.send('fresh', 'New background progress', 'agent-1');
    expect(h.rendered()).toContain('agent-1');
    h.emit('turn.ended', { reason: 'completed' });
    h.send('later', 'Still working', 'agent-1');
    expect(h.texts()).toEqual(['New background progress', 'Still working']);
    expect(h.notifyPanel.isEmpty()).toBe(false);
  });
  it('labels channels of subagents restored from a snapshot by subagent type', () => {
    const state = snapshot();
    Object.assign(state.agents['main']!, {
      background: [
        {
          kind: 'agent',
          agentId: 'agent-1',
          subagentType: 'explore',
          description: 'Search the codebase',
          status: 'running',
        },
        {
          kind: 'agent',
          agentId: 'agent-2',
          subagentType: 'coder',
          description: 'Finished task',
          status: 'completed',
        },
      ],
    });
    const h = makeHarness();
    h.controller.restore(state);
    h.send('fresh', 'Progress from a resumed subagent', 'agent-1');
    expect(h.notifyPanel.getChannels().map((ch) => ch.label)).toEqual(['explore']);
    h.send('late', 'Settled before resume', 'agent-2');
    expect(h.notifyPanel.getChannels().map((ch) => ch.label)).toEqual(['explore', 'agent-2']);
  });
  it.each([false, true])(
    'focuses and pages with the keyboard in regular/fullscreen mode without touching the editor: %s',
    (fullscreen) => {
      const h = makeHarness(true, fullscreen);
      h.send('first', 'update one');
      h.send('second', 'update two');
      h.send('third', 'update three');
      h.ui.start();
      try {
        h.ui.renderNow();
        const editorCursor = h.editor.getCursor();
        const root = h.ui instanceof TuiAltScreen ? h.ui.getLayoutRoot() : [...h.ui.children];
        expect(h.rendered()).toContain('Updates 3/3');
        h.input('\u000E');
        expect(h.rendered()).toContain('esc close');
        // `[`/`]` step between updates; arrows scroll the current one. Brackets
        // rather than PgUp/PgDn because fullscreen binds those to the transcript.
        expect(h.rendered()).toContain('Updates 3/3');
        h.input('[');
        expect(h.rendered()).toContain('Updates 2/3');
        h.input('[');
        expect(h.rendered()).toContain('Updates 1/3');
        h.input(']');
        expect(h.rendered()).toContain('Updates 2/3');
        h.rendered();
        h.emit('turn.ended', { reason: 'completed' });
        expect(h.rendered()).toContain('Updates 2/3');
        expect(h.rendered()).toContain('update two');
        expect(h.notifyPanel.isEmpty()).toBe(false);
        expect(h.ui.getFocusedComponent()).toBe(h.editor);
        expect(h.editor.getText()).toBe('unsent draft');
        expect(h.editor.getCursor()).toEqual(editorCursor);
        if (h.ui instanceof TuiAltScreen)
          expect(h.ui.getLayoutRoot()).toBe(root as Component | undefined);
        else expect(h.ui.children).toEqual(root as Component[]);
        h.input('\u001B');
        expect(h.rendered()).toContain('ctrl+n');
        expect(h.rendered()).toContain('update two');
        expect(h.rendered()).not.toContain('update three');
        h.emit('turn.started', {}, 'main', 2);
        expect(h.texts()).toEqual([]);
        expect(h.notifyPanel.isEmpty()).toBe(true);
      } finally {
        h.ui.stop();
      }
    },
  );

  it('ignores delayed turn boundaries without erasing the new turn messages', () => {
    const h = makeHarness();
    h.send('old', 'old turn');
    h.emit('turn.started', {}, 'main', 2);
    h.send('new', 'new turn', 'main', 2);
    h.emit('turn.started', {}, 'main', 1);
    h.emit('turn.ended', { reason: 'completed' }, 'main', 1);
    expect(h.texts()).toEqual(['new turn']);
    h.emit('turn.ended', { reason: 'completed' }, 'main', 2);
    expect(h.texts()).toEqual(['new turn']);
    expect(h.notifyPanel.isEmpty()).toBe(false);
  });

  it('retains more than 100 calls and the complete body, including concurrent notifications', () => {
    const h = makeHarness();
    for (let i = 0; i < 150; i++)
      h.emit('tool.call.started', {
        toolCallId: String(i),
        name: 'NotifyUser',
        args: { message: `update ${i}` },
      });
    expect(h.texts()).toHaveLength(0);
    for (let i = 0; i < 150; i++)
      h.emit('tool.result', { toolCallId: String(i), output: 'Update shown to the user.' });
    const long = 'complete body '.repeat(2000);
    h.send('long', long);
    expect(h.texts()).toHaveLength(151);
    expect(h.texts()[0]).toBe('update 0');
    expect(h.texts().at(-1)).toBe(long);
    h.emit('turn.ended', { reason: 'completed' });
    expect(h.texts()).toHaveLength(151);
    h.emit('tool.call.delta', {
      toolCallId: '0',
      name: 'NotifyUser',
      argumentsPart: '{"message":"late fragment',
    });
    expect(h.texts()[0]).toBe('update 0');
  });

  it('disabling clears retained messages and focus without touching input focus', () => {
    const h = makeHarness();
    h.send('done', 'done update');
    h.controller.toggleFocus();
    h.emit('turn.ended', { reason: 'completed' });
    h.controller.setEnabled(false);
    expect(h.ui.getFocusedComponent()).toBe(h.editor);
    expect(h.texts()).toEqual([]);
    expect(h.controller.toggleFocus()).toBe(false);
    expect(h.controller.handlePanelKey('left')).toBe(false);
  });

  it('mirrors Agent and AgentSwarm delegations into the panel immediately', () => {
    const h = makeHarness();
    h.emit('tool.call.started', {
      toolCallId: 'a1',
      name: 'Agent',
      args: { description: '调研 example 项目', subagent_type: 'explore', prompt: '…' },
    });
    expect(h.texts()).toEqual(['▸ Delegated to explore: **调研 example 项目**']);
    expect(h.notifyPanel.isEmpty()).toBe(false);

    h.emit('tool.call.started', {
      toolCallId: 'a2',
      name: 'AgentSwarm',
      args: { items: [{ prompt: 'x' }, { prompt: 'y' }, { prompt: 'z' }] },
    });
    expect(h.texts()).toEqual([
      '▸ Delegated to explore: **调研 example 项目**',
      '▸ Delegated to a swarm of 3 subagents',
    ]);
  });

  it('counts resumed subagents in AgentSwarm delegation entries', () => {
    const h = makeHarness();
    h.emit('tool.call.started', {
      toolCallId: 'a1',
      name: 'AgentSwarm',
      args: { resume_agent_ids: { 'agent-1': 'continue the review', 'agent-2': 'keep going' } },
    });
    expect(h.texts()).toEqual(['▸ Delegated to a swarm of 2 subagents']);

    h.emit('tool.call.started', {
      toolCallId: 'a2',
      name: 'AgentSwarm',
      args: { items: ['x', 'y'], resume_agent_ids: { 'agent-3': 'resume' } },
    });
    expect(h.texts()).toEqual([
      '▸ Delegated to a swarm of 2 subagents',
      '▸ Delegated to a swarm of 3 subagents',
    ]);
  });

  it('retracts delegation entries when the launch fails or is interrupted', () => {
    const h = makeHarness();
    h.emit('tool.call.started', {
      toolCallId: 'a1',
      name: 'Agent',
      args: { description: 'keep me', subagent_type: 'explore', prompt: '…' },
    });
    h.emit('tool.call.started', {
      toolCallId: 'a2',
      name: 'AgentSwarm',
      args: { items: ['x', 'y'] },
    });
    h.emit('tool.call.started', {
      toolCallId: 'a3',
      name: 'Agent',
      args: { description: 'interrupted', prompt: '…' },
    });
    expect(h.texts()).toHaveLength(3);

    h.emit('tool.result', { toolCallId: 'a2', isError: true, output: 'swarm validation failed' });
    expect(h.texts()).toEqual([
      '▸ Delegated to explore: **keep me**',
      '▸ Delegated to subagent: **interrupted**',
    ]);

    h.emit('tool.result', { toolCallId: 'a3', synthetic: true, output: '' });
    expect(h.texts()).toEqual(['▸ Delegated to explore: **keep me**']);

    h.emit('tool.result', { toolCallId: 'a1', output: 'subagent finished' });
    expect(h.texts()).toEqual(['▸ Delegated to explore: **keep me**']);
    expect(h.notifyPanel.isEmpty()).toBe(false);
  });

  it('releases panel focus when a retraction empties the panel', () => {
    const h = makeHarness();
    h.emit('tool.call.started', {
      toolCallId: 'a1',
      name: 'Agent',
      args: { description: 'doomed launch', prompt: '…' },
    });
    expect(h.controller.toggleFocus()).toBe(true);

    h.emit('tool.result', { toolCallId: 'a1', isError: true, output: 'unknown profile' });
    expect(h.notifyPanel.isEmpty()).toBe(true);
    expect(h.notifyPanel.isFocused()).toBe(false);
    expect(h.notifyPanel.isEmpty()).toBe(true);
    expect(h.controller.handlePanelKey('up')).toBe(false);
    expect(h.controller.handlePanelKey('down')).toBe(false);
  });

  it('keeps the delegation entry when another agent errors with the same tool call id', () => {
    const h = makeHarness();
    h.emit('tool.call.started', {
      toolCallId: 'a1',
      name: 'Agent',
      args: { description: 'keep me', subagent_type: 'explore', prompt: '…' },
    });
    h.emit('subagent.spawned', { subagentId: 'agent-9', subagentName: 'coder' });

    h.emit(
      'tool.result',
      { toolCallId: 'a1', isError: true, output: 'subagent tool failed' },
      'agent-9',
    );
    expect(h.texts()).toEqual(['▸ Delegated to explore: **keep me**']);
  });

  it('folds the expanded updates box again when the click reaches it through the surface', () => {
    // Through the real controller harness: an update long enough to be clipped
    // by the strip makes the box foldable, and a click on it inside the surface
    // has to fold it back. The box used to be a one-way door — an expanded box
    // answered "nothing hidden", so the surface's click fell through to nothing.
    const h = makeHarness(true, true);
    h.send('u1', Array.from({ length: 30 }, (_, i) => `- line ${String(i + 1)}`).join('\n'));
    expect(h.notifyPanel.isExpanded()).toBe(true);

    h.statusSurface.render(100);
    const box = h.statusSurface.regionRects().find((rect) => rect.id === 'updates')!;
    expect(box.drawn).toBeGreaterThan(1);
    const clicked = h.statusSurface.handleMouse({
      type: 'click',
      button: 'left',
      x: box.col + 3,
      y: box.from + 1,
      screenX: box.col + 3,
      screenY: box.from + 1,
      width: 100,
      height: 24,
      shift: false,
      alt: false,
      ctrl: false,
    });

    expect(clicked?.handled).toBe(true);
    expect(h.notifyPanel.isExpanded()).toBe(false);
    // The pointer still does not take the keyboard: `Ctrl+N` owns it.
    expect(h.notifyPanel.isFocused()).toBe(false);
  });

  it('folds the panel to a one-line preview stub when the main turn ends', () => {
    const h = makeHarness();
    h.send('n1', 'phase report intro\n\n- detail A');
    h.emit('turn.ended', { reason: 'completed' });
    expect(h.rendered()).toContain('ctrl+n');
    expect(h.rendered()).toContain('phase report intro');
    expect(h.rendered()).not.toContain('detail A');

    h.controller.toggleFocus();
    expect(h.rendered()).toContain('detail A');
    h.controller.handlePanelKey('escape');
    expect(h.rendered()).toContain('ctrl+n');
    expect(h.rendered()).not.toContain('detail A');
  });

  it('re-collapses the panel once the last background agent completes', () => {
    const h = makeHarness();
    h.emit('subagent.spawned', { subagentId: 'agent-1', subagentName: 'explore' });
    h.emit('turn.ended', { reason: 'completed' });

    h.send('s1', 'bg intro\n\n- bg detail', 'agent-1');
    expect(h.rendered()).toContain('bg detail');

    h.emit('subagent.completed', { subagentId: 'agent-1' });
    expect(h.rendered()).toContain('ctrl+n');
    expect(h.rendered()).toContain('bg intro');
    expect(h.rendered()).not.toContain('bg detail');
  });

  it('keeps the panel expanded while a background agent is still running', () => {
    const h = makeHarness();
    h.emit('subagent.spawned', { subagentId: 'agent-1', subagentName: 'explore' });
    h.emit('subagent.spawned', { subagentId: 'agent-2', subagentName: 'coder' });
    h.emit('turn.ended', { reason: 'completed' });

    h.send('s1', 'bg intro\n\n- bg detail', 'agent-1');
    h.emit('subagent.completed', { subagentId: 'agent-1' });
    expect(h.rendered()).toContain('bg detail');

    h.emit('subagent.completed', { subagentId: 'agent-2' });
    expect(h.rendered()).not.toContain('bg detail');
  });
});
