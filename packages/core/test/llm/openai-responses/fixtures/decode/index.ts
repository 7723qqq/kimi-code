import doneReconciliation from './done-reconciliation';
import doneOnlyFunctionCall from './done-only-function-call';
import argumentsBeforeAdded from './arguments-before-added';
import functionCallFragments from './function-call-fragments';
import messagePhaseAndIds from './message-phase-and-ids';
import incomplete from './incomplete';
import invalidFunctionArguments from './invalid-function-arguments';
import multipleFunctionCalls from './multiple-function-calls';
import streamError from './stream-error';
import textAndReasoning from './text-and-reasoning';

export const openAIResponsesDecodeFixtures = [
  doneReconciliation,
  messagePhaseAndIds,
  textAndReasoning,
  functionCallFragments,
  doneOnlyFunctionCall,
  argumentsBeforeAdded,
  multipleFunctionCalls,
  incomplete,
  streamError,
  invalidFunctionArguments,
];
