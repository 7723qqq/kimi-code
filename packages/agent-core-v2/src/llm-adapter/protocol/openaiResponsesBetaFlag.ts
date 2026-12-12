import { type FlagDefinitionInput, registerFlagDefinition } from '#/app/flag/flagRegistry';

export const OPENAI_RESPONSES_BETA_FLAG_ID = 'openai_responses_beta';
export const OPENAI_RESPONSES_BETA_FLAG_ENV = 'KIMI_CODE_EXPERIMENTAL_OPENAI_RESPONSES_BETA';

export const openAIResponsesBetaFlag: FlagDefinitionInput = {
  id: OPENAI_RESPONSES_BETA_FLAG_ID,
  title: 'OpenAI Responses API (Beta)',
  description:
    'Enable OpenAI Responses API beta support (background persistent reasoning, clock tool, and retrieve polling) without affecting the stable Responses path.',
  env: OPENAI_RESPONSES_BETA_FLAG_ENV,
  stages: {
    tui: 'experimental',
    desktop: 'experimental',
    web: 'experimental',
  },
  effectTiming: 'immediate',
};

registerFlagDefinition(openAIResponsesBetaFlag);
