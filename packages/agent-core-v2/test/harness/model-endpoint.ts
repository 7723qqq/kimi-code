import {
  contentsOf,
  requesterContents,
  type InitializedLlmRequester,
  type LlmRequestPart,
} from '@moonshot-ai/core/llm/requester';
import { afterEach } from 'bun:test';

import { isError2 } from '#/_base/errors/errors';

export interface TestModelEndpoint {
  readonly fetch: typeof fetch;
}

const NO_MODEL_HELP =
  'This test agent has no model. Give it one with useTestkitModel() or testkitAgentFixtures() and pass { model } to createTestAgent before it sends a request.';

const requestsWithoutModel: string[] = [];

export function takeRequestsWithoutModel(): string[] {
  return requestsWithoutModel.splice(0);
}

afterEach(() => {
  const requests = takeRequestsWithoutModel();
  if (requests.length > 0) {
    throw new Error(`${NO_MODEL_HELP} ${String(requests.length)} request(s) reached it: ${requests.join(', ')}`);
  }
});

export const noModelEndpoint: TestModelEndpoint = {
  fetch: ((input: Parameters<typeof fetch>[0]) => {
    requestsWithoutModel.push(requestUrl(input));
    return Response.json(
      { error: { message: NO_MODEL_HELP, type: 'invalid_request_error' } },
      { status: 400 },
    );
  }) as unknown as typeof fetch,
};

export function failingModelEndpoint(message: string): TestModelEndpoint {
  return { fetch: (() => Promise.reject(new Error(message))) as unknown as typeof fetch };
}

export function withModelEndpoint(initial: InitializedLlmRequester, endpoint: TestModelEndpoint): InitializedLlmRequester {
  return {
    [requesterContents]: contentsOf(initial),
    with: ((part: LlmRequestPart) =>
      withModelEndpoint(initial.with(part as never), endpoint)) as InitializedLlmRequester['with'],
    request: (rest) => initial.with({ endpoint: { fetch: endpoint.fetch } }).request(rest),
    generate: async (rest, control) => {
      let directError: Error | undefined;
      const directAbort = new AbortController();
      const signal = AbortSignal.any([control.signal, directAbort.signal]);
      const interceptFetch = (async (input: Parameters<typeof fetch>[0], init?: Parameters<typeof fetch>[1]) => {
        try {
          return await endpoint.fetch(input, init);
        } catch (error) {
          if (isError2(error)) {
            directError = error;
            directAbort.abort(error);
          }
          throw error;
        }
      }) as unknown as typeof fetch;
      const outcome = await initial.with(rest).with({ endpoint: { fetch: interceptFetch } }).generate({}, {
        ...control,
        signal,
        onEvent: (event) => {
          if (directError !== undefined && event.type === 'llm.ended') return;
          control.onEvent?.(event);
        },
      });
      if (directError !== undefined) throw directError;
      return outcome;
    },
  };
}

function requestUrl(input: Parameters<typeof fetch>[0]): string {
  if (typeof input === 'string') return input;
  return input instanceof URL ? input.href : input.url;
}
