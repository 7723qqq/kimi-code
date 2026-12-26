import { MCP_OAUTH_AUTHORIZATION_URL_TOOL_UPDATE, type Event } from '@moonshot-ai/kimi-code-sdk/lite';

type ToolProgressEvent = Extract<Event, { type: 'tool.progress' }>;
type ToolUpdate = ToolProgressEvent['update'] & {
  readonly customKind?: string;
  readonly customData?: unknown;
};

interface McpOAuthAuthorizationUrlUpdateData {
  readonly serverName: string;
  readonly authorizationUrl: string;
  readonly expiresAt?: number;
}

export type OpenUrl = (url: string) => void;

export class McpOAuthAuthorizationUrlOpener {
  private readonly openedAuthorizationUrls = new Set<string>();

  constructor(private readonly openUrl: OpenUrl) {}

  handleToolProgress(event: Pick<ToolProgressEvent, 'toolCallId' | 'update'>): void {
    const update = parseMcpOAuthAuthorizationUrlUpdate(event.update);
    if (update === undefined) return;
    this.openOnce(event.toolCallId, update.authorizationUrl);
  }

  handleToolUpdated(event: {
    readonly toolCallId: string;
    readonly fields: Readonly<Record<string, unknown>>;
  }): void {
    const update = parseMcpOAuthAuthorizationUrlToolUpdate(event.fields);
    if (update === undefined) return;
    this.openOnce(event.toolCallId, update.authorizationUrl);
  }

  private openOnce(toolCallId: string, authorizationUrl: string): void {
    const key = `${toolCallId}\0${authorizationUrl}`;
    if (this.openedAuthorizationUrls.has(key)) return;
    this.openedAuthorizationUrls.add(key);
    this.openUrl(authorizationUrl);
  }
}

export function parseMcpOAuthAuthorizationUrlToolUpdate(
  fields: Readonly<Record<string, unknown>>,
): Pick<McpOAuthAuthorizationUrlUpdateData, 'serverName' | 'authorizationUrl'> | undefined {
  const data = fields[MCP_OAUTH_AUTHORIZATION_URL_TOOL_UPDATE];
  if (!isRecord(data)) return undefined;
  const serverName = data['serverName'];
  const authorizationUrl = data['authorizationUrl'];
  if (typeof serverName !== 'string' || serverName.length === 0) return undefined;
  if (typeof authorizationUrl !== 'string' || authorizationUrl.length === 0) return undefined;
  if (!isHttpUrl(authorizationUrl)) return undefined;
  return { serverName, authorizationUrl };
}

export function parseMcpOAuthAuthorizationUrlUpdate(
  update: ToolUpdate,
): Pick<McpOAuthAuthorizationUrlUpdateData, 'serverName' | 'authorizationUrl'> | undefined {
  if (update.kind !== 'custom') return undefined;
  if (update.customKind !== MCP_OAUTH_AUTHORIZATION_URL_TOOL_UPDATE) return undefined;
  const data = update.customData;
  if (!isRecord(data)) return undefined;
  const serverName = data['serverName'];
  const authorizationUrl = data['authorizationUrl'];
  if (typeof serverName !== 'string' || serverName.length === 0) return undefined;
  if (typeof authorizationUrl !== 'string' || authorizationUrl.length === 0) return undefined;
  if (!isHttpUrl(authorizationUrl)) return undefined;
  return { serverName, authorizationUrl };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isHttpUrl(value: string): boolean {
  try {
    const url = new URL(value);
    return url.protocol === 'http:' || url.protocol === 'https:';
  } catch {
    return false;
  }
}
