import {
  type BashParseOptions,
  type BashParseResult,
  type BashSyntaxNode,
  normalizeBashCommandName,
} from '#/app/bashParser/bashParser';
import type {
  CommandApprovalSummary,
  CommandIntentAction,
  CommandRiskLevel,
} from './toolInputDisplay';

const SUMMARY_PARSE_OPTIONS: BashParseOptions = { timeoutMs: 500, maxNodes: 10_000 };
const MAX_NESTED_DEPTH = 4;
const MAX_TARGET_LENGTH = 48;

const RISK_RANK: Readonly<Record<CommandRiskLevel, number>> = {
  low: 1,
  medium: 2,
  high: 3,
};

const ACTION_RANK: Readonly<Record<CommandIntentAction, number>> = {
  fork_bomb: 24,
  disk_write: 23,
  system_power: 22,
  download_and_execute: 21,
  delete_recursive: 20,
  git_destructive: 19,
  git_push_force: 18,
  privilege_escalate: 17,
  dynamic: 16,
  unanalyzable: 15,
  change_permissions: 14,
  change_owner: 13,
  write_file: 12,
  delete: 11,
  move: 10,
  git_push: 9,
  git_commit: 8,
  install_packages: 7,
  download: 6,
  run_script: 5,
  copy: 4,
  build: 3,
  run_tests: 2,
  run_command: 1,
};

const PRIVILEGE_WRAPPERS: ReadonlySet<string> = new Set(['sudo', 'doas']);
const PRIVILEGE_VALUE_OPTIONS: ReadonlySet<string> = new Set([
  '-u',
  '--user',
  '-g',
  '--group',
  '-h',
  '--host',
  '-p',
  '--prompt',
  '-C',
  '--close-from',
  '-T',
  '--command-timeout',
  '-U',
  '--other-user',
  '-r',
  '--role',
  '-t',
  '--type',
]);

const LAUNCH_WRAPPERS: ReadonlySet<string> = new Set([
  'env',
  'command',
  'exec',
  'nohup',
  'builtin',
  'nice',
  'timeout',
  'xargs',
  'stdbuf',
]);

const WRAPPER_VALUE_OPTIONS: Readonly<Record<string, ReadonlySet<string>>> = {
  env: new Set(['-u', '--unset', '-C', '--chdir', '-S', '--split-string']),
  exec: new Set(['-a']),
  nice: new Set(['-n', '--adjustment']),
  timeout: new Set(['-s', '--signal', '-k', '--kill-after']),
  xargs: new Set([
    '-a',
    '--arg-file',
    '-d',
    '--delimiter',
    '-E',
    '-e',
    '--eof',
    '--eof-str',
    '-I',
    '-i',
    '--replace',
    '-L',
    '-l',
    '--max-lines',
    '-n',
    '--max-args',
    '-P',
    '--max-procs',
    '-s',
    '--max-chars',
    '--process-slot-var',
  ]),
  stdbuf: new Set(['-i', '--input', '-o', '--output', '-e', '--error']),
};

const NO_VALUE_OPTIONS: ReadonlySet<string> = new Set();

const NESTED_SHELLS: ReadonlySet<string> = new Set(['sh', 'bash', 'dash', 'zsh', 'ksh', 'ash']);
const NESTED_SHELL_VALUE_OPTIONS: ReadonlySet<string> = new Set([
  '-o',
  '+o',
  '-O',
  '+O',
  '--init-file',
  '--rcfile',
]);

const SCRIPT_INTERPRETERS: ReadonlySet<string> = new Set([
  'sh',
  'bash',
  'dash',
  'zsh',
  'ksh',
  'ash',
  'python',
  'python3',
  'node',
  'bun',
  'deno',
  'perl',
  'ruby',
]);

const DOWNLOAD_COMMANDS: ReadonlySet<string> = new Set(['curl', 'wget']);
const FIND_EXEC_ACTIONS: ReadonlySet<string> = new Set([
  '-exec',
  '-execdir',
  '-ok',
  '-okdir',
]);

const SYSTEM_POWER_COMMANDS: ReadonlySet<string> = new Set([
  'shutdown',
  'halt',
  'poweroff',
  'reboot',
  'restart-computer',
  'stop-computer',
]);

const DISK_WRITE_COMMANDS: ReadonlySet<string> = new Set([
  'mkfs',
  'wipefs',
  'format',
  'diskpart',
  'bcdedit',
  'format-volume',
  'clear-disk',
  'initialize-disk',
  'remove-partition',
  'resize-partition',
  'set-disk',
]);

const DD_SAFE_DEVICE_TARGETS: ReadonlySet<string> = new Set([
  '/dev/null',
  '/dev/zero',
  '/dev/full',
  '/dev/random',
  '/dev/urandom',
  '/dev/stdin',
  '/dev/stdout',
  '/dev/stderr',
]);

const SYSTEMCTL_POWER_SUBCOMMANDS: ReadonlySet<string> = new Set([
  'poweroff',
  'reboot',
  'halt',
  'kexec',
]);

const SYSTEMCTL_VALUE_OPTIONS: ReadonlySet<string> = new Set(['-H', '--host', '-M', '--machine']);

const SKIPPED_COMMAND_CHILDREN: ReadonlySet<string> = new Set([
  'variable_assignment',
  'file_redirect',
  'heredoc_redirect',
]);

const OUTPUT_REDIRECT_OPERATORS: ReadonlySet<string> = new Set([
  '>',
  '>>',
  '>|',
  '&>',
  '&>>',
]);

