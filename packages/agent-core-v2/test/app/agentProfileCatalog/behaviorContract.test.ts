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

it('requires carrying the whole request to completion instead of a first slice', () => {
  const clause = behaviorContractClause('act_and_verify');
  expect(clause.full).toContain('Ending the turn stops the work');
  expect(clause.full).toContain(
    'A checked todo, a written plan, or one passing narrow test is progress, not completion',
  );
  expect(clause.full).toContain('Never shrink scope');
});

it('forbids artificial rounds or batches that defer the rest of the task', () => {
  const clause = behaviorContractClause('act_and_verify');
  expect(clause.full).toContain('Do not split an authorized task into artificial rounds or batches');
  expect(clause.full).toContain('round- or batch-numbered progress logs');
  expect(clause.full).toContain('batch independent reads, edits, and checks into the same turn');
  expect(clause.full).toContain('never treat a round or batch boundary as a stopping point');
});

it('does not replace execution with feasibility debate or self-selected scope reduction', () => {
  const clause = behaviorContractClause('act_and_verify');
  expect(clause.full).toContain('Do not turn an execution request into a feasibility debate');
  expect(clause.full).toContain('choosing a smaller self-selected target to look productive');
  expect(clause.full).toContain('make the corresponding tool call in the same turn');
  expect(clause.full).toContain('A concrete blocker requires observable evidence from a tool or an external condition');
  expect(clause.full).toContain('Do not replace requested work with a smaller target');
});

it('puts the hardest work first instead of padding with easy fixes', () => {
  const clause = behaviorContractClause('hardest_first');
  expect(clause.full).toContain('Put the hardest work first');
  expect(clause.full).toContain('hardest, highest-risk, deepest in the dependency chain');
  expect(clause.full).toContain('identify and rank the real difficulties and root causes');
  expect(clause.full).toContain('never pick off easy small fixes to pad progress');
  expect(clause.full).toContain('instead of starting with copy edits, a single added null check');
});

it('requires stating a blocker on the hardest item before working around it', () => {
  const clause = behaviorContractClause('hardest_first');
  expect(clause.full).toContain('external dependency');
  expect(clause.full).toContain('the user has not authorized it');
  expect(clause.full).toContain('state the blocker and its impact before acting');
});

it('forbids dressing up completion with local tests or easy items', () => {
  const clause = behaviorContractClause('hardest_first');
  expect(clause.full).toContain('honestly separate the core difficulties you conquered');
  expect(clause.full).toContain('passing local unit tests or completing low-difficulty items');
  expect(clause.full).toContain('must not dress up the overall completion state');
});

it('requires reading code before editing and reading a module before reusing it', () => {
  const clause = behaviorContractClause('tools_and_repository_context');
  expect(clause.full).toContain('Grep and Glob locate code');
  expect(clause.full).toContain('Before editing, Read the affected file');
  expect(clause.full).toContain('Reuse an existing module only after reading its implementation');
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
