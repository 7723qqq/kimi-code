import { describe, expect, it } from 'bun:test';

import { isToolActive } from '#/agent/toolPolicy/evaluate';
import { TOWER_WORKER_EXECUTION_TOOL_NAMES } from '#/features/tower/tower';
import {
  intersectTowerWorkerToolPolicy,
  TOWER_WORKER_PROFILE_DEF,
} from '#/features/tower/workerProfile';

const workerPolicy = {
  activeToolNames: TOWER_WORKER_PROFILE_DEF.tools,
  disallowedTools: [],
};

function isAllowed(
  policy: { activeToolNames?: readonly string[]; disallowedTools?: readonly string[] },
  name: string,
): boolean {
  return isToolActive(
    { tools: policy.activeToolNames, disallowedTools: policy.disallowedTools },
    name,
    name.startsWith('mcp__') ? 'mcp' : 'builtin',
  );
}

describe('intersectTowerWorkerToolPolicy', () => {
  it('keeps the default worker tools when the caller has no allowlist', () => {
    const result = intersectTowerWorkerToolPolicy(
      { activeToolNames: undefined, disallowedTools: [] },
      workerPolicy,
    );

    expect(result).toEqual({ activeToolNames: TOWER_WORKER_PROFILE_DEF.tools, disallowedTools: [] });
  });

  it('inherits caller disallowedTools and applies them to MCP and tower tools', () => {
    const result = intersectTowerWorkerToolPolicy(
      { activeToolNames: undefined, disallowedTools: ['Bash', 'Write', 'Edit', 'mcp__github__*'] },
      workerPolicy,
    );

    expect(result.activeToolNames).toBe(TOWER_WORKER_PROFILE_DEF.tools);
    expect(result.disallowedTools).toEqual(['Bash', 'Write', 'Edit', 'mcp__github__*']);
    for (const name of ['Bash', 'Write', 'Edit', 'mcp__github__issue_create']) {
      expect(isAllowed(result, name), name).toBe(false);
    }
    for (const name of ['Read', 'Grep', 'TowerExec', 'mcp__gitlab__search']) {
      expect(isAllowed(result, name), name).toBe(true);
    }
  });

  it('unions disallowedTools without duplicates', () => {
    const result = intersectTowerWorkerToolPolicy(
      { disallowedTools: ['Bash', 'TowerExec'] },
      { activeToolNames: TOWER_WORKER_PROFILE_DEF.tools, disallowedTools: ['Bash', 'TaskStop'] },
    );

    expect(result.disallowedTools).toEqual(['Bash', 'TaskStop', 'TowerExec']);
    expect(isAllowed(result, 'TowerExec')).toBe(false);
    expect(isAllowed(result, 'TaskStop')).toBe(false);
  });

  it('intersects builtin allowlists while keeping tower protocol tools', () => {
    const result = intersectTowerWorkerToolPolicy(
      { activeToolNames: ['Read', 'Grep', 'TowerExec', 'mcp__github__*'] },
      workerPolicy,
    );

    for (const name of ['Bash', 'Write', 'Edit', 'Glob', 'Skill', 'mcp__gitlab__search']) {
      expect(isAllowed(result, name), name).toBe(false);
    }
    for (const name of [
      'Read',
      'Grep',
      'TowerExec',
      'TowerComplete',
      'TowerSend',
      'mcp__github__issue_read',
    ]) {
      expect(isAllowed(result, name), name).toBe(true);
    }
  });

  it('gives a tools: [] caller only tower protocol tools', () => {
    const result = intersectTowerWorkerToolPolicy(
      { activeToolNames: [], disallowedTools: ['TowerSpawn'] },
      workerPolicy,
    );

    expect([...(result.activeToolNames as readonly string[])].toSorted()).toEqual(
      [...TOWER_WORKER_EXECUTION_TOOL_NAMES].toSorted(),
    );
    expect(isAllowed(result, 'Bash')).toBe(false);
    expect(isAllowed(result, 'Read')).toBe(false);
    expect(isAllowed(result, 'TowerExec')).toBe(true);
  });

  it('narrows worker MCP allowlists to caller MCP patterns', () => {
    const result = intersectTowerWorkerToolPolicy(
      { activeToolNames: ['Read', 'mcp__docs__*', 'mcp__github__issue_read'] },
      workerPolicy,
    );

    expect(result.activeToolNames).not.toContain('mcp__*');
    expect(isAllowed(result, 'mcp__docs__search')).toBe(true);
    expect(isAllowed(result, 'mcp__github__issue_read')).toBe(true);
    expect(isAllowed(result, 'mcp__github__issue_create')).toBe(false);
    expect(isAllowed(result, 'mcp__other__tool')).toBe(false);
  });
});
