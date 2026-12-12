import { parseAnthropicModelVersion } from './legalize';

const ANTHROPIC_VISION_TOOL_CAPABILITY = Object.freeze({
  image_in: true,
  video_in: false,
  audio_in: false,
  thinking: false,
  tool_use: true,
  pdf_in: true,
});

const ANTHROPIC_THINKING_VISION_TOOL_CAPABILITY = Object.freeze({
  image_in: true,
  video_in: false,
  audio_in: false,
  thinking: true,
  tool_use: true,
  pdf_in: true,
});

export function getAnthropicModelCapability(modelName: string) {
  const normalized = modelName.toLowerCase();
  const version = parseAnthropicModelVersion(normalized);
  if (version !== null) {
    if (version.family === 'fable' || version.family === 'mythos') {
      return version.major >= 5 ? ANTHROPIC_THINKING_VISION_TOOL_CAPABILITY : undefined;
    }
    return version.major >= 4
      ? ANTHROPIC_THINKING_VISION_TOOL_CAPABILITY
      : ANTHROPIC_VISION_TOOL_CAPABILITY;
  }
  if (normalized.includes('claude-fable') || normalized.includes('claude-mythos')) {
    return ANTHROPIC_THINKING_VISION_TOOL_CAPABILITY;
  }
  return undefined;
}