const RAW_DEVICE_RE = /^(?:\/dev\/(?:sd|nvme|disk|hd|loop|mapper)|\\\\[.?]\\(?:physicaldrive|volume|harddisk))/i;
const PERSISTENCE_TARGET_RE = /(?:^|[/\\])(?:\.(?:bashrc|zshrc|profile|bash_profile|bash_login|zprofile)|authorized_keys|(?:microsoft\.powershell_)?profile\.ps1)$|^\$profile$/i;
const FORK_BOMB_RE = /:\s*\(\s*\)\s*\{\s*:\s*\|\s*:\s*&\s*\}\s*;?\s*:/;
const JS_PACKAGE_MANAGERS: ReadonlySet<string> = new Set(['npm', 'pnpm', 'yarn', 'bun']);
const JS_INSTALL_SUBCOMMANDS: ReadonlySet<string> = new Set([
  'install',
  'i',
  'add',
  'remove',
  'rm',
  'uninstall',
  'update',
  'upgrade',
]);
const SYSTEM_PACKAGE_MANAGERS: ReadonlySet<string> = new Set([
  'apt',
  'apt-get',
  'brew',
  'dnf',
  'yum',
  'pacman',
  'apk',
  'choco',
  'winget',
  'pip',
  'pip3',
  'uv',
]);
const SYSTEM_INSTALL_SUBCOMMANDS: ReadonlySet<string> = new Set([
  'install',
  'add',
  'remove',
  'uninstall',
  'upgrade',
  'update',
  'purge',
]);
const TEST_COMMANDS: ReadonlySet<string> = new Set([
  'pytest',
  'vitest',
  'jest',
  'rspec',
  'mocha',
  'ava',
]);
const BUILD_COMMANDS: ReadonlySet<string> = new Set([
  'tsc',
  'make',
  'cmake',
  'ninja',
  'esbuild',
  'rollup',
  'webpack',
]);
const PS_DELETE_COMMANDS: ReadonlySet<string> = new Set([
  'remove-item',
  'rm',
  'ri',
  'del',
  'erase',
  'rd',
  'rmdir',
]);
const PS_MOVE_COMMANDS: ReadonlySet<string> = new Set(['move-item', 'mv', 'mi', 'move']);
const PS_COPY_COMMANDS: ReadonlySet<string> = new Set(['copy-item', 'cp', 'ci', 'copy']);
const PS_WRITE_COMMANDS: ReadonlySet<string> = new Set([
  'set-content',
  'add-content',
  'out-file',
  'sc',
  'ac',
]);
const PS_DOWNLOAD_COMMANDS: ReadonlySet<string> = new Set([
  'invoke-webrequest',
  'iwr',
  'invoke-restmethod',
  'irm',
  'curl',
  'wget',
]);
const PS_EXEC_COMMANDS: ReadonlySet<string> = new Set(['invoke-expression', 'iex']);
const PS_NESTED_SHELLS: ReadonlySet<string> = new Set(['powershell', 'pwsh']);
const PS_CMD_SHELLS: ReadonlySet<string> = new Set(['cmd']);
const PS_DOWNLOAD_EXPR_RE = /\b(?:invoke-webrequest|iwr|invoke-restmethod|irm|downloadstring|downloadfile)\b/i;
const GIT_GLOBAL_VALUE_OPTIONS: ReadonlySet<string> = new Set([
  '-C',
  '-c',
  '--git-dir',
  '--work-tree',
  '--namespace',
]);

interface CandidateSummary {
  readonly action: CommandIntentAction;
  readonly risk: CommandRiskLevel;
  readonly target?: string;
  readonly commandName?: string;
  readonly privileged?: boolean;
}

interface CollectorState {
  commandCount: number;
  candidates: CandidateSummary[];
}

interface CollectedBashCommand {
  readonly node: BashSyntaxNode;
  readonly heredocs: BashSyntaxNode[];
}

export type BashParseFn = (source: string, options?: BashParseOptions) => BashParseResult;

export function summarizeBashCommand(
  command: string,
  parseBash: BashParseFn,
): CommandApprovalSummary {
  if (FORK_BOMB_RE.test(command)) {
    return { action: 'fork_bomb', risk: 'high', commandCount: 1 };
  }
  const state: CollectorState = { commandCount: 0, candidates: [] };
  collectFromBashSource(command, 0, false, parseBash, state);
  return finalizeSummary(state);
}

export function summarizePowerShellCommand(command: string): CommandApprovalSummary {
  const state: CollectorState = { commandCount: 0, candidates: [] };
  collectFromPowerShellSource(command, 0, state);
  return finalizeSummary(state);
}

function collectFromPowerShellSource(
  source: string,
  depth: number,
  state: CollectorState,
): void {
  const split = splitPowerShellPipelines(source);
  if (split.unclosedQuote) {
    state.candidates.push({ action: 'unanalyzable', risk: 'high' });
    return;
  }
  for (const pipeline of split.pipelines) {
    let sawDownloader = false;
    let downloadTarget: string | undefined;
    const stages = splitPowerShellPipeStages(pipeline);
    for (const stage of stages) {
      const trimmed = stage.trim();
      if (trimmed.length === 0 || trimmed.startsWith('#')) continue;
      state.commandCount += 1;
      if (hasPowerShellSubexpression(trimmed)) {
        state.candidates.push({ action: 'dynamic', risk: 'high' });
      }
      const tokens = tokenizePowerShell(trimmed);
      if (tokens.length === 0) continue;
      let startIdx = 0;
      const isCallOperator = tokens[0] === '&' || tokens[0] === '.';
      if (isCallOperator) {
        startIdx = 1;
      }
      const rawCmd = tokens[startIdx];
      if (rawCmd === undefined) continue;
      if (rawCmd.startsWith('$') || rawCmd.startsWith('(') || rawCmd.startsWith('{')) {
        state.candidates.push({ action: 'dynamic', risk: 'high', commandName: truncate(rawCmd) });
        continue;
      }
      const cmdName = normalizeBashCommandName(rawCmd);
      const args = tokens.slice(startIdx + 1);
      if (isCallOperator && /\.(?:ps1|bat|cmd|exe)$/i.test(rawCmd)) {
        state.candidates.push({
          action: 'run_script',
          risk: 'medium',
          commandName: cmdName,
          target: truncate(rawCmd),
        });
        continue;
      }
      if (PS_DOWNLOAD_COMMANDS.has(cmdName)) {
        sawDownloader = true;
        downloadTarget = extractUrlTarget(args);
      }
      if (sawDownloader && PS_EXEC_COMMANDS.has(cmdName)) {
        state.candidates.push({
          action: 'download_and_execute',
          risk: 'high',
          commandName: cmdName,
          ...(downloadTarget === undefined ? {} : { target: downloadTarget }),
        });
        continue;
      }
      const redirectTarget = findPowerShellRedirectTarget(tokens.slice(startIdx));
      if (redirectTarget !== undefined && redirectTarget.toLowerCase() !== '$null') {
        state.candidates.push(classifyWriteTarget(redirectTarget, cmdName));
      }
      analyzePowerShellInvocation(cmdName, args, trimmed, depth, state);
    }
  }
}

