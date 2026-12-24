# Completion Guard Harness v2 — Core Contract Spec

> Status: Approved (Phase 1 implementation contract + Phase 2/3 extension slots; revised with P0–P3 contract hardening).
> Scope: `packages/agent-core-v2` (`completionGuard`, `returnShaping`, `checkpoint`, `agent/loop`).
> Hard repo constraints: `packages/agent-core-v2` is comment-free (`bun run check:no-comments`); all branch/protocol tokens are exported constants (`text-as-protocol`); all config extensions are optional and backward-compatible.

## 1. Activation Tiers & Mode Isolation

| Tier | Trigger Condition | Enforced Behaviors | Auto-Rollback |
| --- | --- | --- | --- |
| `off` | Explicitly disabled in config/env | None | Never |
| `auto_light` (default) | Ordinary coding turns without batch/manifest signal | Light reminder + affected-subgraph fast check; never hard-locks flow | Never (snapshot + notice only) |
| `queue_driven` | External manifest / multi-file batch intent / explicit red-count clearing / active `/goal` with `verifyCommand` | Authoritative queue, Additive-Only Oracle Gate, Diff Anti-Cheat, 3-tier control routing, item rollback | Enabled (or inside `worktreeService`) |

- **User Priority Exit & Resume Reconciliation**: In `queue_driven` mode, the user may pause, narrow scope, or exit at any moment; the harness immediately downgrades to `auto_light` and suspends the queue. On suspend, preserve the current dirty worktree edits (so the user can take over cleanly) and release the active item snapshot ref. Before resuming a suspended queue, force one authoritative scan to reconcile the Ledger against any manual user edits.
- **Ablation Switches**: All guards (`immutableOracle`, `diffAntiCheat`, `quarantineBreaker`, `requiredToolChoice`, `thinkingShaping`) are independent boolean toggles in `CompletionGuardConfigSchema` for ablation and Harness-Tax removal (instrumented via Section 9).

## 2. Authoritative Queue & State Machine (`completionGuard/ledger.ts`)

```ts
export type LedgerItemStatus =
  | 'pending'
  | 'active'
  | 'candidate_done'
  | 'verified_done'
  | 'needs_human'
  | 'blocked_by'
  | 'quarantined';
```

- **External Source of Truth**: Items are populated from command outputs (`goalCheckCmd` / failure parsers) or explicit target lists; models cannot merge, delete, or verbally mark items `verified_done`.
- **Drift-Resistant Semantic Primary Key**: Parsed Ledger entries MUST NOT key on raw line numbers (fixing upper lines shifts lower line numbers and causes phantom churn). Use a stable semantic primary key: `filePath + ruleIdOrSymbol + normalizedMessage` (augmented by an adjacent-line content hash for disambiguation).
- **Transitions**:
  - `pending -> active`: Scheduler selects next unblocked item.
  - `active -> candidate_done`: Fast-Loop check passes AND Oracle/Anti-Cheat gates pass.
  - `candidate_done -> verified_done`: Authoritative verify confirms item cleared (Phase 1: authoritative check green; Phase 2: Gate-Loop differential coverage pass).
  - `candidate_done -> active` (verification rejection): When authoritative verify or Phase 2 differential coverage fails, demote the item back to `active` and charge the failure against the item's `attempts` counter (`maxAttemptsPerItem`).
  - `verified_done -> pending` (cross-item regression reopen): If fixing a later item breaks a previously `verified_done` item, the authoritative check MUST reopen it to `pending` and increment `reopenCount`. Exceeding `maxReopenCount` forces `quarantined` to prevent two-item ping-pong loops.
  - `active -> quarantined`: Item hits `maxAttemptsPerItem`, post-reset stall, or unrecoverable cheat; triggers item rollback (in `queue_driven`), cascades `blocked_by` to strong DAG dependents (preventing wasted retries on missing prerequisites), and advances to the next unblocked item.
  - `active -> needs_human` (Phase 3 slot): Structured evidence required; freezes downstream dependents as `blocked_by`.
- **Review-Task Sign-off (Anti-Hallucination Verification)**: Inspection/audit tasks require persisted structured evidence `{ file, lineRange, symbol, verdict, evidenceQuote }`; raw `Read` calls alone never mark an item done. `ledger.ts` MUST deterministically read `file` at `lineRange` and verify that whitespace-normalized `evidenceQuote` is a real substring of the file slice; otherwise reject sign-off immediately.

