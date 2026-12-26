import { resolveExecutionForTest } from '#test/tools/fixtures/execute-tool';
import {
  sandboxToolVeto,
  type SandboxExecutionPolicy,
} from '#/workspace/sandbox/sandbox';
import { afterEach, describe, expect, it, mock } from 'bun:test';

import { getAgentToolContributions } from '#/agent/toolRegistry/toolContribution';
import { GITHUB_PROXY_SECTION, GITHUB_SECTION } from '#/agent/tools/github/configSection';
import {
  GITHUB_BASE_URL_ENV_VAR,
  GITHUB_TOKEN_ENV_VARS,
  githubEnvOverlay,
} from '#/agent/tools/github/envOverlay';
import { GITHUB_NO_TOKEN_ERROR } from '#/agent/tools/github/github-request';
import type { GitHubToolBase } from '#/agent/tools/github/github-tools';
import {
  GITHUB_MUTATING_TOOL_NAMES,
  GITHUB_READONLY_TOOL_NAMES,
  GITHUB_SPECS,
  makeGitHubToolCtor,
} from '#/agent/tools/github/github-tools';
import type { IConfigService } from '#/app/config/config';
import { getConfigSectionContributions } from '#/app/config/configSectionContributions';
import { getContributedFlags } from '#/app/flag/flagRegistry';
import { ToolAccesses } from '#/tool/toolContract';
import type { ExecutableToolContext } from '#test/harness/legacyTypes';

import { setGlobal, restoreGlobals } from '#test/helpers/stubs';

const EXPECTED_TOOL_COUNT = 38;
const EXPECTED_READONLY_COUNT = 26;
const EXPECTED_MUTATING_COUNT = 12;

function ctx(): ExecutableToolContext {
  return { turnId: 0, toolCallId: 'call_github', signal: new AbortController().signal };
}

function configStub(
  section: Record<string, unknown> | undefined,
  proxySection?: Record<string, unknown>,
): IConfigService {
  return {
    _serviceBrand: undefined,
    get: (domain: string) => {
      if (domain === GITHUB_SECTION) return section;
      if (domain === GITHUB_PROXY_SECTION) return proxySection;
      return undefined;
    },
  } as unknown as IConfigService;
}

function makeTool(
  name: string,
  deps?: {
    token?: string;
    baseUrl?: string;
    proxy?: Record<string, unknown>;
  },
): GitHubToolBase {
  const spec = GITHUB_SPECS.find((entry) => entry.name === name);
  if (spec === undefined) throw new Error(`no spec for ${name}`);
  const section: Record<string, unknown> = {};
  if (deps?.token !== undefined) section['token'] = deps.token;
  if (deps?.baseUrl !== undefined) section['baseUrl'] = deps.baseUrl;
  const config = configStub(Object.keys(section).length > 0 ? section : undefined, deps?.proxy);
  return new (makeGitHubToolCtor(spec))(config);
}

function mockFetch(response: Response): ReturnType<typeof mock> {
  const fetchImpl = mock().mockResolvedValue(response);
  setGlobal('fetch', fetchImpl);
  return fetchImpl;
}

function jsonResponse(body: unknown, status = 200, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json', ...headers },
  });
}

afterEach(() => {
  restoreGlobals();
});