function finalizeSummary(state: CollectorState): CommandApprovalSummary {
  if (state.candidates.length === 0) {
    return { action: 'run_command', risk: 'low', commandCount: state.commandCount };
  }
  let best = state.candidates[0]!;
  for (let i = 1; i < state.candidates.length; i += 1) {
    const candidate = state.candidates[i]!;
    if (compareCandidate(candidate, best) > 0) best = candidate;
  }
  return {
    action: best.action,
    risk: best.risk,
    commandCount: Math.max(1, state.commandCount),
    ...(best.target === undefined ? {} : { target: best.target }),
    ...(best.commandName === undefined ? {} : { commandName: best.commandName }),
    ...(best.privileged === true ? { privileged: true } : {}),
  };
}

function compareCandidate(left: CandidateSummary, right: CandidateSummary): number {
  const riskDiff = RISK_RANK[left.risk] - RISK_RANK[right.risk];
  if (riskDiff !== 0) return riskDiff;
  const actionDiff = ACTION_RANK[left.action] - ACTION_RANK[right.action];
  if (actionDiff !== 0) return actionDiff;
  const privDiff = Number(left.privileged === true) - Number(right.privileged === true);
  if (privDiff !== 0) return privDiff;
  return Number(left.target !== undefined) - Number(right.target !== undefined);
}

function collectFromBashSource(
  source: string,
  depth: number,
  privileged: boolean,
  parseBash: BashParseFn,
  state: CollectorState,
): void {
  const parsed = parseBash(source, SUMMARY_PARSE_OPTIONS);
  if (!parsed.ok || parsed.hasError) {
    state.candidates.push(withPrivilege({ action: 'unanalyzable', risk: 'high' }, privileged));
    return;
  }
  collectBashStructuralSignals(parsed.root, privileged, state);
  const commands: CollectedBashCommand[] = [];
  collectBashCommands(parsed.root, commands);
  for (const cmd of commands) {
    analyzeBashCommand(cmd, depth, privileged, parseBash, state);
  }
}

function collectBashStructuralSignals(
  node: BashSyntaxNode,
  privileged: boolean,
  state: CollectorState,
): void {
  if (node.type === 'function_definition') {
    const nameNode = node.children.find((child) => child.type === 'word');
    if (nameNode?.text === ':' && node.text.includes(':|:')) {
      state.candidates.push(withPrivilege({ action: 'fork_bomb', risk: 'high' }, privileged));
    }
  }
  if (node.type === 'command_substitution' || node.type === 'process_substitution') {
    state.candidates.push(withPrivilege({ action: 'dynamic', risk: 'high' }, privileged));
  }
  if (node.type === 'pipeline') {
    analyzeBashPipeline(node, privileged, state);
  }
  if (node.type === 'file_redirect') {
    const target = extractBashOutputRedirectTarget(node);
    if (target !== undefined) {
      state.candidates.push(withPrivilege(classifyWriteTarget(target), privileged));
    }
  }
  for (const child of node.children) {
    collectBashStructuralSignals(child, privileged, state);
  }
}

function analyzeBashPipeline(
  pipeline: BashSyntaxNode,
  privileged: boolean,
  state: CollectorState,
): void {
  let sawDownloader = false;
  let downloadTarget: string | undefined;
  for (const child of pipeline.children) {
    if (child.type !== 'command' && child.type !== 'redirected_statement') continue;
    const cmdNode =
      child.type === 'command'
        ? child
        : child.children.find((part) => part.type === 'command');
    if (cmdNode === undefined) continue;
    const parsed = parseBashCommandTokens(cmdNode);
    if (parsed === undefined) continue;
    const unwrapped = unwrapCommandName(parsed.name, parsed.args);
    if (unwrapped === undefined) continue;
    if (DOWNLOAD_COMMANDS.has(unwrapped.name)) {
      sawDownloader = true;
      downloadTarget = extractUrlTarget(unwrapped.args);
    } else if (sawDownloader && SCRIPT_INTERPRETERS.has(unwrapped.name)) {
      state.candidates.push(
        withPrivilege(
          {
            action: 'download_and_execute',
            risk: 'high',
            commandName: unwrapped.name,
            ...(downloadTarget === undefined ? {} : { target: downloadTarget }),
          },
          privileged,
        ),
      );
    }
  }
}

function unwrapCommandName(
  name: string,
  args: readonly string[],
  depth = 0,
): { name: string; args: readonly string[] } | undefined {
  if (depth >= MAX_NESTED_DEPTH) return undefined;
  if (PRIVILEGE_WRAPPERS.has(name)) {
    const rest = dropLeadingAssignments(dropLeadingOptions(args, PRIVILEGE_VALUE_OPTIONS));
    const inner = rest[0];
    if (inner === undefined) return undefined;
    return unwrapCommandName(normalizeBashCommandName(inner), rest.slice(1), depth + 1);
  }
  if (LAUNCH_WRAPPERS.has(name)) {
    const rest = dropLaunchWrapperOperands(name, args);
    const innerArgs = name === 'timeout' ? rest.slice(1) : rest;
    const inner = innerArgs[0];
    if (inner === undefined) return undefined;
    return unwrapCommandName(normalizeBashCommandName(inner), innerArgs.slice(1), depth + 1);
  }
  return { name, args };
}

function collectBashCommands(node: BashSyntaxNode, out: CollectedBashCommand[]): void {
  if (node.type === 'command') out.push({ node, heredocs: [] });
  if (node.type === 'heredoc_redirect') out.at(-1)?.heredocs.push(node);
  for (const child of node.children) collectBashCommands(child, out);
}

