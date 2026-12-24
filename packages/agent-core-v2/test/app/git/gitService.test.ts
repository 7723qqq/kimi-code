import { afterEach, beforeEach, describe, expect, it, spyOn } from 'bun:test';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { isAbsolute, basename, delimiter, join } from 'node:path';

import { normalize } from 'pathe';

import { DisposableStore } from '#/_base/di/lifecycle';
import { createServices, type TestInstantiationService } from '#/_base/di/test';
import { Event } from '#/_base/event';
import { IGitService } from '#/app/git/git';
import { GitService } from '#/app/git/gitService';
import { findGitWorkTree } from '#/app/git/workTree';
import { ErrorCodes } from '#/errors';
import { HostFileSystem } from '#/os/backends/node-local/hostFsService';
import { HostProcessService } from '#/os/backends/node-local/hostProcessService';
import { IHostFileSystem } from '#/os/interface/hostFileSystem';
import { IHostProcessService } from '#/os/interface/hostProcess';
import { IProjectInstanceManager, type WorkspaceInstanceChange } from '#/project/projectInstance/projectInstanceManager';
import { IEnvironmentService, type EnvironmentResolver } from '#/app/environment/environment';
import type { Environment } from '#/environment/environment';

function git(cwd: string, ...args: string[]): string {
  return execFileSync('git', args, {
    cwd,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'pipe'],
  })
    .toString()
    .trim();
}

