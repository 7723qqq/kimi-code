import cacheUsage from './cache-usage';
import redactedThinking from './redacted-thinking';
import refusal from './refusal';
import textAndThinking from './text-and-thinking';
import streamErrorEvent from './stream-error-event';
import toolUseFragments from './tool-use-fragments';

export const anthropicDecodeFixtures = [
  textAndThinking,
  toolUseFragments,
  redactedThinking,
  cacheUsage,
  refusal,
  streamErrorEvent,
];