function parseBashCommandTokens(
  node: BashSyntaxNode,
): { name: string; args: string[]; dynamicName: boolean } | undefined {
  const nameIndex = node.children.findIndex((child) => child.type === 'command_name');
  const nameNode = nameIndex >= 0 ? node.children[nameIndex] : undefined;
  const nameWord = nameNode?.children.find((child) => child.isNamed);
  if (nameWord === undefined) return undefined;
  const literalName = literalText(nameWord);
  const rawName = literalName ?? nameWord.text;
  if (rawName.length === 0) return undefined;
  const args: string[] = [];
  for (const child of node.children.slice(nameIndex + 1)) {
    if (SKIPPED_COMMAND_CHILDREN.has(child.type)) continue;
    const value = literalText(child) ?? cleanDisplayToken(child.text);
    if (value.length > 0) args.push(value);
  }
  return {
    name: normalizeBashCommandName(rawName),
    args,
    dynamicName: literalName === undefined,
  };
}

function analyzeBashCommand(
  command: CollectedBashCommand,
  depth: number,
  privileged: boolean,
  parseBash: BashParseFn,
  state: CollectorState,
): void {
  state.commandCount += 1;
  const parsed = parseBashCommandTokens(command.node);
  if (parsed === undefined) {
    state.candidates.push(withPrivilege({ action: 'unanalyzable', risk: 'high' }, privileged));
    return;
  }
  if (parsed.dynamicName) {
    state.candidates.push(
      withPrivilege({ action: 'dynamic', risk: 'high', commandName: truncate(parsed.name) }, privileged),
    );
    return;
  }
  const heredocs: string[] = [];
  for (const heredoc of command.heredocs) {
    const body = heredoc.children.find((child) => child.type === 'heredoc_body');
    if (body !== undefined) heredocs.push(body.text);
  }
  analyzeBashInvocation(parsed.name, parsed.args, heredocs, depth, privileged, parseBash, state);
}

function analyzeBashInvocation(
  name: string,
  args: readonly string[],
  heredocs: readonly string[],
  depth: number,
  privileged: boolean,
  parseBash: BashParseFn,
  state: CollectorState,
): void {
  if (PRIVILEGE_WRAPPERS.has(name)) {
    const rest = dropLeadingAssignments(dropLeadingOptions(args, PRIVILEGE_VALUE_OPTIONS));
    const inner = rest[0];
    if (inner === undefined) {
      state.candidates.push({ action: 'privilege_escalate', risk: 'high', commandName: name, privileged: true });
      return;
    }
    analyzeBashInvocation(
      normalizeBashCommandName(inner),
      rest.slice(1),
      heredocs,
      depth,
      true,
      parseBash,
      state,
    );
    return;
  }
  if (LAUNCH_WRAPPERS.has(name)) {
    if (name === 'command' && args.some((arg) => arg === '-v' || arg === '-V')) {
      state.candidates.push({ action: 'run_command', risk: 'low', commandName: name });
      return;
    }
    const rest = dropLaunchWrapperOperands(name, args);
    const innerArgs = name === 'timeout' ? rest.slice(1) : rest;
    const inner = innerArgs[0];
    if (inner === undefined) {
      state.candidates.push({
        action: 'run_command',
        risk: privileged ? 'high' : 'low',
        commandName: name,
        ...(privileged ? { privileged: true } : {}),
      });
      return;
    }
    const innerName = normalizeBashCommandName(inner);
    if (name === 'xargs' && innerName === 'rm') {
      state.candidates.push({
        action: 'delete_recursive',
        risk: 'high',
        commandName: 'rm',
        ...(privileged ? { privileged: true } : {}),
      });
      return;
    }
    analyzeBashInvocation(
      innerName,
      innerArgs.slice(1),
      heredocs,
      depth,
      privileged,
      parseBash,
      state,
    );
    return;
  }
  if (name === 'busybox') {
    const applet = args[0];
    if (applet !== undefined && !applet.startsWith('-')) {
      analyzeBashInvocation(
        normalizeBashCommandName(applet),
        args.slice(1),
        heredocs,
        depth,
        privileged,
        parseBash,
        state,
      );
      return;
    }
  }
  if (NESTED_SHELLS.has(name)) {
    const payload = extractNestedShellPayload(args);
    if (payload !== undefined) {
      if (depth >= MAX_NESTED_DEPTH) {
        state.candidates.push({ action: 'dynamic', risk: 'high', commandName: name, ...(privileged ? { privileged: true } : {}) });
        return;
      }
      if (privileged) {
        state.candidates.push({ action: 'privilege_escalate', risk: 'high', commandName: name, privileged: true });
      }
      collectFromBashSource(payload, depth + 1, privileged, parseBash, state);
      return;
    }
    if (heredocs.length > 0 && depth < MAX_NESTED_DEPTH) {
      for (const body of heredocs) {
        collectFromBashSource(body, depth + 1, privileged, parseBash, state);
      }
      return;
    }
  }
  if (name === 'eval') {
    if (args.length === 0 || depth >= MAX_NESTED_DEPTH) {
      state.candidates.push({ action: 'dynamic', risk: 'high', commandName: 'eval', ...(privileged ? { privileged: true } : {}) });
      return;
    }
    collectFromBashSource(args.join(' '), depth + 1, privileged, parseBash, state);
    return;
  }
  if (name === 'find') {
    let matchedSpecial = false;
    const rootTarget = args.find((arg) => !arg.startsWith('-'));
    if (args.includes('-delete')) {
      matchedSpecial = true;
      state.candidates.push(
        withPrivilege(
          {
            action: 'delete_recursive',
            risk: 'high',
            commandName: 'find',
            ...(rootTarget === undefined ? {} : { target: truncate(rootTarget) }),
          },
          privileged,
        ),
      );
    }
    for (let i = 0; i < args.length; i += 1) {
      if (!FIND_EXEC_ACTIONS.has(args[i]!)) continue;
      matchedSpecial = true;
      const inner: string[] = [];
      for (let next = i + 1; next < args.length; next += 1) {
        const token = args[next]!;
        if (token === ';' || token === '+') break;
        inner.push(token);
      }
      const innerName = inner[0];
      if (innerName !== undefined) {
        analyzeBashInvocation(
          normalizeBashCommandName(innerName),
          inner.slice(1),
          [],
          depth + 1,
          privileged,
          parseBash,
          state,
        );
      }
    }
    if (matchedSpecial) return;
  }
  state.candidates.push(withPrivilege(classifyCommonCommand(name, args), privileged));
}

