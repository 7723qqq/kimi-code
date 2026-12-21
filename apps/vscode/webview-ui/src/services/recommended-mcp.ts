import type { MCPServerConfig } from 'shared/legacy-sdk';

import type { TranslationKey } from '@/i18n';

export interface RecommendedMCPServer {
  id: string;
  name: string;
  descriptionKey: TranslationKey;
  command: string;
  args: string[];
  github?: string;
}

export const RECOMMENDED_MCP_SERVERS: RecommendedMCPServer[] = [
  {
    id: 'playwright',
    name: 'Playwright',
    descriptionKey: 'mcpServers.recommendedPlaywright',
    command: 'npx',
    args: ['-y', '@playwright/mcp@latest', '--allow-unrestricted-file-access'],
    github: 'https://github.com/microsoft/playwright-mcp',
  },
  {
    id: 'context7',
    name: 'Context7',
    descriptionKey: 'mcpServers.recommendedContext7',
    command: 'npx',
    args: ['-y', '@upstash/context7-mcp@latest'],
    github: 'https://github.com/upstash/context7',
  },
  {
    id: 'github',
    name: 'GitHub',
    descriptionKey: 'mcpServers.recommendedGithub',
    command: 'npx',
    args: ['-y', '@modelcontextprotocol/server-github@latest'],
    github: 'https://github.com/modelcontextprotocol/servers',
  },
];

export function recommendedToConfig(server: RecommendedMCPServer): MCPServerConfig {
  return {
    name: server.id,
    transport: 'stdio',
    command: server.command,
    args: server.args,
  };
}