describe('GitHub tool table', () => {
  it('registers all GitHub tools once', () => {
    const names = getAgentToolContributions()
      .filter((record) => record.options.name.startsWith('GitHub'))
      .map((record) => record.options.name);
    expect(names).toHaveLength(EXPECTED_TOOL_COUNT);
    expect(new Set(names).size).toBe(EXPECTED_TOOL_COUNT);
    expect(names).toEqual(GITHUB_SPECS.map((spec) => spec.name));
  });

  it('splits readonly and mutating tools like v1', () => {
    expect(GITHUB_READONLY_TOOL_NAMES).toHaveLength(EXPECTED_READONLY_COUNT);
    expect(GITHUB_MUTATING_TOOL_NAMES).toHaveLength(EXPECTED_MUTATING_COUNT);
    const all = [...GITHUB_READONLY_TOOL_NAMES, ...GITHUB_MUTATING_TOOL_NAMES];
    expect(new Set(all).size).toBe(EXPECTED_TOOL_COUNT);
    expect(all.toSorted()).toEqual(GITHUB_SPECS.map((spec) => spec.name).toSorted());
    expect(GITHUB_MUTATING_TOOL_NAMES.toSorted()).toEqual(
      [
        'GitHubCreateOrUpdateFile',
        'GitHubCreateBranch',
        'GitHubCreateCommit',
        'GitHubCreateIssue',
        'GitHubCreateTree',
        'GitHubUpdateIssue',
        'GitHubUpdateRef',
        'GitHubAddIssueComment',
        'GitHubCreatePR',
        'GitHubUpdatePR',
        'GitHubMergePR',
        'GitHubCreatePRReview',
      ].toSorted(),
    );
  });

  it('derives the sandbox side effect and repo mutation from the mutating flag', () => {
    for (const spec of GITHUB_SPECS) {
      const tool = makeTool(spec.name);
      const mutating = spec.mutating === true;
      expect({
        name: spec.name,
        sideEffect: tool.sideEffect,
        repoMutation: tool.repoMutation,
      }).toEqual({
        name: spec.name,
        sideEffect: mutating ? 'write' : 'read',
        repoMutation: mutating ? 'possible' : 'none',
      });
    }
    expect(makeTool('GitHubGetRepo').sideEffect).toBe('read');
    expect(makeTool('GitHubMergePR').sideEffect).toBe('write');
  });

  it('lets read-only GitHub tools through a read-only sandbox and vetoes mutations', () => {
    const policy = { mode: 'read-only' } as SandboxExecutionPolicy;
    const getter = makeTool('GitHubGetRepo');
    const merger = makeTool('GitHubMergePR');
    const lister = makeTool('GitHubListIssues');

    expect(
      sandboxToolVeto(policy, getter.name, getter.sideEffect, ToolAccesses.none()),
    ).toBeUndefined();
    expect(
      sandboxToolVeto(policy, lister.name, lister.sideEffect, ToolAccesses.none()),
    ).toBeUndefined();
    expect(
      sandboxToolVeto(policy, merger.name, merger.sideEffect, ToolAccesses.none()),
    ).toBeString();
  });

  it('gates activation on an available GitHub token', () => {
    const records = getAgentToolContributions().filter((record) =>
      record.options.name.startsWith('GitHub'),
    );
    expect(records.length).toBe(EXPECTED_TOOL_COUNT);
    for (const record of records) {
      expect(record.options.when).toBeDefined();
      const withToken = configStub({ token: 'ghp_t' });
      expect(record.options.when?.({ get: () => withToken } as never)).toBe(true);
      const withoutSection = configStub(undefined);
      expect(record.options.when?.({ get: () => withoutSection } as never)).toBe(false);
      const emptyToken = configStub({ token: '' });
      expect(record.options.when?.({ get: () => emptyToken } as never)).toBe(false);
    }
  });

  it('registers the [github] config section and is no longer an experimental flag', () => {
    expect(
      getConfigSectionContributions().some((section) => section.domain === GITHUB_SECTION),
    ).toBe(true);
    expect(getContributedFlags().some((flag) => flag.id === 'github_tools')).toBe(false);
  });
});