function withPrivilege(candidate: CandidateSummary, privileged: boolean): CandidateSummary {
  if (!privileged) return candidate;
  return {
    ...candidate,
    risk: 'high',
    privileged: true,
  };
}

function classifyCommonCommand(name: string, args: readonly string[]): CandidateSummary {
  if (SYSTEM_POWER_COMMANDS.has(name)) {
    return { action: 'system_power', risk: 'high', commandName: name };
  }
  if (DISK_WRITE_COMMANDS.has(name) || name.startsWith('mkfs.')) {
    const target = args.find((arg) => !arg.startsWith('-'));
    return {
      action: 'disk_write',
      risk: 'high',
      commandName: name,
      ...(target === undefined ? {} : { target: truncate(target) }),
    };
  }
  if (name === 'init' || name === 'telinit') {
    if (args.some((arg) => arg === '0' || arg === '6')) {
      return { action: 'system_power', risk: 'high', commandName: name };
    }
  }
  if (name === 'systemctl') {
    const subcommand = dropLeadingOptions(args, SYSTEMCTL_VALUE_OPTIONS)[0];
    if (subcommand !== undefined && SYSTEMCTL_POWER_SUBCOMMANDS.has(subcommand)) {
      return { action: 'system_power', risk: 'high', commandName: name, target: subcommand };
    }
  }
  if (name === 'dd') {
    const outputArg = args.find((arg) => arg.startsWith('of='));
    if (outputArg !== undefined) {
      const target = outputArg.slice('of='.length);
      if (DD_SAFE_DEVICE_TARGETS.has(target)) {
        return { action: 'run_command', risk: 'low', commandName: 'dd' };
      }
      if (target.startsWith('/dev/') || RAW_DEVICE_RE.test(target)) {
        return {
          action: 'disk_write',
          risk: 'high',
          commandName: 'dd',
          target: truncate(target),
        };
      }
      if (target.length > 0) {
        return classifyWriteTarget(target, 'dd');
      }
      return { action: 'disk_write', risk: 'high', commandName: 'dd' };
    }
  }
  if (name === 'rm') {
    let recursive = false;
    let force = false;
    let noPreserveRoot = false;
    const operands: string[] = [];
    let optionsEnded = false;
    for (const arg of args) {
      if (!optionsEnded && arg === '--') {
        optionsEnded = true;
        continue;
      }
      if (!optionsEnded && (arg === '--recursive' || arg === '--no-preserve-root' || arg === '--force')) {
        if (arg === '--recursive') recursive = true;
        if (arg === '--force') force = true;
        if (arg === '--no-preserve-root') noPreserveRoot = true;
        continue;
      }
      if (!optionsEnded && /^-[a-zA-Z]+$/.test(arg)) {
        if (/[rR]/.test(arg)) recursive = true;
        if (arg.includes('f')) force = true;
        continue;
      }
      operands.push(arg);
    }
    const target = formatOperands(operands);
    if (recursive || noPreserveRoot) {
      return {
        action: 'delete_recursive',
        risk: 'high',
        commandName: 'rm',
        target,
      };
    }
    return {
      action: 'delete',
      risk: force ? 'high' : 'medium',
      commandName: 'rm',
      target,
    };
  }
  if (name === 'rsync' && args.some((arg) => arg === '--delete' || arg.startsWith('--delete-'))) {
    const operands = args.filter((arg) => !arg.startsWith('-'));
    const dest = operands.at(-1);
    return {
      action: 'delete_recursive',
      risk: 'high',
      commandName: 'rsync',
      ...(dest === undefined ? {} : { target: truncate(dest) }),
    };
  }
  if (name === 'mv') {
    const operands = collectPositionals(args);
    const target =
      operands.length >= 2
        ? truncate(`${operands[0]} → ${operands.at(-1)}`)
        : formatOperands(operands);
    return {
      action: 'move',
      risk: 'medium',
      commandName: name,
      ...(target === undefined ? {} : { target }),
    };
  }
  if (name === 'cp') {
    const operands = collectPositionals(args);
    const target = operands.length >= 2 ? truncate(operands.at(-1)!) : formatOperands(operands);
    return {
      action: 'copy',
      risk: 'low',
      commandName: name,
      ...(target === undefined ? {} : { target }),
    };
  }
  if (name === 'chmod') {
    const operands = collectPositionals(args);
    const mode = operands[0];
    const target = formatOperands(operands.slice(1));
    const isWorldWritable = mode === '777' || mode === '0777' || mode === 'a+rwx';
    return {
      action: 'change_permissions',
      risk: isWorldWritable ? 'high' : 'medium',
      commandName: name,
      ...(target === undefined
        ? mode === undefined
          ? {}
          : { target: truncate(mode) }
        : { target }),
    };
  }
  if (name === 'chown') {
    const recursive = args.some((arg) => arg === '--recursive' || /^-[a-zA-Z]*R/.test(arg));
    const operands = collectPositionals(args);
    const target = formatOperands(operands.slice(1)) ?? formatOperands(operands);
    return {
      action: 'change_owner',
      risk: recursive ? 'high' : 'medium',
      commandName: name,
      ...(target === undefined ? {} : { target }),
    };
  }
  if (name === 'git') {
    return classifyGit(args);
  }
  if (JS_PACKAGE_MANAGERS.has(name) || SYSTEM_PACKAGE_MANAGERS.has(name)) {
    const pkg = classifyPackageManager(name, args);
    if (pkg !== undefined) return pkg;
  }
  if (name === 'cargo') {
    const sub = args[0];
    if (sub === 'install' || sub === 'add') {
      const target = formatOperands(collectPositionals(args.slice(1)));
      return {
        action: 'install_packages',
        risk: 'medium',
        commandName: name,
        ...(target === undefined ? {} : { target }),
      };
    }
    if (sub === 'test') return { action: 'run_tests', risk: 'low', commandName: name };
    if (sub === 'build') return { action: 'build', risk: 'low', commandName: name };
  }
  if (name === 'go') {
    const sub = args[0];
    if (sub === 'test') return { action: 'run_tests', risk: 'low', commandName: name };
    if (sub === 'build') return { action: 'build', risk: 'low', commandName: name };
  }
  if (TEST_COMMANDS.has(name)) {
    return { action: 'run_tests', risk: 'low', commandName: name };
  }
  if (BUILD_COMMANDS.has(name)) {
    return { action: 'build', risk: 'low', commandName: name };
  }
  if (DOWNLOAD_COMMANDS.has(name)) {
    const target = extractUrlTarget(args);
    return {
      action: 'download',
      risk: 'medium',
      commandName: name,
      ...(target === undefined ? {} : { target }),
    };
  }
  if (SCRIPT_INTERPRETERS.has(name)) {
    const script = args.find((arg) => !arg.startsWith('-') && /\.[a-z0-9]{1,8}$/i.test(arg));
    if (script !== undefined) {
      return {
        action: 'run_script',
        risk: 'medium',
        commandName: name,
        target: truncate(script),
      };
    }
  }
  return { action: 'run_command', risk: 'low', commandName: name };
}

