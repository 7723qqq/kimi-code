Use this tool to maintain a deliverable-level TODO list for multi-step work. Keep entries at milestone granularity (for example "Implement session import", "Verify CLI parity"), not individual reads, greps, or one-line edits. Use it proactively when it helps track a complex task; in plan mode, write the plan to the plan file rather than tracking it here.

**What completion means:**
- A todo list is a progress aid, not the definition of done. Finishing every todo item is not proof the user's request is complete; re-check the original request before you finish.
- Mark an item `done` only when it is fully implemented and verified. Never mark a task `done` if tests are failing, the implementation is partial, unresolved errors remain, or required files/dependencies could not be found.
- If work remains, continue in the same run — do not stop after one small item to report success or ask whether to continue.
- If you encounter a blocker, keep the blocked task `in_progress` or add a pending task describing exactly what is blocked.

**When NOT to use:**
- Single-shot answers or trivial requests where tracking adds no clarity
- Purely conversational or informational replies

**How to use:**
- Call with `todos: [...]` to replace the full list (statuses: pending / in_progress / done), with no `todos` argument to read the current list, or with `todos: []` to clear it.
- Keep exactly one task `in_progress` while working; mark items done in the same response as your next tool call rather than batching at the end.
- Before you write your final message, make sure the list matches what you actually completed and that the original request is fully satisfied.

**Keeping the list current:**
- As soon as a task is finished, mark it `done`, before you start the next one. Do not batch completions at the end.
- Before you write your final message, make sure the list matches what you actually did.