describe('GitHub tool execution', () => {
  it('rejects invalid arguments with the v1 error format', () => {
    const tool = makeTool('GitHubGetRepo');
    const execution = resolveExecutionForTest(tool, { owner: '' });

    expect(execution.isError).toBe(true);
    if (execution.isError !== true) return;
    expect(execution.output).toContain('Invalid arguments for GitHubGetRepo:');
  });

  it('builds the approval rule from the repo subject', () => {
    const tool = makeTool('GitHubGetRepo');
    const execution = resolveExecutionForTest(tool, { owner: 'octo', repo: 'hello' });

    if (execution.isError === true) throw new Error('expected runnable execution');
    expect(execution.approvalRule).toBe('GitHubGetRepo(octo/hello)');
    expect(execution.matchesRule?.('octo/hello')).toBe(true);
    expect(execution.matchesRule?.('other/repo')).toBe(false);
    expect(execution.matchesRule?.('octo/*')).toBe(true);
  });

  it('uses the search query as the subject for search tools', () => {
    const tool = makeTool('GitHubSearchCode');
    const execution = resolveExecutionForTest(tool, { q: 'repo:octo/hello language:ts' });

    if (execution.isError === true) throw new Error('expected runnable execution');
    expect(execution.approvalRule).toBe('GitHubSearchCode(repo:octo/hello language:ts)');
  });

  it('returns the response body and rate-limit note on success', async () => {
    const fetchImpl = mockFetch(
      jsonResponse({ full_name: 'octo/hello', stargazers_count: 3 }, 200, {
        'x-ratelimit-remaining': '4871',
      }),
    );
    const tool = makeTool('GitHubGetRepo', {
      token: 'ghp_t',
    });

    const execution = resolveExecutionForTest(tool, { owner: 'octo', repo: 'hello' });
    if (execution.isError === true) throw new Error('expected runnable execution');
    const result = await execution.execute(ctx());

    expect(result.isError).not.toBe(true);
    expect(result.output).toContain('"full_name":"octo/hello"');
    expect(result.output).toContain('(GitHub rate limit remaining: 4871)');
    const [url, init] = fetchImpl.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('https://api.github.com/repos/octo/hello');
    expect(init.headers).toMatchObject({ Authorization: 'Bearer ghp_t' });
  });

  it('formats API errors like v1 (error + status + body)', async () => {
    mockFetch(jsonResponse({ message: 'Not Found' }, 404));
    const tool = makeTool('GitHubGetRepo', {
      token: 'ghp_t',
    });

    const execution = resolveExecutionForTest(tool, { owner: 'octo', repo: 'missing' });
    if (execution.isError === true) throw new Error('expected runnable execution');
    const result = await execution.execute(ctx());

    expect(result.isError).toBe(true);
    expect(result.output).toBe('GitHub API error 404 (status 404)\n{"message":"Not Found"}');
  });

  it('returns the no-token error without a request', async () => {
    const fetchImpl = mockFetch(jsonResponse({}));
    const tool = makeTool('GitHubGetRepo');

    const execution = resolveExecutionForTest(tool, { owner: 'octo', repo: 'hello' });
    if (execution.isError === true) throw new Error('expected runnable execution');
    const result = await execution.execute(ctx());

    expect(result.isError).toBe(true);
    expect(result.output).toBe(GITHUB_NO_TOKEN_ERROR);
    expect(fetchImpl).not.toHaveBeenCalled();
  });

  it('sends the configured token and honors a custom base URL', async () => {
    const fetchImpl = mockFetch(jsonResponse({}));
    const tool = makeTool('GitHubGetRepo', {
      token: 'ghp_config',
      baseUrl: 'https://ghe.example.com/api/v3',
    });

    const execution = resolveExecutionForTest(tool, { owner: 'octo', repo: 'hello' });
    if (execution.isError === true) throw new Error('expected runnable execution');
    await execution.execute(ctx());

    const [url, init] = fetchImpl.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('https://ghe.example.com/api/v3/repos/octo/hello');
    expect(init.headers).toMatchObject({ Authorization: 'Bearer ghp_config' });
  });

  it('base64-encodes file content for GitHubCreateOrUpdateFile', async () => {
    const fetchImpl = mockFetch(jsonResponse({}));
    const tool = makeTool('GitHubCreateOrUpdateFile', {
      token: 'ghp_t',
    });

    const execution = resolveExecutionForTest(tool, {
      owner: 'octo',
      repo: 'hello',
      path: 'README.md',
      message: 'add readme',
      content: 'hello world',
      branch: 'main',
    });
    if (execution.isError === true) throw new Error('expected runnable execution');
    await execution.execute(ctx());

    const [url, init] = fetchImpl.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('https://api.github.com/repos/octo/hello/contents/README.md');
    expect(JSON.parse(init.body as string)).toEqual({
      message: 'add readme',
      content: Buffer.from('hello world', 'utf8').toString('base64'),
      branch: 'main',
      sha: undefined,
    });
  });

  it('resolves a ref with the Git Data URL shape', async () => {
    const fetchImpl = mockFetch(jsonResponse({ object: { sha: 'abc' } }));
    const tool = makeTool('GitHubGetRef', {
      token: 'ghp_t',
    });

    const execution = resolveExecutionForTest(tool, { owner: 'octo', repo: 'hello', ref: 'heads/main' });
    if (execution.isError === true) throw new Error('expected runnable execution');
    await execution.execute(ctx());

    const [url, init] = fetchImpl.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('https://api.github.com/repos/octo/hello/git/ref/heads/main');
    expect(init.method).toBe('GET');
  });

  it('creates trees and commits via the Git Data API', async () => {
    const fetchImpl = mockFetch(jsonResponse({}));
    const env = { token: 'ghp_t' };

    const tree = makeTool('GitHubCreateTree', env);
    const treeExecution = resolveExecutionForTest(tree, {
      owner: 'octo',
      repo: 'hello',
      baseTree: 'base_sha',
      tree: [{ path: 'README.md', content: 'hello world' }],
    });
    if (treeExecution.isError === true) throw new Error('expected runnable execution');
    await treeExecution.execute(ctx());

    const [treeUrl, treeInit] = fetchImpl.mock.calls[0] as [string, RequestInit];
    expect(treeUrl).toBe('https://api.github.com/repos/octo/hello/git/trees');
    expect(JSON.parse(treeInit.body as string)).toEqual({
      base_tree: 'base_sha',
      tree: [{ path: 'README.md', content: 'hello world' }],
    });

    const commit = makeTool('GitHubCreateCommit', env);
    const commitExecution = resolveExecutionForTest(commit, {
      owner: 'octo',
      repo: 'hello',
      message: 'add readme',
      tree: 'tree_sha',
      parents: ['parent_sha'],
    });
    if (commitExecution.isError === true) throw new Error('expected runnable execution');
    await commitExecution.execute(ctx());

    const [, commitInit] = fetchImpl.mock.calls[1] as [string, RequestInit];
    expect(JSON.parse(commitInit.body as string)).toEqual({
      message: 'add readme',
      tree: 'tree_sha',
      parents: ['parent_sha'],
    });
  });

  it('updates refs and creates branches via the Git Data API', async () => {
    const fetchImpl = mockFetch(jsonResponse({}));
    const env = { token: 'ghp_t' };

    const update = makeTool('GitHubUpdateRef', env);
    const updateExecution = resolveExecutionForTest(update, {
      owner: 'octo',
      repo: 'hello',
      ref: 'heads/main',
      sha: 'new_sha',
      force: true,
    });
    if (updateExecution.isError === true) throw new Error('expected runnable execution');
    await updateExecution.execute(ctx());

    const [updateUrl, updateInit] = fetchImpl.mock.calls[0] as [string, RequestInit];
    expect(updateUrl).toBe('https://api.github.com/repos/octo/hello/git/refs/heads/main');
    expect(updateInit.method).toBe('PATCH');
    expect(JSON.parse(updateInit.body as string)).toEqual({ sha: 'new_sha', force: true });

    const branch = makeTool('GitHubCreateBranch', env);
    const branchExecution = resolveExecutionForTest(branch, {
      owner: 'octo',
      repo: 'hello',
      branch: 'feature',
      sha: 'new_sha',
    });
    if (branchExecution.isError === true) throw new Error('expected runnable execution');
    await branchExecution.execute(ctx());

    const [branchUrl, branchInit] = fetchImpl.mock.calls[1] as [string, RequestInit];
    expect(branchUrl).toBe('https://api.github.com/repos/octo/hello/git/refs');
    expect(branchInit.method).toBe('POST');
    expect(JSON.parse(branchInit.body as string)).toEqual({
      ref: 'refs/heads/feature',
      sha: 'new_sha',
    });
  });

  it('sends the diff accept header for GitHubGetPRDiff', async () => {
    const fetchImpl = mockFetch(new Response('diff --git a/x b/x', { status: 200 }));
    const tool = makeTool('GitHubGetPRDiff', {
      token: 'ghp_t',
    });

    const execution = resolveExecutionForTest(tool, { owner: 'octo', repo: 'hello', pullNumber: 1 });
    if (execution.isError === true) throw new Error('expected runnable execution');
    await execution.execute(ctx());

    const [, init] = fetchImpl.mock.calls[0] as [string, RequestInit];
    expect(init.headers).toMatchObject({ Accept: 'application/vnd.github.diff' });
    expect(init.method).toBe('GET');
  });

  it('emits "(empty response)" for an empty success body', async () => {
    mockFetch(new Response('', { status: 200 }));
    const tool = makeTool('GitHubGetMe', {
      token: 'ghp_t',
    });

    const execution = resolveExecutionForTest(tool, {});
    if (execution.isError === true) throw new Error('expected runnable execution');
    const result = await execution.execute(ctx());

    expect(result.output).toBe('(empty response)');
  });
});

