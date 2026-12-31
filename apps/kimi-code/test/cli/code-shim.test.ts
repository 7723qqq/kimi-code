import { describe, expect, it } from 'bun:test';

import { CODE_SHIM_SUBCOMMAND } from '@moonshot-ai/agent-core-v2/features/codeGraph/codeShimSource';

import { createProgram } from '#/cli/commands';

describe('hidden code shim subcommand', () => {
  it('routes the hidden __run_code subcommand to the shim handler without the main action', () => {
    const calls: string[] = [];
    const program = createProgram(
      '0.0.0',
      () => {
        throw new Error('main action should not run');
      },
      () => {},
      () => {},
      () => {},
      () => {},
      () => {
        calls.push(CODE_SHIM_SUBCOMMAND);
      },
    );
    program.exitOverride();
    program.configureOutput({ writeOut: () => {}, writeErr: () => {} });

    expect(program.helpInformation()).not.toContain(CODE_SHIM_SUBCOMMAND);
    program.parse(['node', 'kimi', CODE_SHIM_SUBCOMMAND]);
    expect(calls).toEqual([CODE_SHIM_SUBCOMMAND]);
  });
});
