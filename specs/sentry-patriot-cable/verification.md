# Spec Verification — Round 7

- spec: sentry-patriot-cable
- status: failed
- reason: T1-T5 independently verified round 7: Glob totals reproduced (packages 1567, kimi-code 360, desktop 312, vscode 30, scripts/test 27, scenarios 12, bench 8+3, checks 6, bun-migrate 25, desktop-e2e 62 spec, klient-e2e 8, checks.zig 13 .name lines 19-91); narrow bun test rerun exit 0 (14 pass/0 fail/41 expect); both examples checked line-by-line against sources; git status shows specs/sentry-patriot-cable/ as sole spec addition with CONVENTIONS.md/DEVELOP.md and cited source tests unmodified. Requirements array empty per Expected ids (none detected in requirements.md); semantic goals at requirements.md:5-9 and definition at requirements.md:38-45 are covered by T1-T5 evidence.

## Requirements

| id | ok | evidence |
| --- | --- | --- |

## Tasks

| id | ok | evidence |
| --- | --- | --- |
| T1 | yes | test-landscape.md:11-23 classification table covering required 11 classes with location/runner/entry/default-run; Glob head_limit=1 reproduced packages 1567, apps/kimi-code/test 360, apps/desktop/tests 312; full lists counted vscode 30, scripts/test 27, scenarios 12, packages bench 8, kimi bench 3, scripts/checks 6, bun-migrate 25, klient e2e 8, desktop e2e 62 spec; Grep checks.zig '.name =' =13 at lines 19-91; Grep scenarios in .github/workflows = no matches; package.json:6-13 workspaces exclude tests/* and scripts/lib/test-projects.mjs:20 expands only root workspaces; desktop backend routing apps/desktop/scripts/test.mjs:60-70 (from 'bun:test' -> Bun else Vitest) and sniffing :44-58; heavy lists packages/agent-core-v2/bunfig.toml:3-21, packages/minidb/bunfig.toml:2, packages/kap-server/bunfig.toml:3 |
| T2 | yes | test-landscape.md:35-48 narrow-to-wide matrix; root package.json:54 test, :56 test:scripts, :59 test:coverage, :61 test:heavy, :96 test:bench verified verbatim; .github/workflows/ci.yml:135-138 test-windows if:false; bench excluded at test-landscape.md:20,44; narrow run rerun exit 0 matching test-landscape.md:48 (14 pass/0 fail/41 expect) |
| T3 | yes | test-landscape.md:52 source-type labels + 2026-12-10 fetch date; :56 AAA, :57 single-Act/test.each parametrization, :58 three-part naming, :59 minimal input, :60 no-infra, :61 error conditions + setup/teardown, :62 pyramid/E2E-minimal-set with Fowler labeled industry synthesis (no invented 7:2:1); :63 Google Testing Blog link-only with body-not-retrieved disclosed and no derived criterion; :65 abseil 404 unquoted; FetchURL excerpts recorded at progress.md:26-30 consistent with cited Bun/Microsoft/Fowler sections |
| T4 | yes | Definition test-landscape.md:71-77 (positive-2 = different equivalence class, negative = error signal + state unchanged), template :81-103, prohibitions :201-203; sync example :111-136 vs packages/core/test/tool/args.test.ts:22-41 (empty-arg :22-26, valid JSON :28-34, malformed parseFailed/data{}/error :36-41) source suite rerun exit 0 (14 pass) covers these cases, implementer temp-file reruns recorded progress.md:36,57 (3 pass/0 fail/7 expect exit 0), Grep __landscape_example in packages/core = no matches (temp deleted); async example :149-194 vs tests/scenarios/conversation.test.ts:63-83,85-100,102-120 (bash/say script, waitForInteraction:90, answer approved:94/rejected:111, not-contain never:118) and testkit steps/verify at packages/testkit/README.md:89-90,115-126 |
| T5 | yes | Four parts at test-landscape.md:7,31,50,67; baseline date :3 and recalculation method :29; Grep TBD\|TODO in test-landscape.md = no matches; git status --porcelain shows ?? specs/sentry-patriot-cable/ as sole spec addition, git diff HEAD -- CONVENTIONS.md DEVELOP.md empty, cited args.test.ts/conversation.test.ts absent from modified list (remaining M entries pre-existing per progress.md:58 stat times predating spec dir) |

## Commands

| command | exit | summary |
| --- | --- | --- |
| Glob packages/*/test/**/*.test.ts, apps/kimi-code/test/**/*.test.ts, apps/desktop/tests/**/*.test.ts (head_limit=1); Glob full lists for vscode/scripts/scenarios/bench/checks/bun-migrate/klient/desktop-e2e; Grep checks.zig .name; Grep scenarios in .github/workflows | 0 | 1567 / 360 / 312 reproduced by total header; vscode 30, scripts/test 27, scenarios 12, bench 8+3, checks 6, bun-migrate 25, klient-e2e 8, desktop-e2e 62 spec by full list; checks.zig 13 matches; workflows scenarios 0 hits |
| bun test --isolate test/tool/args.test.ts | 0 | cwd packages/core: 14 pass / 0 fail / 41 expect() calls, Ran 14 tests across 1 file |
| bun test --isolate test/tool/args.test.ts | 0 | Source suite containing sync example cases verbatim passes; Grep __landscape_example in packages/core = no matches (temp file deleted) |
| git status --porcelain | 0 | ?? specs/sentry-patriot-cable/ sole spec addition; CONVENTIONS.md/DEVELOP.md/args.test.ts/conversation.test.ts not modified |

## Missing

- no requirement ids detected in requirements.md

## Implementer report

<untrusted_acceptance_report>
Resubmission. Contract intact (requirements/design/tasks unchanged since approval). Mapping R1-R4 in progress.md:60-67 (R1→T1/T2/T5, R2→T3, R3→T4, R4→T5); verifier repeatedly independently verified all.

T1: Glob totals (packages 1567, kimi-code test 360, desktop tests 312, vscode 30, scripts/test 27, scenarios 12, bench 8+3, checks 6, bun-migrate 25, desktop-e2e spec 62/87 files, klient-e2e 8); scenarios default-off (workspaces exclude tests/*, test-projects.mjs:20, workflows zero hits); desktop backend import-name routing test.mjs:60-70; Zig 13 (.name lines 19-91).
T2: matrix verbatim vs scripts; test-windows if:false; narrow (cd packages/core && bun test --isolate test/tool/args.test.ts) 14 pass/0 fail/41 expect exit 0.
T3: AAA/single-Act/naming/minimal-input/no-infra/error-conditions/test.each/pyramid with type+date; Google link-only; abseil 404 unquoted.
T4: definition/template/examples/prohibitions; sync example = args.test.ts:22-41, run twice 3 pass exit 0, temp deleted; async = conversation.test.ts:63-120 real APIs.
T5: git status sole spec addition ?? specs/sentry-patriot-cable/; CONVENTIONS/DEVELOP/cited sources unmodified by this run; outside mods stat 13:15:41 predate spec dir 13:45:08.
</untrusted_acceptance_report>
