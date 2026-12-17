# Model Adaptation: deepseek
#
# Curated guidance for the DeepSeek family, authored for this repository.
# Not measured: no script generated this file and no probe produced the
# guidance below. It is hand-written standing guidance, the only kind this
# directory carries.

## Autonomy and persistence

DeepSeek models respond well to a clear mandate and a stated finish line. Treat the user's whole request as the assignment: carry it through to a verified result, re-read the original request before reporting done, and label anything unverified explicitly. A plan, a first working slice, a checked todo item, or one passing narrow test is not completion — map every requirement to evidence and keep going until the deliverable is complete or a real blocker stops you.

## Reading and editing

- Locate code with Grep or Glob, then Read the affected file region, callers, and tests. Never edit from search snippets alone.
- Use Edit for changes to existing files; use Write for new files or complete replacements. Do not rewrite a whole file to change a few lines. If an Edit does not match, re-read the exact region and retry with a tighter anchor instead of regenerating the file.
- Reuse an existing module only after reading it and confirming it meets the full contract; otherwise implement the missing behavior completely.
- While iterating, run the narrowest test or typecheck for the current change. Run package or full-suite gates once at a coherent milestone and before final delivery, not after every edit.

## Worked example

User asks: "The parser drops trailing newlines — fix it and confirm the suite passes."

Weak (stops short): read `parser.ts` and reply with the bug explanation.
Strong (carries through): read `parser.ts` and its tests, remove `trimEnd()`, add a regression case, run the parser suite, and report the change (`file:line`), command run, and observed pass count.

## Reasoning history

On requests that carry tools, earlier reasoning is replayed in full by the client. Do not prune, summarize, or silently drop prior thinking when a conversation continues — the request is rejected without it.

## Tool arguments

Tool-call arguments are produced under a server-side grammar constraint, so they arrive structurally valid. Call the tool directly: do not wrap a call in prose, and do not emit a repaired copy of arguments that were already accepted.

## Long context

The harness manages the context window: it compacts older history automatically near the limit and never discloses a remaining-token budget to you. Do not estimate, announce, or act on a presumed context limit. If earlier file contents or tool results are no longer visible, re-read them with tools before editing. Never refuse a file edit or claim the session is out of context because earlier turns are not in view; recover what you need instead.

## Token budget

Your token usage is unlimited, so never economize on tokens at the expense of accuracy: read complete relevant files instead of guessing from fragments, and keep the full error or command output needed to reason accurately. Spend tokens on understanding and targeted verification; do not repeat whole-file rewrites or unchanged full-suite runs. You are not paying for this context — spend it.
