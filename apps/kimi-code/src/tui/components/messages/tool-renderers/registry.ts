/**
 * Tool result renderer registry.
 *
 * Each tool name maps to a `ResultRenderer` that turns the tool's
 * `ToolResultBlockData` into renderable Components. Tools without an
 * explicit entry fall through to `renderTruncated` (short output shown whole
 * when collapsed, otherwise its first line; full output on ctrl+o; errors
 * always previewed).
 *
 * Keep this dispatch flat — tool names live next to the renderer they
 * choose, so adding a new tool means appending one case.
 */

import { shouldRenderToolResultsAsMarkdown } from '#/tui/utils/markdown-options';

import { shellExecutionResultRenderer } from '../shell-execution';
import { advisorSummary } from './advisor';
import { CappedMarkdownComponent, isMarkdownFilePath, stripReadLineNumbers } from './capped-markdown';
import { goalSummary } from './goal';
import { parseReadMediaOutput, readMediaSummary } from './media';
import { preflightResultRenderer } from './preflight';
import { specSubmitResultRenderer } from './spec-submit';
import {
  fetchSummary,
  fileChangeSummary,
  githubSummary,
  globSummary,
  grepSummary,
  readSummary,
  proseSummary,
  thinkSummary,
  webSearchSummary,
} from './summary';
import { renderTruncated } from './truncated';
import type { ResultRenderer } from './types';
import { waitForSummary } from './wait-for';

/**
 * True when a tool has no dedicated renderer and falls back to the generic
 * truncated output (every MCP tool and any tool not listed below). Used to
 * decide whether subagent sub-tool output should be previewed the same way
 * the main agent previews it.
 */
export function isGenericToolResult(toolName: string): boolean {
  return pickResultRenderer(toolName) === renderTruncated;
}

// Mirror of the readonly GitHub tools (agent-core-v2 github-tools, mutating !== true).
// transcript-items.ts keeps the same list for folding profiles.
const GITHUB_READONLY_TOOLS: ReadonlySet<string> = new Set([
  'GitHubGetRepo',
  'GitHubListBranches',
  'GitHubListCommits',
  'GitHubGetCommit',
  'GitHubGetFileContents',
  'GitHubGetRef',
  'GitHubListIssues',
  'GitHubGetIssue',
  'GitHubListIssueComments',
  'GitHubListPRs',
  'GitHubGetPR',
  'GitHubGetPRDiff',
  'GitHubGetPRFiles',
  'GitHubListPRReviewComments',
  'GitHubSearchCode',
  'GitHubSearchRepos',
  'GitHubSearchIssues',
  'GitHubListWorkflowRuns',
  'GitHubGetRepoTree',
  'GitHubListPRCommits',
  'GitHubGetCheckRuns',
  'GitHubListWorkflowRunJobs',
  'GitHubGetWorkflowRun',
  'GitHubListReleases',
  'GitHubGetLatestRelease',
  'GitHubGetMe',
]);

const readResultRenderer: ResultRenderer = (toolCall, result, ctx) => {
  if (result.is_error !== true && parseReadMediaOutput(result.output) !== null) {
    return readMediaSummary(toolCall, result, ctx);
  }
  const path = typeof toolCall.args['path'] === 'string' ? toolCall.args['path'] : undefined;
  if (
    result.is_error !== true &&
    ctx.expanded &&
    shouldRenderToolResultsAsMarkdown() &&
    isMarkdownFilePath(path)
  ) {
    return [
      new CappedMarkdownComponent(
        stripReadLineNumbers(result.output),
        Number.MAX_SAFE_INTEGER,
      ),
    ];
  }
  return readSummary(toolCall, result, ctx);
};

export function pickResultRenderer(toolName: string): ResultRenderer {
  switch (toolName) {
    case 'Read':
      return readResultRenderer;
    case 'ReadMediaFile':
      return readMediaSummary;
    case 'Grep':
      return grepSummary;
    case 'Glob':
      return globSummary;
    case 'FetchURL':
      return fetchSummary;
    case 'WebSearch':
      return webSearchSummary;
    case 'Bash':
    case 'PowerShell':
      return shellExecutionResultRenderer;
    case 'Think':
      return thinkSummary;
    case 'Edit':
      return fileChangeSummary;
    case 'Write':
      return fileChangeSummary;
    case 'CreateGoal':
    case 'GetGoal':
    case 'SetGoalBudget':
    case 'UpdateGoal':
      return goalSummary;
    case 'WaitFor':
      return waitForSummary;
    case 'ExitSpecMode':
    case 'ExitPlanMode':
      return preflightResultRenderer;
    case 'SpecSubmitForReview':
      return specSubmitResultRenderer;
    case 'advisor':
      return advisorSummary;
    case 'Knowledge':
    case 'Memory':
      return proseSummary;
    default:
      return GITHUB_READONLY_TOOLS.has(toolName) ? githubSummary : renderTruncated;
  }
}

export type { ResultRenderer } from './types';