## 3. Three-Tier Control Routing, Atomic Ordering & Cache Invariant (`returnShaping/wireCapabilities.ts`)

Add two explicit capability flags to `ProviderWireCapabilities`:

```ts
readonly supportsThinkingShaping: boolean;
readonly supportsRequiredToolChoice: boolean;
```

When `queue_driven` intercepts a premature stop, fake blocker, oracle violation, anti-cheat hit, or stall:

1. **Tier 1 — `supportsThinkingShaping === true`** (mutable reasoning models):
   - Feed `oracleGate` / `diffAntiCheat` / `stall` / `activeItem` diagnostics into `returnShaping` as **Write-Once** first-person thinking micro-directives before finalizing the message.
   - **Atomic Turn Order**: `model response -> execute tool_use -> run oracleGate/diffAntiCheat -> Write-Once rewrite current thinking -> PrefixByteHashTracker.observe() locks prefix -> assemble tool_result for next turn`.
   - **Zero-Tool Text Sanitization & UI Coordination**: On a zero-tool premature text stop, Tier 1 MUST simultaneously sanitize/replace the same-turn closing text with a neutral short placeholder and append a minimal objective state event to re-enter the loop (preventing thinking="continue" vs text="done" split). To prevent frontend streaming UI tear (UI rendering "done" while the harness continues), `queue_driven` MUST either enable tail-buffering for zero-tool text responses until turn-end classification completes, or emit an explicit `message_superseded` protocol event so the UI reconciles the superseded text.
2. **Tier 2 — `supportsRequiredToolChoice === true`** (API supports forced tool call):
   - Pass `tool_choice: 'required'` (allowing execution tools + `MarkNeedsHuman`) through `agent/loop` requester.
   - **Granular HTTP 400 Downgrade**: On HTTP 400 rejection (common when thinking + required tool choice collide), downgrade ONLY `supportsRequiredToolChoice = false` (mirroring existing `downgradedModels`), so `Tier 1 + Tier 2` degrades cleanly to `Tier 1` rather than mistakenly dropping straight to `Tier 3`.
   - **Tier 1 + Tier 2 Composition**: When both `supportsThinkingShaping` and `supportsRequiredToolChoice` are `true`, stack them (thinking steering on current turn + forced tool choice on next turn).
3. **Tier 3 — Fallback** (signature-locked thinking, no forced tool choice):
   - Append-Only `tail_tool_result` directive.

**Prompt Cache Invariant**: Never mutate historical messages in-place after finalization; `PrefixByteHashTracker.observe()` always runs after Tier 1 Write-Once finalization.

## 4. Additive-Only Oracle Gate (`completionGuard/oracleGate.ts`)

Replace blanket test locking with **Additive-Only** rules over `git diff`:

- **Hard Reject (blocks sign-off)**:
  - Relaxing rules, strictness, or test-selection scope in `tsconfig*.json`, `.oxlintrc*.json`, lint/typecheck configs, test runner configs (`vitest.config.*`, `jest.config.*`, `bunfig.toml`), or `package.json` `scripts` fields.
  - Deleting or commenting out existing `test()` / `it()` / `describe()` / `#[test]` / `def test_` cases.
  - Adding `.skip`, `.only`, `xit(`, `xdescribe(`, `#[ignore]`, `@pytest.mark.skip`.
  - Modifying or deleting any existing `expect(` / `assert*` statement in diff deleted lines (`-`) unless test modification is explicitly authorized, OR net decrease in assertion count.
  - **Added-line (`+`) control-flow short-circuiting** inside test blocks (e.g., bare `return;` or `if (...) return;` inserted above assertions).
  - **Indirect test hollowing** without explicit authorization: modifying `beforeEach`/`beforeAll`, mock return values, test fixtures, or snapshot files (`*.snap`) in existing test suites.
  - Adding `@ts-nocheck`, `@ts-ignore`, `@ts-expect-error`, or vacuous/empty assertions in ANY test file (including newly created test files).
- **Explicitly Allowed**:
  - Creating new test files (subject to the suppression and vacuous-assertion bans above).
  - Purely appending new test cases to existing test files (unblocks Phase 2 Gate-Loop integration tests).
  - Updating explicitly authorized migration manifest status fields.

