import { type FlagDefinitionInput, registerFlagDefinition } from '#/app/flag/flagRegistry';
import { OPENAI_RESPONSES_BETA_FLAG_ID } from '#/app/flag/openaiResponsesBeta';

export { OPENAI_RESPONSES_BETA_FLAG_ID } from '#/app/flag/openaiResponsesBeta';
export const OPENAI_RESPONSES_BETA_FLAG_ENV = 'KIMI_CODE_EXPERIMENTAL_OPENAI_RESPONSES_BETA';

export const openAIResponsesBetaFlag: FlagDefinitionInput = {
  id: OPENAI_RESPONSES_BETA_FLAG_ID,
  title: 'OpenAI Responses API (Beta)',
  description:
    'Enable experimental OpenAI Responses background requests and polling without changing the stable Responses path.',
  env: OPENAI_RESPONSES_BETA_FLAG_ENV,
  stages: {
    tui: 'experimental',
    desktop: 'experimental',
    web: 'experimental',
  },
  effectTiming: 'immediate',
};

registerFlagDefinition(openAIResponsesBetaFlag);
