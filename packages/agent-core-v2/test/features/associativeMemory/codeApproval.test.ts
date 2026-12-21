import { describe, expect, it } from 'bun:test';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import { join } from 'node:path';

import { parseFrontmatter } from '#/_base/text/frontmatter';
import { DEFAULT_CODE } from '#/features/associativeMemory/code/defaults';
import {
  approveProposal,
  proposalsPath,
  proposeRule,
} from '#/features/associativeMemory/code/proposals';
import type { AssociativeMemoryService } from '#/features/associativeMemory/service';

import { buildEvalService } from './eval-corpus';

async function withService<T>(task: (service: AssociativeMemoryService) => Promise<T>): Promise<T> {
  const homeDir = await mkdtemp(join(os.tmpdir(), 'associative-approval-'));
  const service = buildEvalService(homeDir);
  try {
    return await task(service);
  } finally {
    service.dispose();
    await rm(homeDir, { recursive: true, force: true });
  }
}

const PROPOSAL = {
  id: 'no-internal-host',
  pattern: 'internal-host',
  regex: false,
  action: 'block_write',
  scope: 'note',
  reason: 'internal host leak',
};

describe('associative memory code approval', () => {
  it('approves the very first proposal when no code file exists yet', async () => {
    await withService(async (service) => {
      await service.proposeRule(PROPOSAL);
      const approved = await service.approveProposal(0);
      expect(approved.id).toBe('no-internal-host');
    });
  });

  it('enforces an approved rule on later writes', async () => {
    await withService(async (service) => {
      await service.proposeRule(PROPOSAL);
      await service.approveProposal(0);
      const blocked = await service.writeNote('the internal-host value is 10.0.0.5');
      expect(blocked.blockedByCode).toBe(true);
      const allowed = await service.writeNote('the public docs live on example.com');
      expect(allowed.blockedByCode).toBe(false);
    });
  });

  it('records both the proposal and the approval in the audit log', async () => {
    await withService(async (service) => {
      await service.proposeRule(PROPOSAL);
      await service.approveProposal(0);
      const kinds = new Set((await service.audit(20)).map((entry) => entry.kind));
      expect(kinds.has('code_proposed')).toBe(true);
      expect(kinds.has('code_approved')).toBe(true);
    });
  });

  it('drops the stale recall target after a rebuild', async () => {
    await withService(async (service) => {
      await service.writeNote('the cache layer sets a 30 second ttl on entries');
      await service.recall({
        cue: 'cache ttl',
        limit: 5,
        maxTokens: undefined,
        includeHistory: false,
      });
      await service.rebuild('project');
      const result = await service.reconsolidate(undefined, 'the cache layer sets a 60 second ttl');
      expect(result.noteId).toBe('');
      expect(result.atomIds).toEqual([]);
    });
  });

  it('deduplicates rules by id without repeating defaults across approvals', async () => {
    const homeDir = await mkdtemp(join(os.tmpdir(), 'associative-approval-dedupe-'));
    const storeRoot = 'associative-memory';
    try {
      await proposeRule(homeDir, storeRoot, PROPOSAL);
      await approveProposal(homeDir, storeRoot, 0, DEFAULT_CODE);
      await proposeRule(homeDir, storeRoot, { ...PROPOSAL, reason: 'updated reason' });
      await approveProposal(homeDir, storeRoot, 0, DEFAULT_CODE);
      await proposeRule(homeDir, storeRoot, {
        id: 'no-staging',
        pattern: 'staging-secret',
        regex: false,
        action: 'block_recall',
        scope: 'recall',
        reason: 'staging secret',
      });
      await approveProposal(homeDir, storeRoot, 0, DEFAULT_CODE);
      const raw = await Bun.file(join(homeDir, storeRoot, 'code.md')).text();
      const parsed = parseFrontmatter(raw).data as { rules: Array<{ id: string; reason: string }> };
      expect(parsed.rules.map((rule) => rule.id)).toEqual(['no-internal-host', 'no-staging']);
      expect(parsed.rules[0]?.reason).toBe('updated reason');

      const bloated = `---\nrules:\n  - id: credential\n    pattern: ${JSON.stringify(DEFAULT_CODE.rules[0]!.pattern)}\n    regex: true\n    action: block_write\n    scope: note\n    reason: credential-like secret\n  - id: no-internal-host\n    pattern: internal-host\n    regex: false\n    action: block_write\n    scope: note\n    reason: old\n---\nKeep guidance.\n`;
      await writeFile(join(homeDir, storeRoot, 'code.md'), bloated, 'utf8');
      await proposeRule(homeDir, storeRoot, {
        id: 'third-rule',
        pattern: 'third',
        regex: false,
        action: 'pin',
        scope: 'atom',
        reason: 'third',
      });
      await approveProposal(homeDir, storeRoot, 0, DEFAULT_CODE);
      const cleaned = parseFrontmatter(await Bun.file(join(homeDir, storeRoot, 'code.md')).text())
        .data as { rules: Array<{ id: string }> };
      expect(cleaned.rules.map((rule) => rule.id)).toEqual(['no-internal-host', 'third-rule']);
    } finally {
      await rm(homeDir, { recursive: true, force: true });
    }
  });

  it('rejects unsafe or invalid regex proposals without modifying code.md', async () => {
    const homeDir = await mkdtemp(join(os.tmpdir(), 'associative-approval-regex-'));
    const storeRoot = 'associative-memory';
    try {
      await proposeRule(homeDir, storeRoot, {
        id: 'redos',
        pattern: '(a+)+$',
        regex: true,
        action: 'block_write',
        scope: 'note',
        reason: 'unsafe',
      });
      await expect(approveProposal(homeDir, storeRoot, 0, DEFAULT_CODE)).rejects.toThrow(/regex/i);
      await proposeRule(homeDir, storeRoot, {
        id: 'bad-bounds',
        pattern: 'a{5,2}',
        regex: true,
        action: 'block_write',
        scope: 'note',
        reason: 'invalid bounds',
      });
      await expect(approveProposal(homeDir, storeRoot, 1, DEFAULT_CODE)).rejects.toThrow(/regex/i);
      expect(await Bun.file(join(homeDir, storeRoot, 'code.md')).exists()).toBe(false);
    } finally {
      await rm(homeDir, { recursive: true, force: true });
    }
  });

  it('serializes concurrent proposeRule writes without losing proposals', async () => {
    const homeDir = await mkdtemp(join(os.tmpdir(), 'associative-approval-concurrent-'));
    const storeRoot = 'associative-memory';
    try {
      await Promise.all(
        Array.from({ length: 20 }, (_, i) =>
          proposeRule(homeDir, storeRoot, {
            ...PROPOSAL,
            id: `rule-${String(i)}`,
          }),
        ),
      );
      const lines = (await Bun.file(proposalsPath(homeDir, storeRoot)).text())
        .split('\n')
        .filter((line) => line.trim().length > 0);
      expect(lines).toHaveLength(20);
      const ids = new Set(lines.map((line) => (JSON.parse(line.replace(/^-\s*/, '')) as { id: string }).id));
      expect(ids.size).toBe(20);
    } finally {
      await rm(homeDir, { recursive: true, force: true });
    }
  });
});
