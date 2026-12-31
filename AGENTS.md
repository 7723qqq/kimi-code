# kimi-code — Agent Entry Point

This file is injected into every session. Keep it short. Read on demand: [DEVELOP.md](DEVELOP.md) for structure, commands, CI and tooling; [CONTRIBUTING.md](CONTRIBUTING.md) for contributions and PRs. **Before writing code, read [CONVENTIONS.md](CONVENTIONS.md)** for style, i18n, tests, workflow and review rules.

## Work and verification

- Clarify unclear goals. Before changing behavior, read the nearest `AGENTS.md` and `DEVELOP.md`, the affected code, callers and tests. Code wins over stale docs. Prefer `rg` / `rg --files` to locate code; read it before targeted edits with `Edit`.
- Follow `hardest_first`: tackle the highest-risk dependency first, state blockers and impact up front, and distinguish verified results from unfinished work. Finish every requested item without unrelated refactors. Recheck the request against evidence before delivery.
- Verify coherent changes with the narrowest falsifying check, then run the relevant package or repo gates before delivery. Diagnose failures before retrying. **Run only one test suite at a time** ([suite lock](DEVELOP.md#suite-concurrency-and-cpu)).
- Preserve exact behavior, outputs, names, APIs, routes and paths, including during optimization. Supply every missing dependency, module, fixture and guard in full or request the necessary scope. No shims or approximations. See [scope and completeness](CONVENTIONS.md#scope-and-module-completeness).

## Repository constraints

- Use **Bun ≥1.5** for workspaces (root `package.json`), execution and packaging. Only the Nix build needs Node.js.
- No comments or JSDoc in `packages/agent-core-v2`, `packages/kap-server` or `packages/transcript`. Only necessary `oxlint-disable` / `eslint-disable` directives are allowed. No TypeScript suppressions. `bun run lint` includes `bun run check:no-comments`.
- Never localize strings compared by code. Export and compare protocol constants (`tools/review`: `text-as-protocol`).
- Treat `packages/agent-core-v2/src/**/*.md` prompt edits as behavior changes. All model families, including DeepSeek, share one system prompt. Keep the six core clauses in [behaviorContract.ts](packages/agent-core-v2/src/app/agentProfileCatalog/behaviorContract.ts) and family guidance in `model-adaptations/curated/<family>.md`. Use the existing template slots; avoid duplicate rules or runtime injection.
- `specs/<id>/` records requirements. Check current code for actual versions, names and commands. Never rewrite shipped specs to match current state.
- Never bump versions independently or run `bun run version` / `bun run publish`. Sync versions to `upstream/main` in the same change that completes a release merge ([workflow](CONVENTIONS.md#workflow-requirements)).
- Before committing, check `git status`, clean up your scratch files (including `.tmp/`), and stage explicit paths only. Omit co-author attribution and agent identity. With explicit commit and push authorization, push each commit immediately to `origin`.

## Maintenance

Update each fact in its owning file and link to it ([ownership](DEVELOP.md#keeping-this-documentation-honest)). Verify upstream guidance against this fork: Bun and three `LifecycleScope` tiers. Work on `main` (`origin/HEAD`); preserve this fork's `AGENTS.md` across merges via `merge=ours` in `.gitattributes`.
