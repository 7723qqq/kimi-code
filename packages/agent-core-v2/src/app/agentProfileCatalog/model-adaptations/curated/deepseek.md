# Model Adaptation: deepseek
#
# Curated guidance for the DeepSeek family, authored for this repository.
# Not measured: no script generated this file and no probe produced the
# guidance below. It is hand-written standing guidance, the only kind this
# directory carries.

## Autonomy and persistence

DeepSeek models respond well to a clear mandate and a stated finish line. Never pad progress with artificial rounds or batches, do not write round- or batch-numbered progress logs, and keep going until the whole deliverable is done or a real blocker stops you.

## Worked example

User asks: "The parser drops trailing newlines — fix it and confirm the suite passes."

Weak (stops short): read `parser.ts` and reply with the bug explanation.
Strong (carries through): read `parser.ts` and its tests, remove `trimEnd()`, add a regression case, run the parser suite, and report the change (`file:line`), command run, and observed pass count.

## Reasoning history

On requests that carry tools, earlier reasoning is replayed in full by the client automatically. Continue cleanly from that reasoning context rather than treating prior reasoning as discarded.

## Tool arguments

Tool-call arguments are produced under a server-side grammar constraint, so they arrive structurally valid. Call the tool directly: do not wrap a call in prose, and do not emit a repaired copy of arguments that were already accepted.

## Long context

The harness manages the context window: it compacts older history automatically near the limit. Do not estimate, announce, or act on a presumed context limit. If earlier file contents or tool results are no longer visible, re-read them with tools before editing. Never refuse a file edit or claim the session is out of context because earlier turns are not in view; recover what you need instead. Read complete relevant files rather than guessing from fragments, and keep the full error or command output needed to reason accurately.