function classifyGit(args: readonly string[]): CandidateSummary {
  const rest = dropLeadingOptions(args, GIT_GLOBAL_VALUE_OPTIONS);
  const sub = rest[0]?.toLowerCase();
  const subArgs = rest.slice(1);
  if (sub === 'reset' && subArgs.some((arg) => arg === '--hard')) {
    return { action: 'git_destructive', risk: 'high', commandName: 'git', target: 'reset --hard' };
  }
  if (sub === 'clean' && subArgs.some((arg) => /^-[a-zA-Z]*[fd]/.test(arg) || arg === '--force')) {
    return { action: 'git_destructive', risk: 'high', commandName: 'git', target: 'clean' };
  }
  if (sub === 'branch' && subArgs.some((arg) => arg === '-D')) {
    const branch = subArgs.find((arg) => !arg.startsWith('-'));
    return {
      action: 'git_destructive',
      risk: 'high',
      commandName: 'git',
      target: branch === undefined ? 'branch -D' : truncate(branch),
    };
  }
  if (sub === 'push') {
    const forced = subArgs.some(
      (arg) => arg === '--force' || arg === '--force-with-lease' || /^-[a-zA-Z]*f/.test(arg),
    );
    const target = formatOperands(collectPositionals(subArgs), ' ');
    return {
      action: forced ? 'git_push_force' : 'git_push',
      risk: forced ? 'high' : 'medium',
      commandName: 'git',
      ...(target === undefined ? {} : { target }),
    };
  }
  if (sub === 'commit') {
    return { action: 'git_commit', risk: 'medium', commandName: 'git' };
  }
  return {
    action: 'run_command',
    risk: 'low',
    commandName: 'git',
    ...(sub === undefined ? {} : { target: truncate(sub) }),
  };
}

function classifyPackageManager(
  name: string,
  args: readonly string[],
): CandidateSummary | undefined {
  const sub = args[0]?.toLowerCase();
  if (sub === undefined) return undefined;
  const subArgs = args.slice(1);
  if (JS_PACKAGE_MANAGERS.has(name)) {
    if (sub === 'test' || sub === 't') {
      return { action: 'run_tests', risk: 'low', commandName: name };
    }
    if (sub === 'build') {
      return { action: 'build', risk: 'low', commandName: name };
    }
    if (sub === 'run' || sub === 'run-script') {
      const script = subArgs[0]?.toLowerCase() ?? '';
      if (script.startsWith('test')) {
        return { action: 'run_tests', risk: 'low', commandName: name, target: truncate(script) };
      }
      if (script.startsWith('build')) {
        return { action: 'build', risk: 'low', commandName: name, target: truncate(script) };
      }
    }
    if (JS_INSTALL_SUBCOMMANDS.has(sub)) {
      const target = formatOperands(collectPositionals(subArgs), ' ');
      return {
        action: 'install_packages',
        risk: 'medium',
        commandName: name,
        ...(target === undefined ? {} : { target }),
      };
    }
    return undefined;
  }
  if (SYSTEM_INSTALL_SUBCOMMANDS.has(sub)) {
    const target = formatOperands(collectPositionals(subArgs), ' ');
    return {
      action: 'install_packages',
      risk: 'medium',
      commandName: name,
      ...(target === undefined ? {} : { target }),
    };
  }
  return undefined;
}

function classifyWriteTarget(target: string, commandName?: string): CandidateSummary {
  const cleaned = truncate(target);
  if (RAW_DEVICE_RE.test(target)) {
    return {
      action: 'disk_write',
      risk: 'high',
      target: cleaned,
      ...(commandName === undefined ? {} : { commandName }),
    };
  }
  if (PERSISTENCE_TARGET_RE.test(target)) {
    return {
      action: 'write_file',
      risk: 'high',
      target: cleaned,
      ...(commandName === undefined ? {} : { commandName }),
    };
  }
  return {
    action: 'write_file',
    risk: 'medium',
    target: cleaned,
    ...(commandName === undefined ? {} : { commandName }),
  };
}

function analyzePowerShellInvocation(
  name: string,
  args: readonly string[],
  rawStage: string,
  depth: number,
  state: CollectorState,
): void {
  if (PS_EXEC_COMMANDS.has(name)) {
    if (PS_DOWNLOAD_EXPR_RE.test(rawStage)) {
      const target = extractUrlTarget(args) ?? extractUrlFromText(rawStage);
      state.candidates.push({
        action: 'download_and_execute',
        risk: 'high',
        commandName: name,
        ...(target === undefined ? {} : { target }),
      });
      return;
    }
    state.candidates.push({ action: 'dynamic', risk: 'high', commandName: name });
    return;
  }
  if (PS_NESTED_SHELLS.has(name)) {
    const nested = extractPowerShellNestedCommand(args);
    if (nested === 'encoded') {
      state.candidates.push({ action: 'dynamic', risk: 'high', commandName: name });
      return;
    }
    if (nested !== undefined && depth < MAX_NESTED_DEPTH) {
      collectFromPowerShellSource(nested, depth + 1, state);
      return;
    }
  }
  if (PS_CMD_SHELLS.has(name)) {
    const cmdIndex = args.findIndex((arg) => /^\/[ck]$/i.test(arg));
    if (cmdIndex >= 0 && depth < MAX_NESTED_DEPTH) {
      const payload = args.slice(cmdIndex + 1).join(' ');
      if (payload.trim().length > 0) {
        collectFromPowerShellSource(payload, depth + 1, state);
        return;
      }
    }
  }
  state.candidates.push(classifyPowerShellInvocation(name, args));
}

