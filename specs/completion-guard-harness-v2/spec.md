# Completion Guard Harness v2 — Core Contract Spec

> Status: Approved (Phase 1 implementation contract + Phase 2/3 extension slots).
> Scope: `packages/agent-core-v2` (`completionGuard`, `returnShaping`, `checkpoint`, `agent/loop`).
> Hard repo constraints: `packages/agent-core-v2` is comment-free (`bun run check:no-comments`); all branch tokens are exported constants (`text-as-protocol`); all config extensions are optional and backward-compatible.

## 1. Activation Tiers & Mode Isolation

| Tier | Trigger Condition | Enforced Behaviors | Auto-Rollback |
| --- | --- | --- | --- |
| `off` | Explicitly disabled in config/env | None | Never |
| `auto_light` (default) | Ordinary coding turns without batch/manifest signal | Light reminder + affected-subgraph fast check; never hard-locks flow | Never (snapshot + notice only) |
| `queue_driven` | External manifest / multi-file batch intent / explicit red-count clearing / active `/goal` with `verifyCommand` | Authoritative queue, Additive-Only Oracle Gate, Diff Anti-Cheat, 3-tier control routing, item rollback | Enabled (or inside `worktreeService`) |

- **User Priority Exit**: In `queue_driven` mode, the user may pause, narrow scope, or exit at any moment; the harness immediately downgrades to `auto_light` and suspends the queue.
- **Ablation Switches**: All guards (`immutableOracle`, `diffAntiCheat`, `quarantineBreaker`, `requiredToolChoice`, `thinkingShaping`) are independent boolean toggles in `CompletionGuardConfigSchema` for ablation and Harness-Tax removal.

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
- **Transitions**:
  - `pending -> active`: Scheduler selects next unblocked item.
  - `active -> candidate_done`: Fast-Loop check passes AND Oracle/Anti-Cheat gates pass.
  - `candidate_done -> verified_done`: Authoritative verify confirms item cleared (Phase 1: authoritative check green; Phase 2: Gate-Loop differential coverage pass).
  - `active -> quarantined`: Item hits `maxAttemptsPerItem`, post-reset stall, or unrecoverable cheat; triggers item rollback (in `queue_driven`) and advances to next item.
  - `active -> needs_human` (Phase 3 slot): Structured evidence required; freezes downstream dependents as `blocked_by`.
- **Review-Task Sign-off**: Inspection/audit tasks require persisted structured evidence `{ file, lineRange, symbol, verdict, evidenceQuote }`; raw `Read` calls alone never mark an item done.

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
   - **Zero-Tool Text Sanitization**: On a zero-tool premature text stop, Tier 1 MUST simultaneously sanitize/replace the same-turn closing text with a neutral short placeholder and append a minimal objective state event to re-enter the loop (preventing thinking="continue" vs text="done" split).
2. **Tier 2 — `supportsRequiredToolChoice === true`** (API supports forced tool call):
   - Pass `tool_choice: 'required'` (allowing execution tools + `MarkNeedsHuman`) through `agent/loop` requester. On HTTP 400 rejection, auto-downgrade model to Tier 3 (mirroring existing `downgradedModels`).
   - **Tier 1 + Tier 2 Composition**: When both `supportsThinkingShaping` and `supportsRequiredToolChoice` are `true`, stack them (thinking steering on current turn + forced tool choice on next turn).
3. **Tier 3 — Fallback** (signature-locked thinking, no forced tool choice):
   - Append-Only `tail_tool_result` directive.

**Prompt Cache Invariant**: Never mutate historical messages in-place after finalization; `PrefixByteHashTracker.observe()` always runs after Tier 1 Write-Once finalization.

## 4. Additive-Only Oracle Gate (`completionGuard/oracleGate.ts`)

Replace blanket test locking with **Additive-Only** rules over `git diff`:

- **Hard Reject (blocks sign-off)**:
  - Relaxing rules or strictness in `tsconfig*.json`, `.oxlintrc*.json`, or lint/typecheck configs.
  - Deleting or commenting out existing `test()` / `it()` / `describe()` / `#[test]` / `def test_` cases.
  - Adding `.skip`, `.only`, `xit(`, `xdescribe(`, `#[ignore]`, `@pytest.mark.skip`.
  - Modifying or deleting any existing `expect(` / `assert*` statement in diff deleted lines (`-`) unless test modification is explicitly authorized (prevents in-place weakening to `toBeDefined()` or inserting early returns), OR net decrease in assertion count.
  - Adding `@ts-nocheck` or `@ts-ignore` in ANY test file (including newly created test files).