describe('GitService', () => {
  let repo: string;
  let disposables: DisposableStore;
  let ix: TestInstantiationService;
  let service: IGitService;

  beforeEach(() => {
    repo = mkdtempSync(join(tmpdir(), 'git-service-'));
    git(repo, 'init');
    git(repo, 'config', 'user.email', 'test@example.com');
    git(repo, 'config', 'user.name', 'Test');
    git(repo, 'config', 'commit.gpgsign', 'false');
    disposables = new DisposableStore();
    const process = new HostProcessService();
    const environment = { process } as unknown as Environment;
    ix = createServices(disposables, {
      additionalServices: (reg) => {
        reg.define(IHostProcessService, HostProcessService);
        reg.define(IHostFileSystem, HostFileSystem);
        reg.definePartialInstance(IEnvironmentService, {
          _serviceBrand: undefined,
          inspect: () => environment,
          acquire: () => ({ environment, track: (resource) => resource, dispose: () => {} }),
          acquireWhenReady: async () => ({ environment, track: (resource) => resource, dispose: () => {} }),
        });
        reg.definePartialInstance(IProjectInstanceManager, {
          findByRoot: () => ({ id: 'workspace-1' }) as never,
          onDidChange: Event.None as Event<WorkspaceInstanceChange>,
        });
        reg.define(IGitService, GitService);
      },
    });
    service = ix.get(IGitService);
  });

  afterEach(() => {
    disposables.dispose();
    rmSync(repo, { recursive: true, force: true });
  });

  function commitAll(message: string): void {
    git(repo, 'add', '-A');
    git(repo, 'commit', '-m', message);
  }

  describe('status', () => {
    it('reports a clean tree', async () => {
      writeFileSync(join(repo, 'a.txt'), 'hello\n');
      commitAll('init');

      const result = await service.status(repo);
      expect(typeof result.branch).toBe('string');
      expect(result.entries).toEqual({});
      expect(result.additions).toBe(0);
      expect(result.deletions).toBe(0);
      expect(result.pullRequest).toBeNull();
    }, 15000);

    it('reports a modified file with numstat', async () => {
      writeFileSync(join(repo, 'a.txt'), 'line1\n');
      commitAll('init');
      writeFileSync(join(repo, 'a.txt'), 'line1\nline2\nline3\n');

      const result = await service.status(repo);
      expect(result.entries).toEqual({ 'a.txt': 'modified' });
      expect(result.additions).toBe(2);
      expect(result.deletions).toBe(0);
    });

    it('restricts entries to the path filter', async () => {
      writeFileSync(join(repo, 'a.txt'), 'a\n');
      writeFileSync(join(repo, 'b.txt'), 'b\n');
      commitAll('init');
      writeFileSync(join(repo, 'a.txt'), 'a2\n');
      writeFileSync(join(repo, 'b.txt'), 'b2\n');

      const result = await service.status(repo, { pathFilter: new Set(['a.txt']) });
      expect(result.entries).toEqual({ 'a.txt': 'modified' });
    });

    it('reports a non-ASCII path without quoting', async () => {
      const name = 'output/2026-08-31-bilibili-BV175t86pEre-26.8.31-总能等到回踩的.md';
      mkdirSync(join(repo, 'output'), { recursive: true });
      writeFileSync(join(repo, name), 'line1\n');
      commitAll('init');
      writeFileSync(join(repo, name), 'line1\nline2\n');

      const result = await service.status(repo);
      expect(result.entries).toEqual({ [name]: 'modified' });
    });

    it('reports the new path of a non-ASCII rename', async () => {
      writeFileSync(join(repo, '旧名字.md'), 'line1\n');
      commitAll('init');
      git(repo, 'mv', '旧名字.md', '新名字.md');

      const result = await service.status(repo);
      expect(result.entries).toEqual({ '新名字.md': 'renamed' });
    });

    it('throws FS_GIT_UNAVAILABLE when not a repo or inside its .git directory', async () => {
      const notRepo = mkdtempSync(join(tmpdir(), 'not-repo-'));
      try {
        await expect(service.status(notRepo)).rejects.toMatchObject({
          code: ErrorCodes.FS_GIT_UNAVAILABLE,
        });
        await expect(service.status(join(repo, '.git'))).rejects.toMatchObject({
          code: ErrorCodes.FS_GIT_UNAVAILABLE,
        });
      } finally {
        rmSync(notRepo, { recursive: true, force: true });
      }
    });

    it('reports the seven-character head commit, upstream and detached state from porcelain v2 headers', async () => {
      writeFileSync(join(repo, 'a.txt'), 'hello\n');
      commitAll('init');
      const head = git(repo, 'rev-parse', 'HEAD').slice(0, 7);
      expect(await service.status(repo, { includePullRequest: false })).toMatchObject({
        head,
        detached: false,
      });
      git(repo, 'checkout', '-q', '--detach');
      const detached = await service.status(repo, { includePullRequest: false });
      expect(detached).toMatchObject({ branch: '', detached: true, head });
      expect(detached.upstream).toBeUndefined();
    });

    it('does not pass -- . when scopeToCwd is requested at the work tree root', async () => {
      writeFileSync(join(repo, 'a.txt'), 'hello\n');
      commitAll('init');
      writeFileSync(join(repo, 'a.txt'), 'changed\n');
      const spawn = spyOn(HostProcessService.prototype, 'spawn');
      try {
        const scoped = await service.status(repo, { scopeToCwd: true, includePullRequest: false });
        expect(scoped.entries).toEqual({ 'a.txt': 'modified' });
        const statusCall = spawn.mock.calls.find(([, args]) => args?.[0] === 'status');
        expect(statusCall?.[1]).not.toContain('--');
      } finally {
        spawn.mockRestore();
      }
    });

    it('spawns git through its resolved PATH entry and never one inside the working directory', async () => {
      writeFileSync(join(repo, 'a.txt'), 'hello\n');
      commitAll('init');
      const spawn = spyOn(HostProcessService.prototype, 'spawn');

      await service.status(repo);
      expect(spawn.mock.calls.every(([command]) => isAbsolute(command))).toBe(true);

      const planted = join(repo, 'bin');
      mkdirSync(planted);
      writeFileSync(join(planted, 'git'), '#!/bin/sh\nexit 0\n', { mode: 0o755 });
      const originalPath = process.env['PATH'];
      process.env['PATH'] = planted;
      spawn.mockClear();
      try {
        await expect(service.status(repo)).rejects.toMatchObject({
          code: ErrorCodes.FS_GIT_UNAVAILABLE,
        });
        expect(spawn).not.toHaveBeenCalled();
      } finally {
        if (originalPath === undefined) delete process.env['PATH'];
        else process.env['PATH'] = originalPath;
        spawn.mockRestore();
      }
    }, 15000);
  });

  describe('diff', () => {
    it('returns the unified diff for a tracked modified file', async () => {
      writeFileSync(join(repo, 'a.txt'), 'old\n');
      commitAll('init');
      writeFileSync(join(repo, 'a.txt'), 'new\n');

      const result = await service.diff(repo, 'a.txt', join(repo, 'a.txt'));
      expect(result.path).toBe('a.txt');
      expect(result.diff).toContain('+new');
      expect(result.diff).toContain('-old');
      expect(result.truncated).toBe(false);
    });

    it('returns an all-added diff for an untracked file', async () => {
      writeFileSync(join(repo, 'a.txt'), 'hello\n');
      commitAll('init');
      writeFileSync(join(repo, 'b.txt'), 'brand new\n');

      const result = await service.diff(repo, 'b.txt', join(repo, 'b.txt'));
      expect(result.diff).toContain('+brand new');
    });

    it('throws FS_PATH_NOT_FOUND for a missing path', async () => {
      writeFileSync(join(repo, 'a.txt'), 'hello\n');
      commitAll('init');

      await expect(
        service.diff(repo, 'missing.txt', join(repo, 'missing.txt')),
      ).rejects.toMatchObject({ code: ErrorCodes.FS_PATH_NOT_FOUND });
    });
  });

  describe('pullRequest', () => {
    it('re-reads the pull request after a branch switch and skips gh on a detached HEAD', async () => {
      writeFileSync(join(repo, 'a.txt'), 'hello\n');
      commitAll('init');
      const fakeBin = mkdtempSync(join(tmpdir(), 'fake-gh-'));
      writeFileSync(
        join(fakeBin, process.platform === 'win32' ? 'gh.cmd' : 'gh'),
        process.platform === 'win32'
          ? '@echo {"number":7,"url":"https://github.com/acme/repo/pull/7","state":"OPEN","isDraft":false}\r\n'
          : `#!/bin/sh\necho '{"number":7,"url":"https://github.com/acme/repo/pull/7","state":"OPEN","isDraft":false}'\n`,
        { mode: 0o755 },
      );
      const originalPath = process.env['PATH'];
      process.env['PATH'] = `${fakeBin}${delimiter}${originalPath ?? ''}`;
      const spawn = spyOn(HostProcessService.prototype, 'spawn');
      const ghCalls = (): number =>
        spawn.mock.calls.filter(
          ([command]) => basename(command).replace(/\.(cmd|exe|bat)$/i, '') === 'gh',
        ).length;
      try {
        await expect(service.pullRequest(repo)).resolves.toMatchObject({ number: 7 });
        await service.status(repo);
        expect(ghCalls()).toBe(1);

        git(repo, 'checkout', '-q', '-b', 'feature');
        await service.pullRequest(repo);
        expect(ghCalls()).toBe(2);

        git(repo, 'checkout', '-q', '--detach');
        await expect(service.pullRequest(repo)).resolves.toBeNull();
        await expect(service.status(repo)).resolves.toMatchObject({ branch: '', pullRequest: null });
        expect(ghCalls()).toBe(2);
      } finally {
        if (originalPath === undefined) delete process.env['PATH'];
        else process.env['PATH'] = originalPath;
        spawn.mockRestore();
        rmSync(fakeBin, { recursive: true, force: true });
      }
    }, 15000);

    it('shares in-flight git commands between concurrent status reads', async () => {
      writeFileSync(join(repo, 'a.txt'), 'one\n');
      commitAll('init');
      writeFileSync(join(repo, 'a.txt'), 'one\ntwo\n');
      writeFileSync(join(repo, 'new.txt'), 'fresh\n');
      const spawn = spyOn(HostProcessService.prototype, 'spawn');
      try {
        const [first, second] = await Promise.all([
          service.status(repo, { includePullRequest: false, includeUntracked: true }),
          service.status(repo, { includePullRequest: false, includeUntracked: true }),
        ]);
        expect(second).toEqual(first);
        const commands = spawn.mock.calls.map(([command, args = []]) =>
          [basename(command).replace(/\.(?:exe|cmd)$/i, ''), ...args].join(' '),
        );
        expect(commands.filter((line) => line === 'git status --porcelain=v2 --branch -z')).toHaveLength(1);
        expect(commands.filter((line) => line.startsWith('git diff-index -M --numstat HEAD --'))).toHaveLength(1);
        expect(commands.filter((line) => line.startsWith('git ls-files --others'))).toHaveLength(1);
      } finally {
        spawn.mockRestore();
      }
    }, 15000);
  });

  describe('process leases', () => {
    it('releases the environment lease when spawning the program fails', async () => {
      let acquired = 0;
      let released = 0;
      const environment = {
        process: {
          spawn: () => Promise.reject(new Error('spawn failed')),
        },
      } as unknown as Environment;
      const resolver = {
        _serviceBrand: undefined,
        acquire: () => {
          acquired += 1;
          return {
            environment,
            track: (resource: unknown) => resource,
            dispose: () => {
              released += 1;
            },
          };
        },
      } as unknown as EnvironmentResolver;
      const leaking = new GitService(resolver, new HostFileSystem());

      const outcome = await leaking.status(repo).then(
        () => {},
        (error: unknown) => error,
      );

      expect((outcome as { code?: string } | undefined)?.code).toBe(ErrorCodes.FS_GIT_UNAVAILABLE);
      expect(acquired).toBe(1);
      expect(released).toBe(1);
    });
  });

  describe('reads that run while the user works in the repository', () => {
    const touchBoth = (cwd: string): void => {
      for (const name of ['a.txt', 'b.txt']) {
        utimesSync(join(cwd, name), new Date('2020-01-01T00:00:00Z'), new Date('2020-01-01T00:00:00Z'));
      }
    };
    const editA = (cwd: string): void => {
      writeFileSync(join(cwd, 'a.txt'), 'hello\nworld\n');
      touchBoth(cwd);
    };
    const indexCases: ReadonlyArray<{
      readonly name: string;
      readonly prepare: (cwd: string) => void;
      readonly read: (cwd: string) => Promise<unknown>;
    }> = [
      { name: 'status of a tree whose files were only touched', prepare: touchBoth, read: (cwd) => service.status(cwd) },
      { name: 'status of a tree with an edited file', prepare: editA, read: (cwd) => service.status(cwd) },
      { name: 'diff of an edited file', prepare: editA, read: (cwd) => service.diff(cwd, 'a.txt', join(cwd, 'a.txt')) },
      { name: 'diff of a file that was only touched', prepare: touchBoth, read: (cwd) => service.diff(cwd, 'b.txt', join(cwd, 'b.txt')) },
    ];
    for (const indexCase of indexCases) {
      it(`${indexCase.name} leaves the index alone, so a git command the user runs at the same time cannot hit index.lock`, async () => {
        const originalLocks = process.env['GIT_OPTIONAL_LOCKS'];
        delete process.env['GIT_OPTIONAL_LOCKS'];
        try {
          writeFileSync(join(repo, 'a.txt'), 'hello\n');
          writeFileSync(join(repo, 'b.txt'), 'same\n');
          commitAll('init');
          indexCase.prepare(repo);
          const index = readFileSync(join(repo, '.git', 'index'));

          await indexCase.read(repo);

          expect(readFileSync(join(repo, '.git', 'index')).equals(index)).toBe(true);
        } finally {
          if (originalLocks === undefined) delete process.env['GIT_OPTIONAL_LOCKS'];
          else process.env['GIT_OPTIONAL_LOCKS'] = originalLocks;
        }
      });
    }

    it('counts the lines of a file edited, untouched and only touched the same way as git diff does', async () => {
      writeFileSync(join(repo, 'a.txt'), 'hello\n');
      writeFileSync(join(repo, 'b.txt'), 'same\n');
      commitAll('init');
      writeFileSync(join(repo, 'a.txt'), 'hello\nworld\n');
      utimesSync(join(repo, 'b.txt'), new Date('2020-01-01T00:00:00Z'), new Date('2020-01-01T00:00:00Z'));

      const status = await service.status(repo);
      const diff = await service.diff(repo, 'a.txt', join(repo, 'a.txt'));

      expect(status.entries).toEqual({ 'a.txt': 'modified' });
      expect({ additions: status.additions, deletions: status.deletions }).toEqual({ additions: 1, deletions: 0 });
      expect(diff.diff).toBe(git(repo, 'diff', '--no-color', 'HEAD', '--', 'a.txt') + '\n');
    });

    it('counts a renamed and edited file once, the way git diff pairs renames', async () => {
      writeFileSync(join(repo, 'old.txt'), Array.from({ length: 20 }, (_, i) => `line ${i}\n`).join(''));
      commitAll('init');
      git(repo, 'mv', 'old.txt', 'new.txt');
      writeFileSync(join(repo, 'new.txt'), `${readFileSync(join(repo, 'new.txt'), 'utf8')}line 20\n`);

      const status = await service.status(repo);

      expect({ additions: status.additions, deletions: status.deletions }).toEqual({ additions: 1, deletions: 0 });
    });
  });

  describe('currentBranch', () => {
    function commitInit(): void {
      writeFileSync(join(repo, 'a.txt'), 'hello\n');
      commitAll('init');
    }

    function linkInto(parent: string, target: string): string {
      const link = join(parent, 'alias');
      symlinkSync(target, link, 'junction');
      return link;
    }

    const branchCases = [
      {
        where: 'a branch whose name holds a slash',
        setup: (): [string, string] => {
          commitInit();
          git(repo, 'checkout', '-q', '-b', 'feature/x');
          return [repo, 'feature/x'];
        },
      },
      {
        where: 'a subdirectory',
        setup: (): [string, string] => {
          commitInit();
          mkdirSync(join(repo, 'sub'));
          return [join(repo, 'sub'), git(repo, 'symbolic-ref', '--short', 'HEAD')];
        },
      },
      {
        where: 'a repository without commits',
        setup: (): [string, string] => [repo, git(repo, 'symbolic-ref', '--short', 'HEAD')],
      },
      {
        where: 'a detached HEAD',
        setup: (): [string, string] => {
          commitInit();
          git(repo, 'checkout', '-q', '--detach');
          return [repo, ''];
        },
      },
      {
        where: 'a linked worktree',
        setup: (): [string, string] => {
          commitInit();
          const parent = mkdtempSync(join(tmpdir(), 'git-service-worktree-'));
          const worktree = join(parent, 'wt');
          git(repo, 'worktree', 'add', '-q', '-b', 'wt-branch', worktree);
          return [worktree, 'wt-branch'];
        },
      },
      {
        where: 'a symlink to a subdirectory',
        setup: (): [string, string] => {
          commitInit();
          mkdirSync(join(repo, 'sub'));
          const parent = mkdtempSync(join(tmpdir(), 'git-service-link-'));
          return [linkInto(parent, join(repo, 'sub')), git(repo, 'symbolic-ref', '--short', 'HEAD')];
        },
      },
      {
        where: 'a symlink placed inside another repository',
        setup: (): [string, string] => {
          commitInit();
          mkdirSync(join(repo, 'sub'));
          const outer = mkdtempSync(join(tmpdir(), 'git-service-outer-'));
          git(outer, 'init', '-q', '-b', 'outer-branch');
          return [linkInto(outer, join(repo, 'sub')), git(repo, 'symbolic-ref', '--short', 'HEAD')];
        },
      },
    ];
    for (const { where, setup } of branchCases) {
      it(`reads the branch of ${where} from HEAD the way git status reports it`, async () => {
        const [cwd, expected] = setup();
        try {
          await expect(service.currentBranch(cwd)).resolves.toBe(expected);
        } finally {
          if (where === 'a linked worktree') {
            git(repo, 'worktree', 'remove', '--force', cwd);
            rmSync(join(cwd, '..'), { recursive: true, force: true });
          } else if (where === 'a symlink to a subdirectory') {
            rmSync(join(cwd, '..'), { recursive: true, force: true });
          } else if (where === 'a symlink placed inside another repository') {
            rmSync(join(cwd, '..'), { recursive: true, force: true });
          }
        }
      });
    }

    it('reports no branch outside any repository', async () => {
      const outside = mkdtempSync(join(tmpdir(), 'git-service-outside-'));
      try {
        await expect(service.currentBranch(outside)).resolves.toBeNull();
      } finally {
        rmSync(outside, { recursive: true, force: true });
      }
    });

    it('reports no branch for a missing directory inside the repository', async () => {
      await expect(service.currentBranch(join(repo, 'gone'))).resolves.toBeNull();
    });

    it('reads the branch from HEAD without invoking git for a pull request lookup', async () => {
      writeFileSync(join(repo, 'a.txt'), 'hello\n');
      commitAll('init');
      const fakeBin = mkdtempSync(join(tmpdir(), 'fake-gh-'));
      writeFileSync(
        join(fakeBin, process.platform === 'win32' ? 'gh.cmd' : 'gh'),
        process.platform === 'win32'
          ? '@echo {"number":7,"url":"https://github.com/acme/repo/pull/7","state":"OPEN","isDraft":false}\r\n'
          : `#!/bin/sh\necho '{"number":7,"url":"https://github.com/acme/repo/pull/7","state":"OPEN","isDraft":false}'\n`,
        { mode: 0o755 },
      );
      const originalPath = process.env['PATH'];
      process.env['PATH'] = `${fakeBin}${delimiter}${originalPath ?? ''}`;
      const spawn = spyOn(HostProcessService.prototype, 'spawn');
      try {
        await expect(service.pullRequestLookup(repo)).resolves.toMatchObject({
          pullRequest: { number: 7 },
        });
        const commands = spawn.mock.calls.map(([command]) => basename(command).replace(/\.(cmd|exe|bat)$/i, ''));
        expect(commands).not.toContain('git');
        expect(commands).toContain('gh');
      } finally {
        if (originalPath === undefined) delete process.env['PATH'];
        else process.env['PATH'] = originalPath;
        spawn.mockRestore();
        rmSync(fakeBin, { recursive: true, force: true });
      }
    });
  });

  describe('findWorkTree', () => {
    it('finds the repo root from a nested subdirectory', async () => {
      mkdirSync(join(repo, 'a', 'b'), { recursive: true });

      const result = await service.findWorkTree(join(repo, 'a', 'b'));

      expect(result).toEqual({
        root: normalize(repo),
        dotGitPath: normalize(join(repo, '.git')),
        controlDirPath: normalize(join(repo, '.git')),
      });
    });

    it('returns null when no ancestor holds a .git entry', async () => {
      const plain = mkdtempSync(join(tmpdir(), 'git-service-plain-'));
      try {
        await expect(service.findWorkTree(plain)).resolves.toBeNull();
      } finally {
        rmSync(plain, { recursive: true, force: true });
      }
    });

    it('resolves an absolute gitdir pointer in a .git file', async () => {
      const wt = mkdtempSync(join(tmpdir(), 'git-service-wt-'));
      try {
        const control = join(repo, '.git', 'worktrees', 'wt');
        writeFileSync(join(wt, '.git'), `gitdir: ${control}\n`);

        const result = await service.findWorkTree(wt);

        expect(result?.root).toBe(normalize(wt));
        expect(result?.dotGitPath).toBe(normalize(join(wt, '.git')));
        expect(result?.controlDirPath).toBe(normalize(control));
      } finally {
        rmSync(wt, { recursive: true, force: true });
      }
    });

    it('resolves a relative gitdir pointer against the marker parent', async () => {
      const wt = mkdtempSync(join(tmpdir(), 'git-service-wt-'));
      try {
        writeFileSync(join(wt, '.git'), 'gitdir: ../gitdir-target\n');

        const result = await service.findWorkTree(wt);

        expect(result?.controlDirPath).toBe(normalize(join(wt, '..', 'gitdir-target')));
      } finally {
        rmSync(wt, { recursive: true, force: true });
      }
    });

    it('parses a BOM-prefixed gitdir pointer', async () => {
      const wt = mkdtempSync(join(tmpdir(), 'git-service-wt-'));
      try {
        writeFileSync(join(wt, '.git'), '\uFEFFgitdir: ../target\n');

        const result = await service.findWorkTree(wt);

        expect(result?.controlDirPath).toBe(normalize(join(wt, '..', 'target')));
      } finally {
        rmSync(wt, { recursive: true, force: true });
      }
    });

    it('skips a .git file without a gitdir pointer and keeps walking up', async () => {
      const inner = join(repo, 'inner');
      mkdirSync(inner, { recursive: true });
      writeFileSync(join(inner, '.git'), 'not a pointer\n');

      const result = await service.findWorkTree(inner);

      expect(result?.root).toBe(normalize(repo));
    });

    it('returns null for a relative cwd', async () => {
      await expect(findGitWorkTree(new HostFileSystem(), 'some/relative/path')).resolves.toBeNull();
    });
  });
});
