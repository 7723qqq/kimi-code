import type { Theme } from 'cli-highlight';

import { currentTheme } from './theme';

export const codeHighlightTheme: Theme = {
  string: (code) => code,
  regexp: (code) => code,
  addition: (code) => currentTheme.fg('diffAdded', code),
  deletion: (code) => currentTheme.fg('diffRemoved', code),
};
