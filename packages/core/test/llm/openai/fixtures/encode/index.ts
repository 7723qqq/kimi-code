import basicTextAndParams from './basic-text-and-params';
import deepseekResponseFormatRejected from './deepseek-response-format-rejected';
import deepseekSamplingStripped from './deepseek-sampling-stripped';
import multimodalToolHistory from './multimodal-tool-history';
import passthrough from './passthrough';
import passthroughOtherModel from './passthrough-other-model';
import reasoningDetails from './reasoning-details';
import responseFormatAndToolText from './response-format-and-tool-text';
import reasoningOnlyAssistant from './reasoning-only-assistant';

export const openAIEncodeFixtures = [
  basicTextAndParams,
  deepseekSamplingStripped,
  deepseekResponseFormatRejected,
  multimodalToolHistory,
  passthrough,
  passthroughOtherModel,
  reasoningDetails,
  responseFormatAndToolText,
  reasoningOnlyAssistant,
];
