import { parseSkillText } from '#/features/skill/catalog/parser';
import type { SkillDefinition } from '#/features/skill/catalog/types';

import CODE_GRAPH_BODY from './code-graph.md?raw';

const PSEUDO_PATH = 'builtin://code-graph';

const parsed = parseSkillText({
  skillMdPath: '/builtin/skills/code-graph.md',
  skillDirName: 'code-graph',
  source: 'builtin',
  text: CODE_GRAPH_BODY,
});

export const CODE_GRAPH_SKILL: SkillDefinition = {
  ...parsed,
  path: PSEUDO_PATH,
  dir: PSEUDO_PATH,
  metadata: {
    ...parsed.metadata,
    type: parsed.metadata.type ?? 'inline',
  },
};