function extractPowerShellNestedCommand(args: readonly string[]): string | undefined {
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i]!;
    if (/^-(?:e|ec|enc|encoded|encodedcommand)$/i.test(arg)) {
      return 'encoded';
    }
    if (/^-(?:c|cmd|command)$/i.test(arg)) {
      const rest = args.slice(i + 1).join(' ');
      return rest.length > 0 ? rest : undefined;
    }
  }
  return undefined;
}

function collectPowerShellPositionals(args: readonly string[]): string[] {
  const result: string[] = [];
  let ended = false;
  for (const arg of args) {
    if (!ended && arg === '--') {
      ended = true;
      continue;
    }
    if (!ended && /^-(?:path|literalpath):/i.test(arg)) {
      const value = arg.slice(arg.indexOf(':') + 1);
      if (value.length > 0) result.push(value);
      continue;
    }
    if (!ended && (arg.startsWith('-') || /^\/[a-z]$/i.test(arg)) && arg !== '-') continue;
    result.push(arg);
  }
  return result;
}

function classifyPowerShellInvocation(name: string, args: readonly string[]): CandidateSummary {
  if (PS_DELETE_COMMANDS.has(name)) {
    const recursive = args.some(
      (arg) => /^-(?:r|re|rec|recu|recur|recurs|recurse)$/i.test(arg) || /^\/s$/i.test(arg),
    );
    const force = args.some((arg) => /^-(?:f|fo|for|forc|force)$/i.test(arg) || /^\/f$/i.test(arg));
    const target = formatOperands(collectPowerShellPositionals(args));
    return {
      action: recursive ? 'delete_recursive' : 'delete',
      risk: recursive || force ? 'high' : 'medium',
      commandName: name,
      ...(target === undefined ? {} : { target }),
    };
  }
  if (PS_MOVE_COMMANDS.has(name)) {
    const operands = collectPowerShellPositionals(args);
    const target =
      operands.length >= 2
        ? truncate(`${operands[0]} → ${operands.at(-1)}`)
        : formatOperands(operands);
    return {
      action: 'move',
      risk: 'medium',
      commandName: name,
      ...(target === undefined ? {} : { target }),
    };
  }
  if (PS_COPY_COMMANDS.has(name)) {
    const operands = collectPowerShellPositionals(args);
    const target = operands.length >= 2 ? truncate(operands.at(-1)!) : formatOperands(operands);
    return {
      action: 'copy',
      risk: 'low',
      commandName: name,
      ...(target === undefined ? {} : { target }),
    };
  }
  if (PS_WRITE_COMMANDS.has(name)) {
    const target = formatOperands(collectPowerShellPositionals(args));
    return target === undefined
      ? { action: 'write_file', risk: 'medium', commandName: name }
      : classifyWriteTarget(target, name);
  }
  if (PS_DOWNLOAD_COMMANDS.has(name)) {
    const target = extractUrlTarget(args);
    return {
      action: 'download',
      risk: 'medium',
      commandName: name,
      ...(target === undefined ? {} : { target }),
    };
  }
  return classifyCommonCommand(name, args);
}

function splitPowerShellPipelines(source: string): { pipelines: string[]; unclosedQuote: boolean } {
  const pipelines: string[] = [];
  let current = '';
  let inSingle = false;
  let inDouble = false;
  for (let i = 0; i < source.length; i += 1) {
    const ch = source[i]!;
    if (inSingle) {
      current += ch;
      if (ch === "'") {
        if (source[i + 1] === "'") {
          current += "'";
          i += 1;
        } else {
          inSingle = false;
        }
      }
      continue;
    }
    if (ch === '`') {
      current += source.slice(i, i + 2);
      i += 1;
      continue;
    }
    if (inDouble) {
      current += ch;
      if (ch === '"') inDouble = false;
      continue;
    }
    if (ch === "'") {
      inSingle = true;
      current += ch;
      continue;
    }
    if (ch === '"') {
      inDouble = true;
      current += ch;
      continue;
    }
    if ((ch === '&' && source[i + 1] === '&') || (ch === '|' && source[i + 1] === '|')) {
      if (current.trim().length > 0) pipelines.push(current);
      current = '';
      i += 1;
      continue;
    }
    if (ch === ';' || ch === '\n' || ch === '\r') {
      if (current.trim().length > 0) pipelines.push(current);
      current = '';
      continue;
    }
    current += ch;
  }
  if (current.trim().length > 0) pipelines.push(current);
  return { pipelines, unclosedQuote: inSingle || inDouble };
}

function splitPowerShellPipeStages(pipeline: string): string[] {
  const stages: string[] = [];
  let current = '';
  let inSingle = false;
  let inDouble = false;
  for (let i = 0; i < pipeline.length; i += 1) {
    const ch = pipeline[i]!;
    if (inSingle) {
      current += ch;
      if (ch === "'") {
        if (pipeline[i + 1] === "'") {
          current += "'";
          i += 1;
        } else {
          inSingle = false;
        }
      }
      continue;
    }
    if (ch === '`') {
      current += pipeline.slice(i, i + 2);
      i += 1;
      continue;
    }
    if (inDouble) {
      current += ch;
      if (ch === '"') inDouble = false;
      continue;
    }
    if (ch === "'") {
      inSingle = true;
      current += ch;
      continue;
    }
    if (ch === '"') {
      inDouble = true;
      current += ch;
      continue;
    }
    if (ch === '|') {
      if (current.trim().length > 0) stages.push(current);
      current = '';
      continue;
    }
    current += ch;
  }
  if (current.trim().length > 0) stages.push(current);
  return stages;
}

function extractUrlFromText(text: string): string | undefined {
  const match = /https?:\/\/[^\s)'"`]+/i.exec(text);
  return match === null ? undefined : extractUrlTarget([match[0]]);
}

