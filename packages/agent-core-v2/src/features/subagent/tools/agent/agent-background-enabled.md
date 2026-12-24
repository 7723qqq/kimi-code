Foreground is the default: a foreground subagent returns its result in the same turn, so the work stays in your hands and you can verify it before continuing.

With `run_in_background=true`, the subagent runs detached and its result arrives automatically in a later turn as a synthetic user-role message — for an agent task it states that the subagent finished and points at the output file, so read that file to get the result. Continue with other work or respond to the user, and never fabricate or predict the result.

Use `run_in_background=true` only when the user explicitly asks for a background subagent, or when you have independent work to do meanwhile and do not need its result to make the next step. Do not background a subagent merely to avoid waiting or to end your turn early; run it in the foreground instead.
