Run a JavaScript program in an isolated subprocess and return its console output and completion value.

- The program body runs as an async JavaScript function (plain JS syntax — do NOT use TypeScript type annotations): top-level `await` and `return` work (e.g. `return 1 + 2`, `await fetch(...).then(r => r.json())`).
- When host tool execution is attached, you can also invoke active tools directly via `await tools.<ToolName>(args)` using the exact registered tool names (for example `await tools.Read({ path: '...' })` or `Promise.all([...])`) to chain and filter multiple tool calls without intermediate model turns. Recursive `tools.run_code` calls are disallowed, each child call goes through normal tool validation and approvals, and failed child calls throw an `Error`.
- Hard runtime limits per call: max 50 child tool calls, 256 KB per tool-call payload, 100k chars captured output, and 400k chars total raw IPC stdout.
- `console.log` / `console.info` / `console.warn` / `console.error` / `console.debug` output is captured in emission order.
- The completion value must be JSON-serializable (objects, arrays, strings, numbers, booleans, null). `undefined` (e.g. a bare `return`) reports `value: undefined`. Functions, classes, and circular structures fail with an `invalid-output` error.
- No state survives between calls — each run spawns a fresh subprocess.
- The subprocess runs under a memory cap; a program that exceeds it fails with a `memory-limit` error and cannot take the host down with it.
- The subprocess is a soft isolation boundary, NOT a security sandbox: treat model-written code with the same trust level as a Bash command.
- Prefer this tool over Bash for pure computation, data transformation, algorithm verification, parsing, and small scripting tasks that do not need shell features.