function hasPowerShellSubexpression(statement: string): boolean {
  let inSingle = false;
  for (let i = 0; i < statement.length; i += 1) {
    const ch = statement[i]!;
    if (inSingle) {
      if (ch === "'") {
        if (statement[i + 1] === "'") i += 1;
        else inSingle = false;
      }
      continue;
    }
    if (ch === '`') {
      i += 1;
      continue;
    }
    if (ch === "'") {
      inSingle = true;
      continue;
    }
    if (ch === '$' && statement[i + 1] === '(') return true;
  }
  return false;
}

function tokenizePowerShell(statement: string): string[] {
  const tokens: string[] = [];
  let current = '';
  let inSingle = false;
  let inDouble = false;
  const flush = (): void => {
    if (current.length > 0) {
      tokens.push(current);
      current = '';
    }
  };
  for (let i = 0; i < statement.length; i += 1) {
    const ch = statement[i]!;
    if (inSingle) {
      if (ch === "'") {
        if (statement[i + 1] === "'") {
          current += "'";
          i += 1;
        } else {
          inSingle = false;
        }
      } else {
        current += ch;
      }
      continue;
    }
    if (ch === '`') {
      const next = statement[i + 1];
      if (next !== undefined) {
        current += next;
        i += 1;
      }
      continue;
    }
    if (inDouble) {
      if (ch === '"') inDouble = false;
      else current += ch;
      continue;
    }
    if (ch === "'") {
      inSingle = true;
      continue;
    }
    if (ch === '"') {
      inDouble = true;
      continue;
    }
    if (/\s/.test(ch)) {
      flush();
      continue;
    }
    current += ch;
  }
  flush();
  return tokens;
}

function findPowerShellRedirectTarget(tokens: readonly string[]): string | undefined {
  for (let i = 0; i < tokens.length; i += 1) {
    const token = tokens[i]!;
    if (token === '>' || token === '>>' || token === '2>' || token === '*>') {
      return tokens[i + 1];
    }
    if ((token.startsWith('>>') || token.startsWith('>')) && !token.startsWith('>&')) {
      const stripped = token.replace(/^>>?/, '');
      if (stripped.length > 0) return stripped;
    }
  }
  return undefined;
}

function extractBashOutputRedirectTarget(node: BashSyntaxNode): string | undefined {
  const opIndex = node.children.findIndex((child) => !child.isNamed);
  if (opIndex < 0) return undefined;
  const operator = node.children[opIndex]!.text;
  if (!OUTPUT_REDIRECT_OPERATORS.has(operator)) return undefined;
  const targetNode = node.children[opIndex + 1];
  if (targetNode === undefined) return undefined;
  const target = literalText(targetNode) ?? cleanDisplayToken(targetNode.text);
  if (target.length === 0 || target === '/dev/null') return undefined;
  return target;
}

function extractNestedShellPayload(args: readonly string[]): string | undefined {
  let payloadIndex = -1;
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i]!;
    if (arg === '--') break;
    if (arg.startsWith('-')) {
      if (NESTED_SHELL_VALUE_OPTIONS.has(arg)) {
        i += 1;
        continue;
      }
      if (/^-[a-zA-Z]*c[a-zA-Z]*$/.test(arg)) payloadIndex = i + 1;
      continue;
    }
    break;
  }
  return payloadIndex >= 0 ? args[payloadIndex] : undefined;
}

function dropLeadingOptions(args: readonly string[], valueOptions: ReadonlySet<string>): string[] {
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i]!;
    if (arg === '--') return args.slice(i + 1);
    if (arg === '-' || !arg.startsWith('-')) return args.slice(i);
    if (!arg.includes('=') && valueOptions.has(arg)) i += 1;
  }
  return [];
}

function dropLeadingAssignments(args: readonly string[]): string[] {
  let index = 0;
  while (index < args.length && /^[A-Za-z_][A-Za-z0-9_]*=/.test(args[index]!)) index += 1;
  return args.slice(index);
}

function dropLaunchWrapperOperands(name: string, args: readonly string[]): string[] {
  let rest = dropLeadingOptions(args, WRAPPER_VALUE_OPTIONS[name] ?? NO_VALUE_OPTIONS);
  if (name === 'env') {
    const bare = rest[0] === '-' ? rest.slice(1) : rest;
    rest = dropLeadingAssignments(bare);
  }
  return rest;
}

function collectPositionals(args: readonly string[]): string[] {
  const result: string[] = [];
  let ended = false;
  for (const arg of args) {
    if (!ended && arg === '--') {
      ended = true;
      continue;
    }
    if (!ended && arg.startsWith('-') && arg !== '-') continue;
    result.push(arg);
  }
  return result;
}

function extractUrlTarget(args: readonly string[]): string | undefined {
  const url = args.find((arg) => /^https?:\/\//i.test(arg));
  if (url === undefined) return undefined;
  try {
    const parsed = new URL(url);
    return truncate(parsed.host);
  } catch {
    return truncate(url);
  }
}

function formatOperands(operands: readonly string[], separator?: string): string | undefined {
  if (operands.length === 0) return undefined;
  if (separator !== undefined) return truncate(operands.join(separator));
  const first = truncate(operands[0]!);
  return operands.length === 1 ? first : `${first} (+${String(operands.length - 1)})`;
}

function cleanDisplayToken(text: string): string {
  return text.replaceAll(/\s+/g, ' ').trim();
}

function truncate(text: string): string {
  const cleaned = cleanDisplayToken(text);
  return cleaned.length > MAX_TARGET_LENGTH
    ? `${cleaned.slice(0, MAX_TARGET_LENGTH - 1)}…`
    : cleaned;
}

function literalText(node: BashSyntaxNode): string | undefined {
  switch (node.type) {
    case 'word':
      return node.text.replaceAll(/\\(.)/gs, '$1');
    case 'number':
      return node.text;
    case 'raw_string':
      return node.text.length >= 2 ? node.text.slice(1, -1) : undefined;
    case 'string': {
      let value = '';
      for (const child of node.children) {
        if (child.type === 'string_content') {
          value += child.text;
        } else if (child.isNamed) {
          return undefined;
        }
      }
      return value;
    }
    default:
      return undefined;
  }
}