describe('GitHub response shaping', () => {
  function issuePayload(count: number): Record<string, unknown>[] {
    return Array.from({ length: count }, (_, index) => ({
      url: `https://api.github.com/repos/octo/hello/issues/${String(index + 1)}`,
      repository_url: 'https://api.github.com/repos/octo/hello',
      labels_url: 'https://api.github.com/repos/octo/hello/issues/1/labels{/name}',
      node_id: 'MDU6SXNzdWUx',
      number: index + 1,
      title: `Issue ${String(index + 1)}`,
      user: { login: 'octo', id: 1, avatar_url: 'https://example.test/a.png' },
      labels: [{ id: 1, name: 'bug', color: 'f00' }],
      state: 'open',
      locked: false,
      assignees: [],
      milestone: null,
      comments: 2,
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-02T00:00:00Z',
      body: 'x'.repeat(2000),
      reactions: { total_count: 1, '+1': 1 },
      active_lock_reason: null,
    }));
  }

  async function run(
    name: string,
    args: Record<string, unknown>,
  ): Promise<{ output: string; isError: boolean | undefined }> {
    const tool = makeTool(name, { token: 'ghp_t' });
    const execution = resolveExecutionForTest(tool, { owner: 'octo', repo: 'hello', ...args });
    if (execution.isError === true) throw new Error(`unexpected args error for ${name}`);
    const result = await execution.execute(ctx());
    const output = typeof result.output === 'string' ? result.output : JSON.stringify(result.output);
    return { output, isError: result.isError };
  }

  it('projects an issue list into one compact line per issue', async () => {
    const payload = issuePayload(30);
    mockFetch(
      jsonResponse(payload, 200, {
        link: '<https://api.github.com/repos/octo/hello/issues?page=2>; rel="next"',
      }),
    );

    const result = await run('GitHubListIssues', {});
    const lines = result.output.split('\n');

    expect(result.isError).not.toBe(true);
    expect(lines[0]).toBe('{"items":30,"has_more":true}');
    expect(lines[1]).toContain('"number":1');
    expect(lines[1]).toContain('"labels":["bug"]');
    expect(JSON.stringify(payload).length / result.output.length).toBeGreaterThan(10);
    expect(result.output).not.toContain('node_id');
    expect(result.output).not.toContain('"body"');
  });

  it('decodes a base64 file into readable text', async () => {
    const text = '# Hello\n\nThis is the readme.\n';
    mockFetch(
      jsonResponse({
        type: 'file',
        encoding: 'base64',
        path: 'README.md',
        sha: 'abc123',
        size: text.length,
        content: Buffer.from(text, 'utf8').toString('base64'),
      }),
    );

    const result = await run('GitHubGetFileContents', { path: 'README.md' });

    expect(result.output).toContain('"path":"README.md"');
    expect(result.output).toContain('# Hello\n\nThis is the readme.');
    expect(result.output).not.toContain('eyJIZWxsbyI');
  });

  it('refuses to decode a binary file and reports its size', async () => {
    mockFetch(
      jsonResponse({
        type: 'file',
        encoding: 'base64',
        path: 'logo.png',
        sha: 'def456',
        size: 3,
        content: Buffer.from(new Uint8Array([0, 1, 2])).toString('base64'),
      }),
    );

    const result = await run('GitHubGetFileContents', { path: 'logo.png' });

    expect(result.output).toContain('"binary":true');
    expect(result.output).toContain('contents not shown');
  });

  it('lists a repo tree as paths without per-entry shas', async () => {
    const fetchImpl = mockFetch(
      jsonResponse({
        sha: 'tree-sha',
        truncated: false,
        tree: [
          { path: 'src', type: 'tree', sha: 't1' },
          { path: 'src/index.ts', type: 'blob', size: 120, sha: 'b1' },
        ],
      }),
    );

    const result = await run('GitHubGetRepoTree', { treeSha: 'main' });

    expect(result.output.split('\n')[0]).toBe('{"entries":2,"shown":2,"sha":"tree-sha"}');
    expect(result.output).toContain('{"path":"src","type":"tree"}');
    expect(result.output).toContain('{"path":"src/index.ts","type":"blob","size":120}');
    expect(result.output).not.toContain('b1');
    const [url] = fetchImpl.mock.calls[0] as [string];
    expect(url).toBe('https://api.github.com/repos/octo/hello/git/trees/main?recursive=1');
  });

  it('projects pull request commits', async () => {
    mockFetch(
      jsonResponse([
        {
          sha: 'abc123',
          commit: {
            message: 'fix: handle empty input\n\nBody text',
            author: { name: 'Octo', date: '2026-01-01T00:00:00Z' },
          },
          html_url: 'https://github.com/octo/hello/commit/abc123',
        },
      ]),
    );

    const result = await run('GitHubListPRCommits', { pullNumber: 7 });

    expect(result.output.split('\n')[0]).toBe('{"items":1}');
    expect(result.output).toContain('"message":"fix: handle empty input"');
    expect(result.output).toContain('"author":"Octo"');
  });

  it('projects check runs and workflow jobs from their wrapper objects', async () => {
    mockFetch(
      jsonResponse({
        total_count: 1,
        check_runs: [
          {
            name: 'ci',
            status: 'completed',
            conclusion: 'success',
            started_at: '2026-01-01T00:00:00Z',
            html_url: 'https://github.com/octo/hello/runs/1',
          },
        ],
      }),
    );
    const checks = await run('GitHubGetCheckRuns', { ref: 'main' });
    expect(checks.output.split('\n')[0]).toBe('{"items":1,"total":1}');
    expect(checks.output).toContain('"conclusion":"success"');

    mockFetch(
      jsonResponse({
        total_count: 1,
        jobs: [
          {
            id: 9,
            name: 'build',
            status: 'completed',
            conclusion: 'failure',
            started_at: '2026-01-01T00:00:00Z',
            html_url: 'https://github.com/octo/hello/runs/9',
          },
        ],
      }),
    );
    const jobs = await run('GitHubListWorkflowRunJobs', { runId: 42 });
    expect(jobs.output).toContain('{"id":9,"name":"build","status":"completed","conclusion":"failure"');
  });

  it('truncates an oversized diff instead of failing the call', async () => {
    mockFetch(new Response('a'.repeat(300_000), { status: 200 }));

    const result = await run('GitHubGetPRDiff', { pullNumber: 7 });

    expect(result.isError).not.toBe(true);
    expect(result.output).toContain('[...truncated');
    expect(result.output.length).toBeLessThan(250_000);
  });

  it('shapes wrapped workflow runs and preserves has_more on paginated lists', async () => {
    mockFetch(
      jsonResponse(
        {
          total_count: 15,
          workflow_runs: [
            {
              id: 77,
              name: 'CI',
              status: 'completed',
              conclusion: 'success',
              head_branch: 'main',
              run_number: 12,
              created_at: '2026-01-01T00:00:00Z',
              html_url: 'https://github.com/octo/hello/actions/runs/77',
              repository: { huge: 'noise' },
            },
          ],
        },
        200,
        { link: '<https://api.github.com/repos/octo/hello/actions/runs?page=2>; rel="next"' },
      ),
    );
    const runs = await run('GitHubListWorkflowRuns', {});
    expect(runs.output.split('\n')[0]).toBe('{"items":1,"total":15,"has_more":true}');
    expect(runs.output).toContain('"name":"CI"');
    expect(runs.output).not.toContain('huge');

    mockFetch(
      jsonResponse(
        [{ name: 'main', commit: { sha: 'abc' }, protected: true, _links: { self: 'x' } }],
        200,
        { link: '<https://api.github.com/repos/octo/hello/branches?page=2>; rel="next"' },
      ),
    );
    const branches = await run('GitHubListBranches', {});
    expect(branches.output.split('\n')[0]).toBe('{"items":1,"has_more":true}');
    expect(branches.output).not.toContain('_links');

    mockFetch(
      jsonResponse(
        [
          {
            sha: 'def',
            commit: { message: 'init', author: { name: 'A', date: '2026-01-01T00:00:00Z' } },
            html_url: 'https://github.com/octo/hello/commit/def',
          },
        ],
        200,
        { link: '<https://api.github.com/repos/octo/hello/commits?page=2>; rel="next"' },
      ),
    );
    const commits = await run('GitHubListCommits', {});
    expect(commits.output.split('\n')[0]).toBe('{"items":1,"has_more":true}');
  });

  it('sends text-match accept header for GitHubSearchCode and projects fragments', async () => {
    const fetchImpl = mockFetch(
      jsonResponse({
        total_count: 1,
        items: [
          {
            path: 'src/app.ts',
            repository: { full_name: 'octo/hello' },
            html_url: 'https://github.com/octo/hello/blob/main/src/app.ts',
            text_matches: [{ fragment: 'export function main()' }],
          },
        ],
      }),
    );

    const tool = makeTool('GitHubSearchCode', { token: 'ghp_t' });
    const execution = resolveExecutionForTest(tool, { q: 'repo:octo/hello main' });
    if (execution.isError === true) throw new Error('unexpected args error');
    const result = await execution.execute(ctx());

    const [, init] = fetchImpl.mock.calls[0] as [string, RequestInit];
    expect(init.headers).toMatchObject({ Accept: 'application/vnd.github.text-match+json' });
    expect(result.output).toContain('"fragment":"export function main()"');
  });

  it('compacts repository and user metadata while preserving key fields', async () => {
    mockFetch(
      jsonResponse({
        full_name: 'octo/hello',
        description: 'Sample repo',
        default_branch: 'main',
        stargazers_count: 42,
        license: { spdx_id: 'MIT' },
        forks_url: 'https://api.github.com/repos/octo/hello/forks',
        keys_url: 'https://api.github.com/repos/octo/hello/keys',
      }),
    );
    const repoResult = await run('GitHubGetRepo', {});
    expect(repoResult.output).toContain('"full_name":"octo/hello"');
    expect(repoResult.output).toContain('"license":"MIT"');
    expect(repoResult.output).not.toContain('forks_url');

    mockFetch(
      jsonResponse({
        login: 'octocat',
        name: 'The Octocat',
        public_repos: 8,
        followers_url: 'https://api.github.com/users/octocat/followers',
      }),
    );
    const meTool = makeTool('GitHubGetMe', { token: 'ghp_t' });
    const meExec = resolveExecutionForTest(meTool, {});
    if (meExec.isError === true) throw new Error('unexpected args error');
    const meResult = await meExec.execute(ctx());
    expect(meResult.output).toContain('"login":"octocat"');
    expect(meResult.output).not.toContain('followers_url');
  });

  it('URL-encodes owner, repo, ref, and path segments while documenting decoded file content', async () => {
    const fileTool = makeTool('GitHubGetFileContents', { token: 'ghp_t' });
    expect(fileTool.description).not.toContain('base64-encoded');

    const fetchImpl = mockFetch(jsonResponse({ path: 'docs/my file#1.md', type: 'file' }));
    const fileExec = resolveExecutionForTest(fileTool, {
      owner: 'octo org',
      repo: 'hello world',
      path: '/docs/my file#1.md',
    });
    if (fileExec.isError === true) throw new Error('unexpected args error');
    await fileExec.execute(ctx());
    expect((fetchImpl.mock.calls[0] as [string])[0]).toBe(
      'https://api.github.com/repos/octo%20org/hello%20world/contents/docs/my%20file%231.md',
    );

    const checkRunsFetch = mockFetch(jsonResponse({ total_count: 0, check_runs: [] }));
    const checkTool = makeTool('GitHubGetCheckRuns', { token: 'ghp_t' });
    const checkExec = resolveExecutionForTest(checkTool, {
      owner: 'octo',
      repo: 'hello',
      ref: 'feat/a b',
    });
    if (checkExec.isError === true) throw new Error('unexpected args error');
    await checkExec.execute(ctx());
    expect((checkRunsFetch.mock.calls[0] as [string])[0]).toBe(
      'https://api.github.com/repos/octo/hello/commits/feat%2Fa%20b/check-runs',
    );
  });

  it('routes built GitHub tools through [github_proxy] when configured', async () => {
    const seen: string[] = [];
    const proxy = Bun.serve({
      port: 0,
      hostname: '127.0.0.1',
      fetch: (request) => {
        seen.push(`${request.method} ${new URL(request.url).href}`);
        return jsonResponse({ full_name: 'octo/proxied', forks_url: 'ignored' });
      },
    });
    const port = proxy.port;
    if (port === undefined) throw new Error('proxy failed to bind');

    try {
      const tool = makeTool('GitHubGetRepo', {
        token: 'ghp_t',
        baseUrl: 'http://gh-proxy-test.invalid/api/v3',
        proxy: {
          proxy: `http://127.0.0.1:${String(port)}`,
          domains: ['gh-proxy-test.invalid'],
          fallback: false,
        },
      });
      const execution = resolveExecutionForTest(tool, { owner: 'octo', repo: 'proxied' });
      if (execution.isError === true) throw new Error('unexpected args error');
      const result = await execution.execute(ctx());

      expect(result.isError).not.toBe(true);
      expect(result.output).toContain('"full_name":"octo/proxied"');
      expect(seen.some((entry) => entry.includes('gh-proxy-test.invalid/api/v3/repos/octo/proxied'))).toBe(
        true,
      );
    } finally {
      await proxy.stop(true);
    }
  });

  it('includes the rate-limit reset time when an API error exhausts the quota', async () => {
    mockFetch(
      jsonResponse({ message: 'API rate limit exceeded' }, 403, {
        'x-ratelimit-remaining': '0',
        'x-ratelimit-reset': '1700000000',
      }),
    );

    const result = await run('GitHubGetRepo', {});

    expect(result.isError).toBe(true);
    expect(result.output).toContain('rate limit resets at 2023-11-14T22:13:20.000Z');
  });

  it('supports root directory listing and ref/branch prefix normalization', async () => {
    const rootFetch = mockFetch(
      jsonResponse([{ name: 'README.md', path: 'README.md', type: 'file', size: 10, sha: 's1' }]),
    );
    const fileTool = makeTool('GitHubGetFileContents', { token: 'ghp_t' });
    const rootExec = resolveExecutionForTest(fileTool, { owner: 'octo', repo: 'hello' });
    if (rootExec.isError === true) throw new Error('unexpected args error');
    const rootRes = await rootExec.execute(ctx());
    expect(rootRes.output).toContain('"name":"README.md"');
    expect((rootFetch.mock.calls[0] as [string])[0]).toBe(
      'https://api.github.com/repos/octo/hello/contents',
    );

    const slashExec = resolveExecutionForTest(fileTool, { owner: 'octo', repo: 'hello', path: '/' });
    if (slashExec.isError === true) throw new Error('unexpected args error');
    await slashExec.execute(ctx());
    expect((rootFetch.mock.calls[1] as [string])[0]).toBe(
      'https://api.github.com/repos/octo/hello/contents',
    );

    const refFetch = mockFetch(jsonResponse({ ref: 'refs/heads/main', object: { sha: 'abc' } }));
    const getRef = makeTool('GitHubGetRef', { token: 'ghp_t' });
    const refExec = resolveExecutionForTest(getRef, {
      owner: 'octo',
      repo: 'hello',
      ref: 'refs/heads/main',
    });
    if (refExec.isError === true) throw new Error('unexpected args error');
    await refExec.execute(ctx());
    expect((refFetch.mock.calls[0] as [string])[0]).toBe(
      'https://api.github.com/repos/octo/hello/git/ref/heads/main',
    );

    const branchFetch = mockFetch(jsonResponse({ ref: 'refs/heads/feat' }));
    const createBranch = makeTool('GitHubCreateBranch', { token: 'ghp_t' });
    const branchExec = resolveExecutionForTest(createBranch, {
      owner: 'octo',
      repo: 'hello',
      branch: 'refs/heads/feat',
      sha: 'abc',
    });
    if (branchExec.isError === true) throw new Error('unexpected args error');
    await branchExec.execute(ctx());
    const [, branchInit] = branchFetch.mock.calls[0] as [string, RequestInit];
    expect(JSON.parse(branchInit.body as string)).toEqual({
      ref: 'refs/heads/feat',
      sha: 'abc',
    });
  });

  it('normalizes GHE repository_url and surfaces incomplete search results', async () => {
    mockFetch(
      jsonResponse({
        total_count: 100,
        incomplete_results: true,
        items: [
          {
            number: 5,
            title: 'GHE issue',
            state: 'open',
            repository_url: 'https://ghe.example.com/api/v3/repos/octo/hello',
            user: { login: 'octo' },
            comments: 0,
            updated_at: '2026-01-01T00:00:00Z',
            html_url: 'https://ghe.example.com/octo/hello/issues/5',
          },
        ],
      }),
    );

    const tool = makeTool('GitHubSearchIssues', { token: 'ghp_t' });
    const exec = resolveExecutionForTest(tool, { q: 'repo:octo/hello' });
    if (exec.isError === true) throw new Error('unexpected args error');
    const res = await exec.execute(ctx());
    const output = res.output;
    if (typeof output !== 'string') throw new Error('unexpected structured output');

    expect(output.split('\n')[0]).toBe('{"items":1,"total":100,"incomplete":true}');
    expect(output).toContain('"repo":"octo/hello"');
  });
});