- **Explicitly Allowed**:
  - Creating new test files (subject to the `@ts-nocheck`/`@ts-ignore` ban above).
  - Purely appending new test cases to existing test files (unblocks Phase 2 Gate-Loop integration tests).
  - Updating explicitly authorized migration manifest status fields.

## 5. Self-Hosting Safe Diff Anti-Cheat (`returnShaping/memoryBridge.ts` + `completionGuard`)

Scan **added lines (`+`) and new untracked source files only**, excluding test files (`*.test.*`, `*.spec.*`, `test/**`) and stripping string/regex literals so editing `kimi-code`'s own detectors never self-triggers.

- **Hard Reject (blocks sign-off immediately)**:
  - `@ts-nocheck`, `@ts-ignore`, `.skip`, `#[ignore]`, `@pytest.mark.skip`, `todo!()`, `unimplemented!()`, `NotImplementedError`, `throw new Error('not implemented')`.
- **Soft Warning / Anomaly Gate (escalate only on spike or Gate-Loop)**:
  - `as any`, empty `catch {}` blocks (prevents blocking legitimate cleanup like `try { fs.rmSync(...) } catch {}`).
- **Zero-Comment Compliance**: Exemptions live strictly in structured config/state—never inline comments.

## 6. Blocker Classification, Verify Scope & Universal Stall Escalation (`classifier.ts`, `breaker.ts`)

- **Blocker Precedence**: While `remainingCount > 0` or edits are unverified, only tool-output `HARD_TOOL_BLOCKER_PATTERNS` (`permission denied`, `401/403`, missing credential/command) yield `blocked: true`. Natural-language deferral, effort estimates, or "should I continue / next batch?" return `kind: 'pseudo_blocker_rejected'` and route through Section 3.
- **Verify Scope Separation**: Narrow single-file tests clear only their touched files' unverified flag; they NEVER set `authoritativeGreen` or zero out `remainingCount`.
- **Universal Stall Escalation & Hard Abort**:
  - Regardless of routing tier, **2 consecutive zero-tool idle turns or no-progress stops** escalate to one `epochScheduler` Clean-Slate Hard Reset.
  - If the same item stalls for **2 more consecutive turns after Hard Reset**, forcibly `quarantine` the item (with rollback in `queue_driven`) and advance to the next item.
  - **3 consecutive quarantined/anomalous items** trigger `harness_stall_abort` to halt execution and prevent runaway token burn.

## 7. Transactional Checkpoint & Rollback Isolation (`agent/checkpoint/checkpointService.ts`)

Verified codebase reality: `AgentCheckpointService` already stores per-file pre-image blobs, guards `manual_edit` via `afterSha`, and removes newly created tracked-tool files (`existed === false`). Required extensions:

1. **Item-Scoped API**: Expose `createItemSnapshot(itemId)` and `rollbackItemSnapshot(itemId)` independent of `OPERATION_LOG_FLAG_ID`.
2. **Shell-Safe Tracked & Untracked Snapshot**: `createItemSnapshot` captures both (a) `git stash create` (falling back to `HEAD` when clean — never mutates `HEAD`/index, preserves user's pre-existing dirty edits) and (b) `git ls-files --others --exclude-standard`. On `rollbackItemSnapshot`, save the dirty item diff to a recoverable patch log, restore all tracked files modified during the item (by file tools OR shell commands) from that snapshot, and delete only untracked files created during that item.
3. **Mode Guard**: Auto-rollback executes ONLY in `queue_driven` mode or inside an isolated `worktreeService` checkout—never in `auto_light`.

## 8. Phase 2 & Phase 3 Extension Slots (Interfaces Only in Phase 1)

- **Phase 2 — `workGraph.ts`**: `WorkGraphScheduler` interface (`buildDag`, `nextBottomUpCluster`, `invalidateDependentsOnExportChange`, `injectConventions(maxLines <= 50)`).
- **Phase 2 — `diffCoverageGate.ts`**: `DifferentialCoverageGate` interface (`promoteCandidateItems(lcovPath, diff)` promoting `candidate_done -> verified_done` when new core lines have hits > 0).
- **Phase 3 — `deltaRedFilter.ts`**: `DeltaRedFilter` interface (affected-subgraph filter + 2x rerun debounce for `auto_light` zero-false-positive protection).
- **Phase 3 — `MarkNeedsHuman` + `ReadOnlyBatchEvaluator`**: Structured tool with 15% / 3-consecutive quarantine circuit breaker + DAG `blocked_by` freeze; decouple `goal-verifier` into batch-reusable read-only evaluator.
