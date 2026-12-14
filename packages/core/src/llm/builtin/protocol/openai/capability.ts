export const OPENAI_REASONING_CAPABILITY = Object.freeze({
  image_in: false,
  video_in: false,
  audio_in: false,
  thinking: true,
  tool_use: true,
});

export const OPENAI_GPT5_CAPABILITY = Object.freeze({
  image_in: true,
  video_in: false,
  audio_in: false,
  thinking: true,
  tool_use: true,
  pdf_in: true,
});

export const OPENAI_GPT6_CAPABILITY = Object.freeze({
  image_in: true,
  video_in: false,
  audio_in: false,
  thinking: true,
  tool_use: true,
  pdf_in: true,
});

export const OPENAI_VISION_TOOL_CAPABILITY = Object.freeze({
  image_in: true,
  video_in: false,
  audio_in: false,
  thinking: false,
  tool_use: true,
  pdf_in: true,
});

export const OPENAI_TEXT_TOOL_CAPABILITY = Object.freeze({
  image_in: false,
  video_in: false,
  audio_in: false,
  thinking: false,
  tool_use: true,
});

export const OPENAI_VISION_TOOL_PREFIXES = [
  'gpt-4o',
  'gpt-4-turbo',
  'gpt-4.1',
  'gpt-4.5',
  'chatgpt-4o',
] as const;

export function bareOpenAIModelName(modelName: string): string {
  const normalized = modelName.toLowerCase();
  return normalized.split('/').at(-1) ?? normalized;
}

export function isOpenAIGpt5Model(normalizedModelName: string): boolean {
  return (
    normalizedModelName === 'gpt-5' ||
    normalizedModelName.startsWith('gpt-5-') ||
    normalizedModelName.startsWith('gpt-5.')
  );
}

export function isOpenAIGpt6Model(normalizedModelName: string): boolean {
  return (
    normalizedModelName === 'gpt-6' ||
    normalizedModelName.startsWith('gpt-6-') ||
    normalizedModelName.startsWith('gpt-6.')
  );
}

export function isOpenAIReasoningModel(normalizedModelName: string): boolean {
  return /^o\d/.test(normalizedModelName);
}

export function hasModelPrefix(modelName: string, prefixes: readonly string[]): boolean {
  return prefixes.some((prefix) => modelName.startsWith(prefix));
}

export function getOpenAILegacyModelCapability(modelName: string) {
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
  if (normalized.startsWith('gpt-3.5-turbo')) {
    return OPENAI_TEXT_TOOL_CAPABILITY;
  }
  return undefined;
}
