const GEMINI_CATALOGUED_PREFIXES = [
  'gemini-1.5-pro',
  'gemini-1.5-flash',
  'gemini-2.0-flash',
  'gemini-2.0-pro',
  'gemini-2.5-pro',
  'gemini-2.5-flash',
  'gemini-3-pro',
  'gemini-3-flash',
  'gemini-4-pro',
  'gemini-4-flash',
] as const;

const GEMINI_MULTIMODAL_TOOL_CAPABILITY = Object.freeze({
  image_in: true,
  video_in: true,
  audio_in: true,
  thinking: false,
  tool_use: true,
  pdf_in: true,
});

const GEMINI_THINKING_MULTIMODAL_TOOL_CAPABILITY = Object.freeze({
  image_in: true,
  video_in: true,
  audio_in: true,
  thinking: true,
  tool_use: true,
  pdf_in: true,
});

function geminiGeneration(normalized: string): number | undefined {
  const match = /^gemini-(\d+)[-._]/.exec(normalized);
  return match?.[1] === undefined ? undefined : Number.parseInt(match[1], 10);
}

export function getGoogleGenAIModelCapability(modelName: string) {
  const normalized = modelName.toLowerCase();
  if (!normalized.startsWith('gemini-')) return undefined;
  const generation = geminiGeneration(normalized);
  const catalogued =
    GEMINI_CATALOGUED_PREFIXES.some((prefix) => normalized.startsWith(prefix)) ||
    (generation !== undefined && generation >= 3);
  if (!catalogued) return undefined;

  if (
    (generation !== undefined && generation >= 3) ||
    normalized.startsWith('gemini-2.5-') ||
    normalized.includes('thinking')
  ) {
    return GEMINI_THINKING_MULTIMODAL_TOOL_CAPABILITY;
  }
  return GEMINI_MULTIMODAL_TOOL_CAPABILITY;
}
