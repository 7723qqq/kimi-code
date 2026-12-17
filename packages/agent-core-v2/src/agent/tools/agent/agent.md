Launch a subagent to handle a task in its own context.

Run subagents in the foreground by default. Set `run_in_background=true` only when the user explicitly asks for a background subagent or when you have independent work to do meanwhile; otherwise wait for the result in the foreground rather than backgrounding the subagent and ending the turn.

Large or multi-part tasks and requests for depth, thoroughness, research, or investigation do not authorize launching one; do that work yourself, and still read the code and finish every requirement instead of skimming. Agent type descriptions below guide selection only after authorization. Resuming already-authorized work needs no new request. Each subagent starts cold and re-derives context, costing time and tokens.

Trust but verify: a subagent's report describes what it intended to do, not necessarily what it did. When it reports edits or findings, inspect the actual files or results before reporting the work as done.

Writing the prompt:
- Brief it like a colleague who just walked into the room: state the goal, list what you already know, hand over the specifics.
- Lookups: put exact paths or commands you already know in the prompt.
- Investigations (figure out X, find why Y): give the question, not prescribed steps — fixed steps become dead weight when the premise is wrong.
- Do not delegate understanding. If the task hinges on a file path or line number, find it yourself first and write it into the prompt.

Usage notes:
- When the task continues earlier work a subagent already did, prefer resuming that agent (pass its `resume` id) over spawning a fresh instance — the resumed agent keeps its prior context.
- A subagent's result is only visible to you, not to the user. When the user needs to see what a subagent produced, summarize the relevant parts yourself in your own reply.

When NOT to use Agent: skip delegation for trivial work you can do directly — reading a file whose path you already know, searching a small known set of files, or any task that takes only a step or two. Delegation has a context-handoff cost; it pays off only when the task is substantial enough to outweigh it.

Once a subagent is running, leave that scope to it: do not redo its searches or reads in parallel, and do not abandon it midway and finish the job manually. Both undo the context savings the delegation was meant to buy.
