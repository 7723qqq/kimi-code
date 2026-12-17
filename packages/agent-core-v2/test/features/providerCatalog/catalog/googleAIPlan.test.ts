import http from 'node:http';
import { describe, expect, it } from 'bun:test';

import type { LlmFetch } from '@moonshot-ai/core/llm/endpoint';
import { contentsOf } from '@moonshot-ai/core/llm/requester';
import { resetLlmConnections } from '@moonshot-ai/core/llm/transport/headers-timeout';
import type { Model } from '#/features/providerCatalog/catalog/model/catalog';
import { ProviderCatalogService } from '#/features/providerCatalog/catalog/providerCatalogService';
import { coreProviderRequesters, getProviderDefinition } from '#/features/providerCatalog/catalog/provider/provider-definition';
import { routeFor } from '#/features/providerCatalog/catalog/requester';

async function startPingServer() {
  const remotePorts: number[] = [];
  const server = http.createServer((req, res) => {
    remotePorts.push(req.socket.remotePort ?? 0);
    res.writeHead(200);
    res.end('ok');
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const address = server.address();
  if (address === null || typeof address === 'string') {
    throw new Error('Expected IPv4 server address');
  }
  return {
    url: `http://127.0.0.1:${String(address.port)}/ping`,
    remotePorts,
    close: () => server.close(),
  };
}

function googleModel(providerType?: string): Model {
  return {
    id: 'm-google',
    aliases: [],
    protocol: 'google-genai',
    spec: {
      provider: providerType ?? 'google-genai',
      name: 'gemini-test',
      capability: {
        image_in: false,
        video_in: false,
        audio_in: false,
        thinking: false,
        tool_use: true,
      },
      thinking: { alwaysThinking: false },
      maxContextSize: 128000,
    },
    endpoint: { headers: {} },
    providerType,
    providerName: providerType ?? 'google-genai',
  };
}

function requireFetchFn(fetchFn: LlmFetch | undefined): LlmFetch {
  if (fetchFn === undefined) {
    throw new Error('Expected endpoint fetch');
  }
  return fetchFn;
}

describe('google-ai-plan provider definition', () => {
  it('registers the plan requester and its per-user quota endpoint', () => {
    const definition = getProviderDefinition('google-ai-plan', 'google-genai');
    expect(definition).toBeDefined();
    expect(definition?.requester).toBe(coreProviderRequesters.googleAIPlan);
    expect(definition?.endpoint?.defaultBaseUrl).toBe(
      'https://generativelanguage.googleapis.com/v1beta',
    );
  });

  it('rejects antigravity models explicitly instead of misrouting them to the openai preset', () => {
    expect(() => routeFor({ protocol: 'antigravity', id: 'agy/model' } as never, coreProviderRequesters)).toThrow(
      'antigravity protocol',
    );
  });

  it('wires endpoint fetch for google-genai and google-ai-plan and resets pooled sockets on config reload', async () => {
    resetLlmConnections();
    const service = new ProviderCatalogService();
    const genAI = service.createRequester(googleModel());
    const aiPlan = service.createRequester(googleModel('google-ai-plan'));
    expect(typeof contentsOf(genAI).endpoint?.fetch).toBe('function');
    expect(typeof contentsOf(aiPlan).endpoint?.fetch).toBe('function');

    const server = await startPingServer();
    try {
      const fetchFn = requireFetchFn(contentsOf(genAI).endpoint?.fetch);
      await (await fetchFn(server.url)).text();
      await new Promise<void>((resolve) => setImmediate(resolve));
      await (await fetchFn(server.url)).text();
      expect(server.remotePorts[1]).toBe(server.remotePorts[0]);

      service.notifyConfigChanged();
      await (await fetchFn(server.url)).text();
      expect(server.remotePorts[2]).not.toBe(server.remotePorts[1]);
    } finally {
      resetLlmConnections();
      server.close();
    }
  });
});
