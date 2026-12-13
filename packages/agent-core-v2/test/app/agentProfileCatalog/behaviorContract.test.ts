import { expect, it } from 'bun:test';

import {
  behaviorContractClause,
  deliveredContractIds,
  missingContractIds,
  renderFullBehaviorContract,
} from '#/app/agentProfileCatalog/behaviorContract';

it('requires existing project tooling before a new pipeline', () => {
  const clause = behaviorContractClause('tools_and_repository_context');
  expect(clause.full).toContain('existing tool or documented command');
  expect(clause.full).toContain('instead of reimplementing its steps');
});

it('forbids guessing code or reasoning backward from an assumed target', () => {
  const clause = behaviorContractClause('tools_and_repository_context');
  expect(clause.full).toContain('Never guess any single line of code');
  expect(clause.full).toContain('never draw the target before shooting the arrow');
});

it('carries the safety_and_scope clause by default', () => {
  const projection = renderFullBehaviorContract();
  expect(projection.text).toContain('Weigh reversibility and blast radius before acting');
  expect(deliveredContractIds(projection, 'system')).toContain('safety_and_scope');
  expect(missingContractIds(projection)).toEqual([]);
});

it('suspends safety_and_scope and appends the unrestricted overlay in unrestricted mode', () => {
  const normal = renderFullBehaviorContract();
  const projection = renderFullBehaviorContract({ unrestricted: true });
  expect(projection.text).not.toContain('Weigh reversibility and blast radius before acting');
  expect(projection.text).toContain('Unrestricted mode is active');
  expect(deliveredContractIds(projection, 'system')).not.toContain('safety_and_scope');
  expect(missingContractIds(projection)).toEqual(['safety_and_scope']);
  expect(projection.text.length).not.toEqual(0);
  expect(projection.text).not.toEqual(normal.text);
});
