import contentBlocksAndParams from './content-blocks-and-params';
import toolResultError from './tool-result-error';
import unsupportedThinkingEffort from './unsupported-thinking-effort';
import interleavedThinkingHistory from './interleaved-thinking-history';
import invalidResponseFormat from './invalid-response-format';
import redactedThinkingHistory from './redacted-thinking-history';
import thinkingToolHistory from './thinking-tool-history';
import unsupportedImage from './unsupported-image';
import foreignToolHistory from './foreign-tool-history';

export const anthropicEncodeFixtures = [
  contentBlocksAndParams,
  toolResultError,
  unsupportedThinkingEffort,
  thinkingToolHistory,
  interleavedThinkingHistory,
  redactedThinkingHistory,
  invalidResponseFormat,
  unsupportedImage,
  foreignToolHistory,
];
