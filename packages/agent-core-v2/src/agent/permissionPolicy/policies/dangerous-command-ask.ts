import { IAgentPermissionModeService } from '#/agent/permissionMode/permissionMode';
import {
  type PermissionPolicy,
  type PermissionPolicyContext,
  type PermissionPolicyEvaluationState,
  type PermissionPolicyResult,
} from '#/agent/permissionPolicy/types';
import { isDangerousCommandGuardEnabled } from '#/agent/permissionRules/configSection';
import {
  IBashParserService,
  type BashParseResult,
  type BashSyntaxNode,
  normalizeBashCommandName,
} from '#/app/bashParser/bashParser';
import { IConfigService } from '#/app/config/config';

const PARSE_OPTIONS = { timeoutMs: 500, maxNodes: 10_000 } as const;

const MAX_NESTED_SHELL_DEPTH = 4;

const UNSAFE_OPERAND = /[$`*?[\]~]/;

const SKIPPED_COMMAND_CHILDREN: ReadonlySet<string> = new Set([
  'variable_assignment',
  'file_redirect',
  'heredoc_redirect',
]);

const SIMPLE_DANGEROUS_COMMANDS: ReadonlySet<string> = new Set([
  'shutdown',
  'halt',
  'poweroff',
  'reboot',
  'bcdedit',
  'diskpart',
  'format',
  'restart-computer',
  'stop-computer',
  'mkfs',
  'wipefs',
]);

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

const NESTED_SHELLS: ReadonlySet<string> = new Set(['sh', 'bash', 'dash', 'zsh', 'ksh', 'ash']);

const NESTED_SHELL_VALUE_OPTIONS: ReadonlySet<string> = new Set([
  '-o',
  '+o',
  '-O',
  '+O',
  '--init-file',
  '--rcfile',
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

const NO_VALUE_OPTIONS: ReadonlySet<string> = new Set();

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

const FIND_EXEC_ACTIONS: ReadonlySet<string> = new Set([
  '-exec',
  '-execdir',
  '-ok',
  '-okdir',
]);

const SYSTEMCTL_DANGEROUS_SUBCOMMANDS: ReadonlySet<string> = new Set([
  'poweroff',
  'reboot',
  'halt',
  'kexec',
]);

const SYSTEMCTL_VALUE_OPTIONS: ReadonlySet<string> = new Set(['-H', '--host', '-M', '--machine']);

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

const RM_SAFE_TEMP_ROOTS: readonly string[] = ['/tmp', '/temp'];

function isSafeTempRmOperand(operand: string): boolean {
  for (const segment of operand.split('/')) {
    if (segment === '..') return false;
  }
  return RM_SAFE_TEMP_ROOTS.some((root) => operand === root || operand.startsWith(`${root}/`));
}

type DangerousVerdict =
  | { readonly kind: 'dangerous'; readonly command: string }
  | { readonly kind: 'unanalyzable' };

export class DangerousCommandAskPermissionPolicyService implements PermissionPolicy {
  readonly name = 'dangerous-command-ask';

  constructor(
    @IBashParserService private readonly bashParser: IBashParserService,
    @IAgentPermissionModeService private readonly modeService: IAgentPermissionModeService,
    @IConfigService private readonly config: IConfigService,
  ) {}

  evaluate(
    context: PermissionPolicyContext,
    state?: PermissionPolicyEvaluationState,
  ): PermissionPolicyResult | undefined {
    const mode = state?.mode ?? this.modeService.mode;
    if (!isDangerousCommandGuardEnabled(this.config)) return undefined;
    if (mode === 'auto') return undefined;
    if (context.toolCall.name !== 'Bash' && context.toolCall.name !== 'PowerShell') return undefined;
    const command = bashCommandText(context.args);
    const verdict =
      command === undefined
        ? ({ kind: 'unanalyzable' } as const)
        : context.toolCall.name === 'PowerShell'
          ? analyzePowerShellSource(command, 0)
          : analyzeSource(command, 0, (source) => this.bashParser.parse(source, PARSE_OPTIONS));
    if (verdict === undefined) return undefined;
    if (verdict.kind === 'dangerous') {
      return { kind: 'ask', reviewable: 'always', reason: { dangerous_command: verdict.command } };
    }
    if (mode === 'yolo') return undefined;
    return { kind: 'ask', reviewable: 'always', reason: { unanalyzable_command: true } };
  }
}

function bashCommandText(args: unknown): string | undefined {
  if (typeof args !== 'object' || args === null) return undefined;
  const command = (args as { readonly command?: unknown }).command;
  return typeof command === 'string' ? command : undefined;
}

function analyzeSource(
  source: string,
  depth: number,
  parse: (source: string) => BashParseResult,
): DangerousVerdict | undefined {
  const parsed = parse(source);
  if (!parsed.ok || parsed.hasError) return { kind: 'unanalyzable' };
  const commands: CollectedCommand[] = [];
  collectCommands(parsed.root, commands);
  for (const command of commands) {
    const verdict = analyzeCommand(command, depth, parse);
    if (verdict !== undefined) return verdict;
  }
  return undefined;
}

interface CollectedCommand {
  readonly node: BashSyntaxNode;
  readonly heredocs: BashSyntaxNode[];
}

function collectCommands(node: BashSyntaxNode, out: CollectedCommand[]): void {
  if (node.type === 'command') out.push({ node, heredocs: [] });
  if (node.type === 'heredoc_redirect') out.at(-1)?.heredocs.push(node);
  for (const child of node.children) collectCommands(child, out);
}

function analyzeCommand(
  command: CollectedCommand,
  depth: number,
  parse: (source: string) => BashParseResult,
): DangerousVerdict | undefined {
  const nameIndex = command.node.children.findIndex((child) => child.type === 'command_name');
  const nameNode = nameIndex >= 0 ? command.node.children[nameIndex] : undefined;
  const nameWord = nameNode?.children.find((child) => child.isNamed);
  const rawName = nameWord === undefined ? undefined : literalText(nameWord);
  if (rawName === undefined || rawName.length === 0) return { kind: 'unanalyzable' };
  const args: string[] = [];
  const heredocs: string[] = [];
  let dropped = false;
  for (const child of command.node.children.slice(nameIndex + 1)) {
    if (SKIPPED_COMMAND_CHILDREN.has(child.type)) continue;
    const value = literalText(child);
    if (value === undefined) {
      dropped = true;
    } else if (value.length > 0) {
      args.push(value);
    }
  }
  for (const heredoc of command.heredocs) {
    const body = heredoc.children.find((child) => child.type === 'heredoc_body');
    if (body !== undefined) heredocs.push(body.text);
  }
  return analyzeInvocation(normalizeCommandName(rawName), args, dropped, depth, parse, heredocs);
}

function analyzeInvocation(
  name: string,
  args: readonly string[],
  dropped: boolean,
  depth: number,
  parse: (source: string) => BashParseResult,
  heredocs: readonly string[],
): DangerousVerdict | undefined {
  if (PRIVILEGE_WRAPPERS.has(name)) {
    const rest = dropLeadingAssignments(dropLeadingOptions(args, PRIVILEGE_VALUE_OPTIONS));
    const inner = rest[0];
    if (inner === undefined) return dropped ? { kind: 'unanalyzable' } : undefined;
    return analyzeInvocation(
      normalizeCommandName(inner),
      rest.slice(1),
      dropped,
      depth,
      parse,
      heredocs,
    );
  }
  if (LAUNCH_WRAPPERS.has(name)) {
    if (name === 'command') {
      for (const arg of args) {
        if (arg === '--') break;
        if (arg === '-') continue;
        if (!arg.startsWith('-')) break;
        if (/[vV]/.test(arg)) return undefined;
      }
    }
    const rest = dropLaunchWrapperOperands(name, args);
    const innerArgs = name === 'timeout' ? rest.slice(1) : rest;
    const inner = innerArgs[0];
    if (inner === undefined) return dropped ? { kind: 'unanalyzable' } : undefined;
    return analyzeInvocation(
      normalizeCommandName(inner),
      innerArgs.slice(1),
      dropped,
      depth,
      parse,
      heredocs,
    );
  }
  if (NESTED_SHELLS.has(name)) {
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
    if (payloadIndex < 0) {
      if (heredocs.length === 0) return dropped ? { kind: 'unanalyzable' } : undefined;
      if (dropped || depth >= MAX_NESTED_SHELL_DEPTH) return { kind: 'unanalyzable' };
      for (const body of heredocs) {
        const verdict = analyzeSource(body, depth + 1, parse);
        if (verdict !== undefined) return verdict;
      }
      return undefined;
    }
    const payload = args[payloadIndex];
    if (payload === undefined || depth >= MAX_NESTED_SHELL_DEPTH) {
      return { kind: 'unanalyzable' };
    }
    return analyzeSource(payload, depth + 1, parse);
  }
  if (name === 'eval') {
    if (args.length === 0) return dropped ? { kind: 'unanalyzable' } : undefined;
    if (dropped || depth >= MAX_NESTED_SHELL_DEPTH) return { kind: 'unanalyzable' };
    return analyzeSource(args.join(' '), depth + 1, parse);
  }
  if (name === 'busybox') {
    const applet = args[0];
    if (applet === undefined || applet.startsWith('-')) {
      return dropped ? { kind: 'unanalyzable' } : undefined;
    }
    return analyzeInvocation(
      normalizeCommandName(applet),
      args.slice(1),
      dropped,
      depth,
      parse,
      heredocs,
    );
  }
  if (name === 'find') {
    for (let index = 0; index < args.length; index += 1) {
      if (!FIND_EXEC_ACTIONS.has(args[index]!)) continue;
      const inner: string[] = [];
      for (let next = index + 1; next < args.length; next += 1) {
        const token = args[next]!;
        if (token === ';' || token === '+') break;
        inner.push(token);
      }
      const innerName = inner[0];
      if (innerName === undefined) continue;
      const verdict = analyzeInvocation(
        normalizeCommandName(innerName),
        inner.slice(1),
        dropped,
        depth,
        parse,
        heredocs,
      );
      if (verdict?.kind === 'dangerous') return verdict;
    }
    return undefined;
  }
  if (SIMPLE_DANGEROUS_COMMANDS.has(name) || name.startsWith('mkfs.')) {
    return { kind: 'dangerous', command: name };
  }
  if (name === 'init' || name === 'telinit') {
    if (args.some((arg) => arg === '0' || arg === '6')) {
      return { kind: 'dangerous', command: name };
    }
    return dropped ? { kind: 'unanalyzable' } : undefined;
  }
  if (name === 'systemctl') {
    const subcommand = dropLeadingOptions(args, SYSTEMCTL_VALUE_OPTIONS)[0];
    if (subcommand !== undefined && SYSTEMCTL_DANGEROUS_SUBCOMMANDS.has(subcommand)) {
      return { kind: 'dangerous', command: `systemctl ${subcommand}` };
    }
    return dropped ? { kind: 'unanalyzable' } : undefined;
  }
  if (name === 'dd') {
    for (const arg of args) {
      if (!arg.startsWith('of=')) continue;
      const target = arg.slice('of='.length);
      if (target.startsWith('/dev/') && !DD_SAFE_DEVICE_TARGETS.has(target)) {
        return { kind: 'dangerous', command: 'dd' };
      }
    }
    return dropped ? { kind: 'unanalyzable' } : undefined;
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
      if (optionsEnded) {
        operands.push(arg);
        continue;
      }
      if (arg === '--recursive') {
        recursive = true;
      } else if (arg === '--force') {
        force = true;
      } else if (arg === '--no-preserve-root') {
        noPreserveRoot = true;
      } else if (/^-[a-zA-Z]+$/.test(arg)) {
        if (/[rR]/.test(arg)) recursive = true;
        if (arg.includes('f')) force = true;
      } else {
        operands.push(arg);
      }
    }
    if (noPreserveRoot || recursive) {
      if (
        !noPreserveRoot &&
        !dropped &&
        operands.length > 0 &&
        operands.every(isSafeTempRmOperand)
      ) {
        return undefined;
      }
      return {
        kind: 'dangerous',
        command: noPreserveRoot ? 'rm --no-preserve-root' : force ? 'rm -rf' : 'rm -r',
      };
    }
    return dropped ? { kind: 'unanalyzable' } : undefined;
  }
  return undefined;
}

function normalizeCommandName(raw: string): string {
  return normalizeBashCommandName(raw);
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

function literalText(node: BashSyntaxNode): string | undefined {
  switch (node.type) {
    case 'word': {
      const raw = node.text;
      if (UNSAFE_OPERAND.test(raw)) return undefined;
      const unescaped = raw.replaceAll(/\\(.)/gs, '$1');
      return UNSAFE_OPERAND.test(unescaped) ? undefined : unescaped;
    }
    case 'number':
      return node.text;
    case 'raw_string': {
      if (node.text.length < 2) return undefined;
      const value = node.text.slice(1, -1);
      return UNSAFE_OPERAND.test(value) ? undefined : value;
    }
    case 'string': {
      let value = '';
      for (const child of node.children) {
        if (child.type === 'string_content') {
          value += child.text;
        } else if (child.isNamed) {
          return undefined;
        }
      }
      return UNSAFE_OPERAND.test(value) ? undefined : value;
    }
    default:
      return undefined;
  }
}

const PS_SIMPLE_DANGEROUS_COMMANDS: ReadonlySet<string> = new Set([
  'shutdown',
  'halt',
  'poweroff',
  'reboot',
  'bcdedit',
  'diskpart',
  'format',
  'restart-computer',
  'stop-computer',
  'format-volume',
  'clear-disk',
  'initialize-disk',
  'remove-partition',
  'resize-partition',
  'set-disk',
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
const PS_START_PROCESS_COMMANDS: ReadonlySet<string> = new Set(['start-process', 'saps', 'start']);
const PS_DOWNLOAD_EXPR_RE = /\b(?:invoke-webrequest|iwr|invoke-restmethod|irm|downloadstring|downloadfile)\b/i;
const PS_RAW_DEVICE_RE = /^(?:\/dev\/(?:sd|nvme|disk|hd|loop|mapper)|\\\\[.?]\\(?:physicaldrive|volume|harddisk))/i;
const PS_UNSAFE_OPERAND_RE = /[$*?[\]~]/;

function normalizePowerShellCommandName(raw: string): string {
  const normalized = normalizeCommandName(raw);
  return normalized.replace(/\.(?:exe|cmd|bat|com)$/i, '');
}

function analyzePowerShellSource(source: string, depth: number): DangerousVerdict | undefined {
  if (depth > MAX_NESTED_SHELL_DEPTH) return { kind: 'unanalyzable' };
  const split = splitPowerShellPipelines(source);
  if (split.unclosedQuote) return { kind: 'unanalyzable' };
  let unanalyzable = false;
  for (const pipeline of split.pipelines) {
    let sawDownloader = false;
    const stages = splitPowerShellPipeStages(pipeline);
    for (const stage of stages) {
      const trimmed = stage.trim();
      if (trimmed.length === 0 || trimmed.startsWith('#')) continue;
      const subexprs = extractPowerShellSubexpressions(trimmed);
      if (subexprs.unclosed) {
        unanalyzable = true;
      } else {
        for (const inner of subexprs.expressions) {
          const innerVerdict = analyzePowerShellSource(inner, depth + 1);
          if (innerVerdict?.kind === 'dangerous') return innerVerdict;
          if (innerVerdict?.kind === 'unanalyzable') unanalyzable = true;
        }
      }
      const tokenized = tokenizePowerShellForPolicy(trimmed);
      if (tokenized.tokens.length === 0) continue;
      const redirectTarget = findPowerShellRedirectTarget(tokenized.tokens);
      if (redirectTarget !== undefined && PS_RAW_DEVICE_RE.test(redirectTarget)) {
        return { kind: 'dangerous', command: 'raw-device-write' };
      }
      let startIdx = 0;
      if (tokenized.tokens[0] === '&' || tokenized.tokens[0] === '.') {
        startIdx = 1;
      }
      const rawCmd = tokenized.tokens[startIdx];
      if (rawCmd === undefined) {
        unanalyzable = true;
        continue;
      }
      if (rawCmd.startsWith('$') || rawCmd.startsWith('(') || rawCmd.startsWith('{')) {
        unanalyzable = true;
        continue;
      }
      const cmdName = normalizePowerShellCommandName(rawCmd);
      const args = tokenized.tokens.slice(startIdx + 1);
      if (PS_DOWNLOAD_COMMANDS.has(cmdName)) {
        sawDownloader = true;
      }
      const verdict = analyzePowerShellInvocation(
        cmdName,
        args,
        trimmed,
        sawDownloader,
        tokenized.hasUnsafeOperand,
        depth,
      );
      if (verdict?.kind === 'dangerous') return verdict;
      if (verdict?.kind === 'unanalyzable') unanalyzable = true;
    }
  }
  return unanalyzable ? { kind: 'unanalyzable' } : undefined;
}

function analyzePowerShellInvocation(
  name: string,
  args: readonly string[],
  rawStage: string,
  sawDownloader: boolean,
  hasUnsafeOperand: boolean,
  depth: number,
): DangerousVerdict | undefined {
  if (PS_EXEC_COMMANDS.has(name)) {
    if (sawDownloader || PS_DOWNLOAD_EXPR_RE.test(rawStage)) {
      return { kind: 'dangerous', command: name };
    }
    if (args.length === 0 || hasUnsafeOperand || depth >= MAX_NESTED_SHELL_DEPTH) {
      return { kind: 'unanalyzable' };
    }
    return analyzePowerShellSource(args.join(' '), depth + 1);
  }
  if (PS_NESTED_SHELLS.has(name)) {
    for (let i = 0; i < args.length; i += 1) {
      const arg = args[i]!;
      if (/^-(?:e|ec|enc|encoded|encodedcommand)$/i.test(arg)) {
        return { kind: 'dangerous', command: `${name} -EncodedCommand` };
      }
      if (/^-(?:c|cmd|command)$/i.test(arg)) {
        const rest = args.slice(i + 1).join(' ');
        if (rest.trim().length === 0 || depth >= MAX_NESTED_SHELL_DEPTH) {
          return { kind: 'unanalyzable' };
        }
        return analyzePowerShellSource(rest, depth + 1);
      }
    }
    return hasUnsafeOperand ? { kind: 'unanalyzable' } : undefined;
  }
  if (PS_CMD_SHELLS.has(name)) {
    const cmdIndex = args.findIndex((arg) => /^\/[ck]$/i.test(arg));
    if (cmdIndex >= 0) {
      const payload = args.slice(cmdIndex + 1).join(' ');
      if (payload.trim().length === 0 || depth >= MAX_NESTED_SHELL_DEPTH) {
        return { kind: 'unanalyzable' };
      }
      return analyzePowerShellSource(payload, depth + 1);
    }
    return undefined;
  }
  if (PS_START_PROCESS_COMMANDS.has(name)) {
    const filePath = extractStartProcessTarget(args);
    if (filePath !== undefined) {
      const targetName = normalizePowerShellCommandName(filePath);
      if (PS_SIMPLE_DANGEROUS_COMMANDS.has(targetName)) {
        return { kind: 'dangerous', command: targetName };
      }
      if (
        PS_NESTED_SHELLS.has(targetName) &&
        args.some((arg) => /^-(?:e|ec|enc|encoded|encodedcommand)$/i.test(arg))
      ) {
        return { kind: 'dangerous', command: `${targetName} -EncodedCommand` };
      }
    }
    return undefined;
  }
  if (PS_SIMPLE_DANGEROUS_COMMANDS.has(name)) {
    return { kind: 'dangerous', command: name };
  }
  if (PS_DELETE_COMMANDS.has(name)) {
    const recursive = args.some(
      (arg) => /^-(?:r|re|rec|recu|recur|recurs|recurse)$/i.test(arg) || /^\/s$/i.test(arg),
    );
    if (recursive) {
      const operands = collectPowerShellDeleteOperands(args);
      if (
        !hasUnsafeOperand &&
        operands.length > 0 &&
        operands.every((operand) => isSafeTempRmOperand(operand.replaceAll('\\', '/')))
      ) {
        return undefined;
      }
      return { kind: 'dangerous', command: `${name} -Recurse` };
    }
    return undefined;
  }
  return undefined;
}

function extractStartProcessTarget(args: readonly string[]): string | undefined {
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i]!;
    if (/^-(?:filepath|file):/i.test(arg)) {
      return arg.slice(arg.indexOf(':') + 1);
    }
    if (/^-(?:filepath|file)$/i.test(arg)) {
      return args[i + 1];
    }
  }
  return args.find((arg) => !arg.startsWith('-'));
}

function collectPowerShellDeleteOperands(args: readonly string[]): string[] {
  const operands: string[] = [];
  let ended = false;
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i]!;
    if (!ended && arg === '--') {
      ended = true;
      continue;
    }
    if (!ended && /^-(?:path|literalpath):/i.test(arg)) {
      const value = arg.slice(arg.indexOf(':') + 1);
      if (value.length > 0) operands.push(value);
      continue;
    }
    if (!ended && /^-(?:path|literalpath)$/i.test(arg)) {
      const next = args[i + 1];
      if (next !== undefined) {
        operands.push(next);
        i += 1;
      }
      continue;
    }
    if (!ended && /^-(?:filter|include|exclude|stream)$/i.test(arg)) {
      i += 1;
      continue;
    }
    if (!ended && (arg.startsWith('-') || /^\/[a-z]$/i.test(arg)) && arg !== '-') continue;
    operands.push(arg);
  }
  return operands;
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

function extractPowerShellSubexpressions(
  statement: string,
): { expressions: string[]; unclosed: boolean } {
  const expressions: string[] = [];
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
    if (ch === '$' && statement[i + 1] === '(') {
      let depth = 1;
      let j = i + 2;
      let subSingle = false;
      let subDouble = false;
      while (j < statement.length && depth > 0) {
        const c = statement[j]!;
        if (subSingle) {
          if (c === "'") {
            if (statement[j + 1] === "'") j += 1;
            else subSingle = false;
          }
        } else if (c === '`') {
          j += 1;
        } else if (subDouble) {
          if (c === '"') subDouble = false;
        } else if (c === "'") {
          subSingle = true;
        } else if (c === '"') {
          subDouble = true;
        } else if (c === '(') {
          depth += 1;
        } else if (c === ')') {
          depth -= 1;
        }
        j += 1;
      }
      if (depth !== 0) return { expressions, unclosed: true };
      expressions.push(statement.slice(i + 2, j - 1));
      i = j - 1;
    }
  }
  return { expressions, unclosed: false };
}

function tokenizePowerShellForPolicy(statement: string): {
  tokens: string[];
  hasUnsafeOperand: boolean;
} {
  const tokens: string[] = [];
  let current = '';
  let inSingle = false;
  let inDouble = false;
  let currentFromSingle = false;
  let hasUnsafeOperand = false;
  const flush = (): void => {
    if (current.length > 0) {
      if (!currentFromSingle && PS_UNSAFE_OPERAND_RE.test(current)) {
        hasUnsafeOperand = true;
      }
      tokens.push(current);
      current = '';
      currentFromSingle = false;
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
      if (current.length === 0) currentFromSingle = true;
      continue;
    }
    if (ch === '"') {
      inDouble = true;
      currentFromSingle = false;
      continue;
    }
    if (/\s/.test(ch)) {
      flush();
      continue;
    }
    currentFromSingle = false;
    current += ch;
  }
  flush();
  return { tokens, hasUnsafeOperand };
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
