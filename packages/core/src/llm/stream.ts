import { runLlmRequest, type LlmRunControl } from '@moonshot-ai/core/llm/policy/policy';
import type { LlmRequest } from '@moonshot-ai/core/llm/request';
import type { LlmRunEvent } from '@moonshot-ai/core/llm/response';
import { AsyncEventQueue } from '@moonshot-ai/core/utils/async-event-queue';

export function streamLlmRequest(
  request: LlmRequest,
  control: LlmRunControl,
): AsyncIterable<LlmRunEvent> {
  const events = new AsyncEventQueue<LlmRunEvent>();
  void runLlmRequest(request, {
    ...control,
    onEvent: (event) => {
      events.push(event);
      control.onEvent?.(event);
    },
  }).then(
    () => events.end(),
    (error) => events.fail(error),
  );
  return events;
}

