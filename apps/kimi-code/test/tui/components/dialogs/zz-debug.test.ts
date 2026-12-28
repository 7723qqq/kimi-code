import type { ManagedWorkspace } from '@moonshot-ai/kimi-code-sdk';
import chalk from 'chalk';
import { afterEach, beforeEach, it, jest } from 'bun:test';
import { WorkspaceSelectorComponent } from '#/tui/components/dialogs/workspace-selector';
import { currentTheme } from '#/tui/theme';
import { darkColors } from '#/tui/theme/colors';
import { click, pastClickGuard, pointer, settle, showOnDomHost, wheel } from '../../../helpers/element-parity';

function workspace(name: string, overrides: Partial<ManagedWorkspace> = {}): ManagedWorkspace {
  return { kind: 'personal', key: `personal:${name}`, target: { kind: 'personal' }, name, kindLabel: 'Personal workspace', current: false, disabled: false, switchable: true, roles: ['ROLE_OWNER'], ...overrides } as ManagedWorkspace;
}
const MANY = Array.from({ length: 12 }, (_, index) => workspace(`Team ${String(index)}`, { current: index === 7 }));
function selector(workspaces: readonly ManagedWorkspace[], record: (name: string) => void, pageSize?: number) {
  return new WorkspaceSelectorComponent({ workspaces, pageSize, onSelect: (chosen) => record(`${chosen.name} ${chosen.key}`), onCancel: () => {} });
}
beforeEach(() => { jest.useFakeTimers({ toFake: ['Date'] }); chalk.level = 3; });
afterEach(() => { jest.useRealTimers(); currentTheme.setPalette(darkColors); });

it('debug workspace click 3', async () => {
  const picked: string[] = [];
  const panel = selector(MANY, (v) => picked.push(v), 5);
  const screen = await showOnDomHost(panel, { width: 80 });
  try {
    await settle(screen);
    pointer(35, 'Team 6')(screen); await settle(screen);
    wheel('Team 6', true)(screen); await settle(screen);
    pointer(35, 'Team 11')(screen); await settle(screen);
    wheel('Team 11', false)(screen); await settle(screen);
    pastClickGuard(screen);
    console.log('before click focused', panel.focused, 'picked', picked.length);
    click('Team 8')(screen); await settle(screen);
    console.log('after click focused', panel.focused, 'picked', JSON.stringify(picked));
    const rows = screen.vt.getViewport();
    const r = rows.find((x: string) => x.includes('Team 8'));
    console.log('row', JSON.stringify(r));
    const c = screen.vt.getCell(8, rows.findIndex((x: string) => x.includes('Team 8')));
    console.log('cell', JSON.stringify({ chars: c.chars, fg: c.fg, bg: c.bg, bold: c.bold, dim: c.dim, inverse: c.inverse, underline: c.underline }));
    console.log('root opacity', (panel as any).elements?.root?.style?.opacity);
  } finally { screen.state.ui.stop(); }
});
