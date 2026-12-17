import { registerConfigSection } from '#/app/config/configSectionContributions';

import { HooksConfigSchema, hooksFromToml, hooksToToml } from './hookConfig';

export { HookDefSchema, HooksConfigSchema, hooksFromToml, hooksToToml } from './hookConfig';
export type { HookDefConfig } from './hookConfig';

export const HOOKS_SECTION = 'hooks';

registerConfigSection(HOOKS_SECTION, HooksConfigSchema, {
  fromToml: hooksFromToml,
  toToml: hooksToToml,
});
