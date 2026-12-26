import cacheWrite from './cache-write';
import doneReconciliation from './done-reconciliation';
import reasoningSummaryParts from './reasoning-summary-parts';
import doneOnlyFunctionCall from './done-only-function-call';
import argumentsBeforeAdded from './arguments-before-added';
import functionCallFragments from './function-call-fragments';
import messagePhaseAndIds from './message-phase-and-ids';
import incomplete from './incomplete';
import invalidFunctionArguments from './invalid-function-arguments';
import multipleFunctionCalls from './multiple-function-calls';
import reasoningText from './reasoning-text';
import streamError from './stream-error';
import textAndReasoning from './text-and-reasoning';

export const openAIResponsesDecodeFixtures = [
  doneReconciliation,
  reasoningSummaryParts,
  messagePhaseAndIds,
  textAndReasoning,
  ...cacheWrite,
  reasoningText,
  functionCallFragments,
  doneOnlyFunctionCall,
  argumentsBeforeAdded,
  multipleFunctionCalls,
  incomplete,
  streamError,
  invalidFunctionArguments,
];
