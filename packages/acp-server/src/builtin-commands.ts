import type { AvailableCommand } from '@agentclientprotocol/sdk';
import type {
  AgentHandle,
  AgentTaskInfo,
  Klient,
  McpServerEntry,
  SessionHandle,
  UsageStatus,
} from '@moonshot-ai/klient';
import { t } from '@moonshot-ai/kimi-i18n';

/**
 * ACP-owned built-in slash commands. Advertised in
 * `available_commands_update` and executed locally by the host (see
 * {@link runBuiltinSlashCommand}) — they never reach the model as prompt
 * text.
 */
export function acpBuiltinSlashCommands(): readonly AvailableCommand[] {
  return [
    {
      name: 'compact',
      description: t('acp.commands.compact.description'),
      input: { hint: t('acp.commands.compact.hint') },
    },
    {
      name: 'status',
      description: t('acp.commands.status.description'),
    },
    {
      name: 'usage',
      description: t('acp.commands.usage.description'),
    },
    {
      name: 'mcp',
      description: t('acp.commands.mcp.description'),
    },
    {
      name: 'tasks',
      description: t('acp.commands.tasks.description'),
    },
    {
      name: 'help',
      description: t('acp.commands.help.description'),
    },
  ];
}

export type AcpBuiltinSlashCommandName = 'compact' | 'status' | 'usage' | 'mcp' | 'tasks' | 'help';

export const ACP_BUILTIN_SLASH_COMMANDS: readonly AvailableCommand[] =
  acpBuiltinSlashCommands();

export const ACP_BUILTIN_SLASH_COMMAND_NAMES = new Set<string>([
  'compact',
  'status',
  'usage',
  'mcp',
  'tasks',
  'help',
]);

export function isAcpBuiltinSlashCommand(name: string): name is AcpBuiltinSlashCommandName {
  return ACP_BUILTIN_SLASH_COMMAND_NAMES.has(name);
}

/**
 * Everything a builtin command needs from the session: live klient handles
 * plus the ACP-side session snapshot (model / thinking / mode are seeded and
 * maintained by `AcpSession`, not re-queried here).
 */
export interface BuiltinCommandDeps {
  readonly klient: Klient;
  readonly session: SessionHandle;
  readonly agent: AgentHandle;
  readonly sessionId: string;
  readonly modelId: string;
  readonly thinkingEnabled: boolean;
  readonly modeId: string;
  /** Current merged palette (builtins + engine skills + host commands). */
  readonly availableCommands: readonly AvailableCommand[];
}

/**
 * Execute an ACP builtin slash command and return the text to send back to
 * the client as one `agent_message_chunk`. No LLM turn is launched — the
 * text is rendered from live engine/klient state. `args` is the raw text
 * after the command name (only `/compact` consumes it, as the optional
 * summarization instruction).
 */
export async function runBuiltinSlashCommand(
  name: AcpBuiltinSlashCommandName,
  deps: BuiltinCommandDeps,
  args = '',
): Promise<string> {
  switch (name) {
    case 'help':
      return helpText(deps.availableCommands);
    case 'status':
      return statusText(await deps.session.get(), deps);
    case 'usage':
      return usageText(
        await deps.agent.getUsage(),
        await deps.agent.getContext(),
        (await deps.klient.global.kosong.listModels()).find((item) => item.model === deps.modelId)
          ?.max_context_size,
      );
    case 'tasks':
      return tasksText(await deps.agent.getTasks({ activeOnly: true }));
    case 'mcp':
      return mcpText(await deps.agent.getMcpServers());
    case 'compact': {
      // `begin` is fire-and-forget: the compaction runs as a background LLM
      // task on the engine side, so confirm the trigger instead of awaiting
      // the result. Engine refusals (empty history, active turn) throw and
      // are surfaced by the caller as `/compact failed: …`.
      const started = await deps.agent.compact({
        instruction: args === '' ? undefined : args,
      });
      return started
        ? t('acp.commands.compact.started')
        : t('acp.commands.compact.alreadyRunning');
    }
  }
}

function helpText(commands: readonly AvailableCommand[]): string {
  const lines = commands.map((command) => `/${command.name} — ${command.description}`);
  return [t('acp.commands.help.availableCommands'), ...lines].join('\n');
}

function statusText(
  meta: { readonly title?: string; readonly cwd?: string },
  deps: BuiltinCommandDeps,
): string {
  const lines = [
    t('acp.commands.status.session', { id: deps.sessionId }),
    t('acp.commands.status.model', {
      model: deps.modelId === '' ? t('acp.commands.status.unbound') : deps.modelId,
      thinking: deps.thinkingEnabled
        ? t('acp.commands.status.thinkingOn')
        : t('acp.commands.status.thinkingOff'),
    }),
    t('acp.commands.status.mode', { mode: deps.modeId }),
    t('acp.commands.status.workingDirectory', {
      cwd: meta.cwd ?? t('acp.commands.status.unknown'),
    }),
  ];
  if (meta.title !== undefined && meta.title !== '') {
    lines.splice(1, 0, t('acp.commands.status.title', { title: meta.title }));
  }
  return lines.join('\n');
}

function usageText(
  usage: UsageStatus,
  context: { readonly tokenCount: number },
  contextSize: number | undefined,
): string {
  const lines = [
    contextSize !== undefined
      ? t('acp.commands.usage.contextWithLimit', {
          used: context.tokenCount,
          limit: contextSize,
          percent: Math.round((context.tokenCount / contextSize) * 100),
        })
      : t('acp.commands.usage.context', { used: context.tokenCount }),
  ];
  const total = usage.total;
  if (total === undefined) {
    lines.push(t('acp.commands.usage.totalNone'));
  } else {
    const input =
      total.inputOther + (total.inputCacheRead ?? 0) + (total.inputCacheCreation ?? 0);
    lines.push(
      t('acp.commands.usage.total', {
        input,
        output: total.output,
      }),
    );
  }
  return lines.join('\n');
}

function tasksText(tasks: readonly AgentTaskInfo[]): string {
  if (tasks.length === 0) return t('acp.commands.tasks.none');
  const lines = tasks.map((task) =>
    t('acp.commands.tasks.line', {
      id: task.taskId,
      description: task.description,
      status: task.status,
    }),
  );
  return [t('acp.commands.tasks.header', { count: tasks.length }), ...lines].join('\n');
}

function mcpText(servers: readonly McpServerEntry[]): string {
  if (servers.length === 0) return t('acp.commands.mcp.none');
  const lines = servers.map((server) => {
    const line = t('acp.commands.mcp.line', {
      name: server.name,
      transport: server.transport,
      status: server.status,
      count: server.toolCount,
    });
    return server.error !== undefined && server.error !== '' ? `${line} — ${server.error}` : line;
  });
  return [t('acp.commands.mcp.header', { count: servers.length }), ...lines].join('\n');
}