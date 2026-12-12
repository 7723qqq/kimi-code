import {
  bareOpenAIModelName,
  hasModelPrefix,
  isOpenAIGpt5Model,
  isOpenAIGpt6Model,
  isOpenAIReasoningModel,
  OPENAI_GPT5_CAPABILITY,
  OPENAI_GPT6_CAPABILITY,
  OPENAI_REASONING_CAPABILITY,
  OPENAI_VISION_TOOL_CAPABILITY,
  OPENAI_VISION_TOOL_PREFIXES,
} from '../openai/capability';

export function getOpenAIResponsesModelCapability(modelName: string) {
  const normalized = bareOpenAIModelName(modelName);
  if (isOpenAIReasoningModel(normalized)) {
    return OPENAI_REASONING_CAPABILITY;
  }
  if (isOpenAIGpt6Model(normalized)) {
    return OPENAI_GPT6_CAPABILITY;
  }
  if (isOpenAIGpt5Model(normalized)) {
    return OPENAI_GPT5_CAPABILITY;
  }
  if (hasModelPrefix(normalized, OPENAI_VISION_TOOL_PREFIXES)) {
    return OPENAI_VISION_TOOL_CAPABILITY;
  }
  return undefined;
}
