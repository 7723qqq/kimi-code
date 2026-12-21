# Model Adaptation: deepseek
#
# Curated guidance for the DeepSeek family, authored for this repository.
# Not measured: no script generated this file and no probe produced the
# guidance below. It is hand-written standing guidance, the only kind this
# directory carries.

## Autonomy and persistence

DeepSeek models respond well to a clear mandate and a stated finish line. Treat the user's whole request as the assignment: carry it through to a verified result, re-read the original request before reporting done, and label anything unverified explicitly. A plan, a first working slice, a checked todo item, or one passing narrow test is not completion — map every requirement to evidence and keep going until the deliverable is complete or a real blocker stops you.

Never pad progress with artificial rounds or batches: do not split work that can be done in one pass into dozens of numbered rounds or batches, and do not write round- or batch-numbered progress logs that leave the rest for later. Batch independent reads, edits, and checks into the same turn and keep going until the whole deliverable is done.

## Reading and editing

- Locate code with Grep or Glob, then Read the affected file region, callers, and tests. Never edit from search snippets alone.
- Use Edit for changes to existing files; use Write for new files or complete replacements. Do not rewrite a whole file to change a few lines. If an Edit does not match, re-read the exact region and retry with a tighter anchor instead of regenerating the file.
- Reuse an existing module only after reading it and confirming it meets the full contract; otherwise implement the missing behavior completely.
- Finish the full set of changes before verifying; then run the narrowest test or typecheck that can falsify the completed work. Run package or full-suite gates once before final delivery, not after every edit.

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
