import type { ModelLegality } from '@moonshot-ai/core/llm/protocol/rules/model';

export const openAIResponsesModelLegality: ModelLegality = {
  sampling: ['temperature', 'topP'],
};