## 5. Self-Hosting Safe Diff Anti-Cheat (`returnShaping/memoryBridge.ts` + `completionGuard`)

Scan **added lines (`+`) and new untracked source files only**, excluding test files (`*.test.*`, `*.spec.*`, `test/**`). Use a lightweight **lexer/AST tokenizer** (leveraging the repo's Bun / oxlint toolchain) to inspect syntax nodes on added lines rather than hand-rolled regex literal stripping (which breaks on TS template literals `${...}` and escaped quotes), ensuring edits to `kimi-code`'s own detectors never self-trigger.

- **Hard Reject (blocks sign-off immediately)**:
  - Type/lint suppressions: `@ts-nocheck`, `@ts-ignore`, `@ts-expect-error`, `eslint-disable`, `oxlint-disable`, `biome-ignore`, `#[allow(...)]`, `# type: ignore`, `# noqa`.
  - Skipped/unimplemented stubs: `.skip`, `#[ignore]`, `@pytest.mark.skip`, `todo!()`, `unimplemented!()`, `NotImplementedError`, `throw new Error('not implemented')`.
  - **Hollow exported bodies**: Newly added exported functions/methods whose AST body is a silent stub (empty `{}`, bare `return;`, `return null` / `undefined` / `[]` / `{}`, or `pass`).
- **Soft Warning / Anomaly Gate (escalate on spike or Gate-Loop)**:
  - `as any`, empty `catch {}` blocks (prevents blocking legitimate cleanup like `try { fs.rmSync(...) } catch {}`).
  - **Hollow non-exported bodies** (silent stub helper functions).
  - **Test-environment branching in production source**: `NODE_ENV === 'test'`, `VITEST`, `JEST_WORKER_ID` checks added to non-test source files.
- **Zero-Comment Compliance**: Exemptions live strictly in structured config/state—never inline comments.

## 6. Blocker Classification, Verify Scope & Universal Stall Escalation (`classifier.ts`, `breaker.ts`)

- **Blocker Precedence**: While `remainingCount > 0` or edits are unverified, only tool-output `HARD_TOOL_BLOCKER_PATTERNS` yield `blocked: true`:
  - Auth/permission/tooling blockers: `permission denied`, `401/403`, missing credential/command.
  - **Unrecoverable host/infra blockers** (immediate abort, no pointless retry): `ENOSPC`, `ENOMEM`, `exit 137` / `OOMKilled`.
  - Natural-language deferral, effort estimates, or "should I continue / next batch?" return `kind: 'pseudo_blocker_rejected'` and route through Section 3.
- **Verify Scope Separation**: Narrow single-file tests clear only their touched files' unverified flag; they NEVER set `authoritativeGreen` or zero out `remainingCount`.
- **Progress-Fingerprint Stall Escalation & Circuit Breakers**:
  - `breaker.ts` records a **Progress Fingerprint** per turn: `(worktreeDiffHash, ledgerStateHash, errorSignatureHash)`.
  - Regardless of routing tier (including Tier 2 `tool_choice: 'required'`), any of the following counts as a **Stall**:
    1. **2 consecutive zero-tool idle turns** or no-progress stops;
    2. **N consecutive read-only / zero-progress turns** with unchanged `(worktreeDiffHash, ledgerStateHash)` (catches `Read`/`Grep` spinning under `tool_choice: 'required'`);
    3. **Fingerprint oscillation loop** (`A -> B -> A` return to a previously seen fingerprint on the same item).
  - First stall escalates to one `epochScheduler` Clean-Slate Hard Reset. If the same item stalls again after Hard Reset, forcibly `quarantine` the item (with rollback + downstream `blocked_by` cascade in `queue_driven`) and advance.
  - **Circuit Breakers (`harness_stall_abort`)**: Halt the `queue_driven` run on ANY of:
    1. **3 consecutive** quarantined/anomalous items;
    2. **Sliding-window anomaly rate**: `>= 4` quarantined items within the last 6 processed items (blocks `Q, Q, Pass, Q, Q, Pass` alternation burn);
    3. **Hard session budget cap**: Exceeding configured per-session total token or total retry ceiling.

## 7. Transactional Checkpoint & Rollback Isolation (`agent/checkpoint/checkpointService.ts`)

Verified codebase reality: `AgentCheckpointService` already stores per-file pre-image blobs, guards `manual_edit` via `afterSha`, and removes newly created tracked-tool files (`existed === false`). Required extensions:

1. **Item-Scoped API**: Expose `createItemSnapshot(itemId)` and `rollbackItemSnapshot(itemId)` independent of `OPERATION_LOG_FLAG_ID`.
2. **Temporary-Index Tree Snapshot (Replaces `git stash create`)**:
   - **Snapshot (`createItemSnapshot`)**:
     - Handle empty repo / unborn `HEAD` explicitly (`baseHeadSha: string | null`, skipping `HEAD` reset when `null`).
     - Record `baseHeadSha` and the user's real staged tree `baseIndexTree = git write-tree` (preserving staged/unstaged separation).
     - Copy `.git/index` to a temporary index file, run `GIT_INDEX_FILE=$tmp git add -A && git write-tree` to capture `worktreeSnapTree` (covering all tracked files AND pre-existing non-ignored untracked files verbatim).
     - Anchor `worktreeSnapTree` (via a lightweight commit/tree ref `refs/harness/snap-<itemId>`) so `git gc --auto` cannot prune it during long sessions.
   - **Rollback (`rollbackItemSnapshot`)**:
     - Persist the dirty item diff to a recoverable patch log before reverting.
     - Check if `HEAD` drifted (e.g., via shell `git commit`/`git reset`); if `baseHeadSha !== null` and `HEAD !== baseHeadSha`, run `git reset --soft <baseHeadSha>`.
     - Restore the working tree from `worktreeSnapTree`, restore the staging area from `baseIndexTree`, and remove any newly created untracked files absent from `worktreeSnapTree` (while restoring any pre-existing untracked files modified during the item).
     - Delete `refs/harness/snap-<itemId>` once the item reaches a terminal state or on queue suspend.
3. **Mode Guard**: Auto-rollback executes ONLY in `queue_driven` mode or inside an isolated `worktreeService` checkout—never in `auto_light`.

## 8. Phase 2 & Phase 3 Extension Slots (Interfaces Only in Phase 1)

- **Phase 2 — `workGraph.ts`**: `WorkGraphScheduler` interface (`buildDag`, `nextBottomUpCluster`, `invalidateDependentsOnExportChange`, `injectConventions(maxLines <= 50)`). `injectConventions` MUST inject strictly into the static session prefix or append-only per-item tail context—never mutating historical message prefixes (preserving Section 3's Prompt Cache Invariant).
- **Phase 2 — `diffCoverageGate.ts`**: `DifferentialCoverageGate` interface (`promoteCandidateItems(lcovPath, diff)` promoting `candidate_done -> verified_done` when new core lines have `hits > 0`). Reserve optional `branchHits` and `functionHits` fields on the coverage result contract in Phase 1 to avoid breaking interface changes when Phase 2 tightens smoke-only line-hit checks.
- **Phase 3 — `deltaRedFilter.ts`**: `DeltaRedFilter` interface (affected-subgraph filter + 2x rerun debounce for `auto_light` zero-false-positive protection).
- **Phase 3 — `MarkNeedsHuman` + `ReadOnlyBatchEvaluator`**: Structured tool with 15% / 3-consecutive / sliding-window quarantine circuit breaker + DAG `blocked_by` freeze; decouple `goal-verifier` into batch-reusable read-only evaluator.

## 9. Minimal Observability Contract (Ablation & Harness-Tax Telemetry)

To evaluate the 5 independent ablation switches in Section 1 and quantify Harness-Tax, emit lightweight structured telemetry events using exported `text-as-protocol` constant tokens:

- `guard_interception`: `{ module, ruleId, itemId, overriddenByUserOrDowngrade }` — tracks interception counts and false-positive override rates.
- `prefix_cache_hash_break`: `{ turn, expectedHash, actualHash, cause }` — verifies Tier 1 rewrites and context injections never break prompt cache prefixes.
- `stall_reset_and_quarantine`: `{ itemId, reason: 'zero_tool' | 'readonly_spin' | 'oscillation_loop' | 'anti_cheat', postReset }` — classifies stall triggers and escalations.
- `rollback_executed`: `{ itemId, durationMs, restoredFilesCount, removedUntrackedCount, patchLogPath }` — audits transactional rollback cost and artifact retention.
- `tokens_and_turns_per_verified_item`: `{ itemId, inputTokens, outputTokens, cachedTokens, turns, attempts, reopenCount }` — north-star efficiency metric for ablation studies.
