# kimi-code — Agent Entry Point

**Keep this file short.** It is injected into every session as `${agents_md}` — every line is a per-turn cost. Do not grow it into a reference document.

**What lives where:**

- [`DEVELOP.md`](DEVELOP.md) — project facts: structure, packages, commands, CI, toolchain, the `specs/` convention. **Read it on demand** when you need to know how something works.
- [`CONVENTIONS.md`](CONVENTIONS.md) — the rules a change must obey: coding style, i18n classification, testing rules, workflow requirements, code-review rules. **Read it before writing code.**
- [`CONTRIBUTING.md`](CONTRIBUTING.md) — contribution policy and PR process.

Only this file is injected automatically; the three above are read on demand. [`behaviorContract.ts`](packages/agent-core-v2/src/app/agentProfileCatalog/behaviorContract.ts) owns the six core behavior rules every session receives — do not restate them here. If you need depth, read the owning file instead of expanding this one.

## Hard Constraints

These silently break the build or ship a regression if ignored.

- **The toolchain is Bun ≥1.5** — package manager, runtime, and packaging engine alike. There is no `pnpm-workspace.yaml`, no `.npmrc`, no `.nvmrc`; workspace membership is the root `package.json` `workspaces` field. Node.js is needed only by the Nix build path.
- **`packages/agent-core-v2`, `packages/kap-server`, and `packages/transcript` are comment-free zones.** No comments of any kind, no JSDoc, not even on exported symbols. The only exception is load-bearing lint directives (`oxlint-disable` / `eslint-disable`); `@ts-expect-error` and friends stay banned. `bun run check:no-comments` runs it on its own, and `bun run lint` (hence `check:lint`) already includes it.
- **Never localize a value that code compares.** If a branch keys off a string, that string is protocol data: export a constant and compare that. `tools/review`'s `text-as-protocol` check fails the build otherwise.
- **Prompt text is behavior.** Editing or deleting a sentence under `packages/agent-core-v2/src/**/*.md` changes what every user receives. That is a behavior change, not a comment cleanup.
- **Model-family adaptation is embedded in the one system prompt, not injected at runtime.** Every family — DeepSeek included — renders the same prompt, so all six core contract clauses arrive in `${behavior_contract}`. Family guidance lives in `model-adaptations/curated/<family>.md` and arrives via `${model_adaptation_section}`; a new rule lands in `behaviorContract.ts` (core) or the curated file (family) — no new delivery plumbing.
- **Never bump versions on your own or run `bun run version` / `bun run publish`.** The version follows `upstream/main`: once an upstream release's content is completely merged, sync the version to that release in the same batch — see [`CONVENTIONS.md`](CONVENTIONS.md#workflow-requirements).
- **`specs/<id>/` is a requirements contract, not a description of current state.** Version numbers, package names, and commands inside a spec may be long expired. Read a spec to learn what was wanted and why; read the *code* to learn what is true. Do not edit a shipped spec to make it current.
- **Never ship a substitute, shim, or approximate workaround; preserve exact behavior, names, and file locations — fill every missing gap in full.** Functionality and results must match 100%; do not rename symbols, APIs, routes, or files, do not relocate file paths, and only optimize speed when behavior and outputs stay strictly identical. If a required dependency, module, helper, fixture, or guard is missing or outside initial scope, install/implement the real prerequisite in full at its exact path (or request scope expansion / land it first) rather than substituting — see [No substitute or approximate implementations](CONVENTIONS.md#no-substitute-or-approximate-implementations) and [Scope and module completeness](CONVENTIONS.md#scope-and-module-completeness).
- **Before committing**, run `git status`, remove throwaway scratch (handoff documents, UI mockups, anything under `.tmp/`), and stage explicit paths only — see [`CONVENTIONS.md`](CONVENTIONS.md).

---

## Working Principles

- Code is the source of truth. If the goal is unclear, discuss it with the user first. Before changing behavior, read the relevant code, the nearest `DEVELOP.md`/`AGENTS.md`, and [`CONVENTIONS.md`](CONVENTIONS.md). Grep/Glob locate code; Read the matched files and callers before editing; change existing files with `Edit` for the affected lines instead of rewriting the whole file.
- Carry the request to completion. A plan, a first working item, a checked todo, or one narrow passing test is progress, not completion: re-read the original request and verify every explicit requirement; never shrink scope or accept a smaller result on the user's behalf. Keep changes focused on the request, with no unrelated refactors.
- **Hardest first**: follow the `hardest_first` clause in [`behaviorContract.ts`](packages/agent-core-v2/src/app/agentProfileCatalog/behaviorContract.ts). On multi-step tasks, fix batches, and refactors, rank the real difficulties and root causes during planning and start with the hardest, highest-risk, deepest-dependency, most architecture-exposing core item; never pad progress with easy small fixes or defer the core hard problem to "later refactoring" or the tail end. If an external dependency or missing user authorization genuinely blocks the hardest item, state the blocker and its impact before acting. When reporting completion, separate conquered core difficulties from unfinished or unverified items; local unit tests or low-difficulty items do not establish overall completion.
- Verify in proportion to the change, after the batch's changes are complete. Finish the changes first, then run the narrowest check that can falsify the completed work; run package or repository gates once the batch is complete and once before final delivery, not after every edit. Repeating an identical tool call or failure is not progress — diagnose and change approach.
- Prefer `rg` / `rg --files` when reading code.
- Never run two test suites at once. The runners enforce a single-instance lock (see [`DEVELOP.md`](DEVELOP.md#suite-concurrency-and-cpu)).
- When committing, do not add co-author attribution and do not reveal the agent's identity in commit messages, PR descriptions, or explanatory text. Push every commit to `origin` immediately after `git commit` — never let local and remote diverge.

---

## Maintaining These Files

One owner per fact: update the file that owns it and link from the others — never keep a second copy (see [`DEVELOP.md`](DEVELOP.md) → "Keeping this documentation honest"). Verify anything copied from `upstream/main` against this branch: upstream still describes pnpm, Node ≥24, and four `LifecycleScope` tiers; none of that is true here. `main` is the working branch and `origin/HEAD` points at it. `AGENTS.md` is held at this fork's version across upstream merges via `merge=ours` in `.gitattributes`; re-apply that if the file ever comes back with pnpm in it.