describe('GitHub env overlay', () => {
  function applyOverlay(
    effective: Record<string, unknown>,
    env: Record<string, string | undefined>,
  ): readonly string[] {
    return githubEnvOverlay.apply(
      effective,
      (name) => env[name],
      (_domain, value) => value,
    );
  }

  it('fills the token from GITHUB_TOKEN', () => {
    const effective: Record<string, unknown> = {};
    const changed = applyOverlay(effective, { GITHUB_TOKEN: 'ghp_env' });
    expect(changed).toEqual([GITHUB_SECTION]);
    expect(effective[GITHUB_SECTION]).toEqual({ token: 'ghp_env' });
  });

  it('treats GH_TOKEN as an equal fallback, not a deprecated alias', () => {
    expect(GITHUB_TOKEN_ENV_VARS).toEqual(['GITHUB_TOKEN', 'GH_TOKEN']);
    const effective: Record<string, unknown> = {};
    applyOverlay(effective, { GH_TOKEN: 'gh_env' });
    expect(effective[GITHUB_SECTION]).toEqual({ token: 'gh_env' });
  });

  it('prefers GITHUB_TOKEN over GH_TOKEN', () => {
    const effective: Record<string, unknown> = {};
    applyOverlay(effective, { GITHUB_TOKEN: 'first', GH_TOKEN: 'second' });
    expect(effective[GITHUB_SECTION]).toMatchObject({ token: 'first' });
  });

  it('keeps an explicit config token over the environment', () => {
    const effective: Record<string, unknown> = { [GITHUB_SECTION]: { token: 'ghp_file' } };
    const changed = applyOverlay(effective, { GITHUB_TOKEN: 'ghp_env' });
    expect(changed).toEqual([]);
    expect(effective[GITHUB_SECTION]).toEqual({ token: 'ghp_file' });
  });

  it('fills the base URL from GITHUB_API_URL', () => {
    expect(GITHUB_BASE_URL_ENV_VAR).toBe('GITHUB_API_URL');
    const effective: Record<string, unknown> = {};
    applyOverlay(effective, { GITHUB_API_URL: 'https://ghe.example.com/api/v3' });
    expect(effective[GITHUB_SECTION]).toEqual({
      baseUrl: 'https://ghe.example.com/api/v3',
    });
  });

  it('reports no change when no GitHub env var is set', () => {
    const effective: Record<string, unknown> = {};
    expect(applyOverlay(effective, {})).toEqual([]);
    expect(effective[GITHUB_SECTION]).toBeUndefined();
  });

  it('strips env-sourced values so they never reach config.toml', () => {
    const stripped = githubEnvOverlay.strip?.(
      GITHUB_SECTION,
      { token: 'ghp_env', baseUrl: 'https://ghe.example.com/api/v3' },
      {},
    );
    expect(stripped).toEqual({});
  });

  it('keeps values the file itself declares', () => {
    const stripped = githubEnvOverlay.strip?.(
      GITHUB_SECTION,
      { token: 'ghp_file', baseUrl: 'https://ghe.example.com/api/v3' },
      { [GITHUB_SECTION]: { token: 'ghp_file' } },
    );
    expect(stripped).toEqual({ token: 'ghp_file' });
  });

  it('leaves other domains untouched', () => {
    expect(githubEnvOverlay.strip?.('models', { a: 1 }, {})).toEqual({ a: 1 });
  });
});
