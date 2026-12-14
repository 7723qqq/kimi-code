# 上游 2.10.0 合并审计报告（2026-12-12）

范围：以 2.9.1 tag `7216a4ce` 为起点、2.10.0 tag  peeled 提交 `1597e9c355`（#6182）为冻结边界的全部上游增量，
加上 tag 之外已登记但未入 tag 祖先链的行、以及 2.10.0 release-only 提交。方法：祖先集合差分（246 = 234 主台账 + 12 release-only）、
逐 PR 文件分类（diff-tree 文件列表 × fork HEAD 文件集 × drift allowlist）、主/release 两台账 `--verify` 全量探针、patch-id 与净 diff 核对。

## 0. 前提：先全量提交（基线）

审计前工作区有 259 个已修改/删除文件与 17 个未跟踪代码文件（另有 `rust/` spike 脚手架 35 个生成文件与 `apps/kimi-code/dist-web/index.html`，见 §9）。全部真实改动已按主题分为 6 个提交并逐个推送到 `fix/dialog-scroll-windows`（该分支领先 `main` 165 个提交）：goal 78 文件、i18n/VS Code 67、sqlite/clientKind/search-worker 17、openai-beta 18、plugins/GitHub/Tower/toolSelect 55、其余测试与布线 40。另登记 2.10.0 release 线（`62976e768f`，release 台账 +12 行）。

**基线在提交前是残缺的**：提交 `42476c1`（#4845 partial 收尾）声称已移植 sqlite 索引，但树中没有 `sqliteQueryStore.ts`，且 `packages/agent-core-v2/src/index.ts:251` 导出的 `#/app/clientKind/clientKind` 模块不存在——该状态下 agent-core-v2 无法导入。本次 sqlite 组提交补齐了这两个文件并删除 MiniDbQueryStore。

## 1. 严格口径汇总（2.9.1 → 2.10.0 tag 增量）

| 范围 | 行数 | ported | equivalent | not-applicable | partial | pending | 已闭合 |
|---|---|---|---|---|---|---|---|
| 主台账·tag 增量（审计后） | 234 | 25 | 3 | 53 | 10 | 143 | 81 |
| 主台账·tag 祖先链之外 | 71 | 35 | 2 | 13 | 3 | 18 | 50 |
| release 台账·2.10.0 | 12 | 0 | 1 | 4 | 0 | 7 | 5 |

审计前 tag 增量为 ported 25 / equivalent 3 / not-applicable 9 / partial 10 / pending 187。本次审计批量裁定纯 e2e（21）与纯 test（22）pending 为 not-applicable（先例：fork 不携带 tests/e2e harness，test-only 行在既有台账中均以此裁定），另裁定 #5918 release 同步行。

## 2. Release-only 12 行的处置

- `01c673b5c7` #6169 **pending** — fix(desktop): keep CLI session import pagination working after searching during 
- `0cc369c0d6` #6185 **pending** — fix(agent-core-v2): add writing rules against defensive wording to the system pr
- `1597e9c355` #6182 **not-applicable** — ci: release packages
- `22052ecdc7` #6172 **equivalent** — fix(kap-server,sdk): fall back on removed models in subagent status reads
- `33eaa6760d` #6164 **pending** — fix(desktop): shorten read_media_merged lab copy and drop tool names
- `4c0c2751c1` #- **not-applicable** — fix(agent-core-v2): kill processes a stopped Bash command leaves behind after th
- `5113da7a29` #6177 **pending** — feat(desktop): keep tool images in tool rows, cap reply image height, and add vi
- `54e69f159f` #- **pending** — test: align session index fixtures with projectId field
- `5e82490dfe` #6219 **pending** — fix(desktop): clarify the CLI session import notice and keep the import dialog h
- `6a0e400b5f` #6158 **pending** — refactor(agent-core-v2): align session index naming, startup fallback, and obser
- `9e970bedf3` #- **not-applicable** — fix(agent-core-v2): stop processes a Bash command leaves running when its sessio
- `d22f5422fd` #- **not-applicable** — revert(agent-core-v2): back out the Bash leftover-process fix pushed directly to

要点：#6172 与主线 #6059 的 stable patch-id 完全相同（849e6b05…），标 equivalent；Bash leftover-process 三连提交在 release 分支上净 diff 为空（两加一回退），标 not-applicable；#6185 与主线 #6187 同题但 patch-id 不同（41b34277… vs 7130ebe3…），主线行仍 pending，故 release 行保持 pending；#6158 与其 fixture 提交同属 session-index 命名重构，与 #4845/#5731 的 visibility 工作交叉，保持 pending。

## 3. 仍缺失的产品类（tag 增量 pending 中带源码变更）

共 84 个 feat/fix/refactor/perf/revert 类 pending（另有 test 标题但改源码的 31 个见 §4）。按触及文件数排序：

- #6006 (378 files, 143 paths not in tree) refactor(agent-core-v2): assemble peripheral capabilities as built-in features
- #5984 (221 files, 62 paths not in tree) refactor(agent-core-v2): group product capabilities into the features layer
- #5722 (96 files, 21 paths not in tree) feat(tower): replace individual Tower tools with TowerExec sandbox
- #5955 (91 files, 7 paths not in tree) refactor(sdk,cli): load the agent engine only in CLI modules that run it
- #6004 (81 files, 56 paths not in tree) fix: honor a stop sent before the prompt is queued, and cover released sessions,
- #5989 (80 files, 10 paths not in tree) refactor: repoint tests from dead wrappers to live functions and remove the wrap
- #5731 (74 files, 5 paths not in tree) feat(agent-core-v2): record clientKind and visibility on projects and sessions
- #5743 (71 files, 6 paths not in tree) feat: enforce client visibility matrix across session and project lists
- #5831 (70 files, 22 paths not in tree) refactor(core,agent-core-v2,node-sdk,klient): move loop holds into loop actor an
- #5766 (59 files, 4 paths not in tree) feat: add managed stable update channel for CLI and Desktop
- #5826 (56 files, 3 paths not in tree) refactor(agent-core-v2,node-sdk,klient,kap-server): retire in-memory turn event 
- #5994 (53 files, 20 paths not in tree) feat(desktop): import CLI sessions from the sidebar list menu
- #5962 (50 files, 0 paths not in tree) refactor(desktop): remove unused helpers, dead-code-only tests and duplicate tes
- #6048 (49 files, 20 paths not in tree) fix: ten Windows-only bugs surfaced by the Windows unit tests
- #5809 (48 files, 13 paths not in tree) feat: apply organization-managed system prompts
- #6054 (47 files, 16 paths not in tree) feat(desktop): add Canary PR preview and backend environment switcher
- #5801 (46 files, 6 paths not in tree) feat(agent-core-v2): add experimental flag to merge media reading into Read
- #5829 (43 files, 3 paths not in tree) refactor(core,agent-core-v2): retract unannounced cancelled turns and derive pro
- #5980 (38 files, 12 paths not in tree) feat(desktop): notify once on startup when CLI-created sessions are hidden
- #5395 (33 files, 4 paths not in tree) feat(app): navigate back and forward between sessions
- #5681 (31 files, 10 paths not in tree) refactor(agent-core-v2): commit turn.ended through LoopJournal and publish at th
- #5963 (31 files, 3 paths not in tree) refactor(agent-core-v2,vis,vscode): remove unused modules, dead-code-only tests 
- #5997 (31 files, 2 paths not in tree) refactor: remove test-only dead code and move its live coverage
- #5773 (30 files, 5 paths not in tree) refactor(desktop): extract warning actions into composable
- #5933 (29 files, 8 paths not in tree) fix(agent-core-v2,sdk): reuse engine hooks, protocol and loop_control schemas in
- #6083 (28 files, 4 paths not in tree) fix(oauth): accept empty business workspace names and show Not set fallback
- #5961 (27 files, 0 paths not in tree) refactor(cli): remove unused helpers and the tests that only covered them
- #5850 (27 files, 6 paths not in tree) fix(cli): stop MCP servers and background commands when the CLI exits
- #5923 (23 files, 0 paths not in tree) refactor(desktop): declare optional injections with explicit defaults
- #6124 (23 files, 2 paths not in tree) feat(desktop): add worktree environment picker telemetry
- #6068 (23 files, 4 paths not in tree) feat(desktop): add kimi-code-canary://pr-preview deep link
- #6033 (19 files, 12 paths not in tree) fix(tower): prevent unverified clean reviews, lock deadlocks, and silent wake st
- #5825 (18 files, 1 paths not in tree) refactor(agent-core-v2): drive deferred turn-boundary subscribers from committed
- #5996 (17 files, 3 paths not in tree) fix: run kap-server tests on the session index read model and fix what they expo
- #5689 (17 files, 9 paths not in tree) fix(agent-core-v2): support ripgrep and fd bootstrap on OpenHarmony
- #5770 (16 files, 2 paths not in tree) refactor(desktop): extract pinned ordering into composable
- #5922 (15 files, 5 paths not in tree) fix(agent-core-v2,sdk): persist and expose permission.dangerous_command_guard
- #5964 (15 files, 3 paths not in tree) refactor(migration-legacy,oauth,telemetry): remove unused helpers and the tests 
- #6053 (14 files, 2 paths not in tree) feat(desktop): save the picked model and thinking effort together as the default
- #5834 (14 files, 2 paths not in tree) fix(desktop): stop MCP servers and background commands when quitting
- #5775 (14 files, 1 paths not in tree) refactor(desktop): extract workspace file actions into composable
- #5868 (13 files, 5 paths not in tree) fix(agent-core-v2): rebuild tool result notes exactly after resume, fork and com
- #5901 (13 files, 2 paths not in tree) refactor(desktop): extract workspace loading and device fs into composables
- #5828 (13 files, 0 paths not in tree) refactor(agent-core-v2): settle prompt cancellation from core loop events
- #6099 (12 files, 3 paths not in tree) fix: stop a prompt that is still being prepared instead of letting it run
- #6061 (12 files, 0 paths not in tree) refactor(agent-core-v2): store sqlite session index under database directory
- #6058 (12 files, 8 paths not in tree) fix(agent-core-v2): journal tool results as the model received them
- #5998 (11 files, 4 paths not in tree) fix(agent-core-v2): run same-message tool calls in output order behind a concurr
- #6022 (11 files, 6 paths not in tree) fix: prune a rolled-back worktree registration and fix 13 flaky tests
- #5676 (11 files, 0 paths not in tree) refactor(core): converge filtered and max-steps terminal outcomes into turn.ende
- #6023 (11 files, 4 paths not in tree) revert: undo the server-side handling of a stop sent while a prompt is being pre
- #5939 (11 files, 7 paths not in tree) fix(agent-core-v2,sdk): sign in and out through the engine config service in the
- #5903 (9 files, 1 paths not in tree) refactor(desktop): extract workspace settings saving into composable
- #5680 (9 files, 0 paths not in tree) refactor(acp-server,agent-core-v2): source step and delta observers from core lo
- #5929 (9 files, 1 paths not in tree) fix(app-client): order agent settings by profile revision
- #5827 (9 files, 0 paths not in tree) refactor(agent-core-v2,kap-server): anchor wire steps to logical step.started an
- #5913 (9 files, 5 paths not in tree) fix(agent-core-v2): preserve compaction output budget from usage
- #5905 (8 files, 1 paths not in tree) refactor(desktop): move workspace creation and worktree prompt into composable
- #5865 (8 files, 3 paths not in tree) fix(agent-core-v2): read git state without rewriting the index
- #6044 (7 files, 4 paths not in tree) fix(core): allow quiescence with parked notifications on a held loop
- #5776 (7 files, 1 paths not in tree) refactor(desktop): extract file diff loading into composable
- #5925 (7 files, 1 paths not in tree) refactor(desktop): tie composable cleanup to effect scopes
- #5675 (6 files, 0 paths not in tree) refactor(agent-core-v2): drive turn-scoped cleanup from core loop events
- #5934 (6 files, 0 paths not in tree) fix(app-client): forget profile revisions only for the reconnecting host
- #5936 (6 files, 3 paths not in tree) fix(desktop): stop the engine before killing child processes on a stuck quit
- #6080 (6 files, 2 paths not in tree) feat(desktop): refine Canary test environment switcher and status capsule
- #5896 (6 files, 1 paths not in tree) refactor(desktop): extract workspace trust requests into composable
- #5830 (6 files, 1 paths not in tree) refactor(agent-core-v2): drive subagent run lifecycle from loop and task events
- #5972 (6 files, 3 paths not in tree) fix(cli,agent-core-v2): validate config in kimi doctor without loading the agent
- #5917 (5 files, 2 paths not in tree) refactor(agent-core-v2,sdk): share one permission rule schema between the engine
- #5956 (5 files, 3 paths not in tree) fix(migration-legacy): register every config section without loading the engine 
- #5823 (5 files, 0 paths not in tree) fix(desktop): start live thinking timer from local first sight
- #5677 (5 files, 1 paths not in tree) refactor(agent-core-v2): drive session turn activity and outcome mirror from cor
- #5816 (5 files, 2 paths not in tree) fix(desktop): use a static dot for in-progress todo items
- #5957 (5 files, 3 paths not in tree) fix(kap-server): stop closing from waiting on unused and kept-alive connections
- #5678 (4 files, 0 paths not in tree) refactor(agent-core-v2): drive prompt-aware turn subscribers from core loop even
- #5880 (4 files, 2 paths not in tree) fix(agent-core-v2): kill a Bash command that is still starting when the turn sto
- #6084 (4 files, 1 paths not in tree) fix(desktop): ask before uploading home folder files when Downloads is the home 
- #5977 (3 files, 1 paths not in tree) perf(core): scan append-log lines on byte chunks without quadratic concatenation
- #5833 (3 files, 1 paths not in tree) fix(kap-server): disconnect WebSocket clients before the HTTP server closes
- #5807 (3 files, 1 paths not in tree) fix(desktop): keep the Interrupt button while a sent message's turn is starting
- #5679 (3 files, 0 paths not in tree) refactor(kap-server): source live conversation deltas from core loop events
- #5874 (3 files, 1 paths not in tree) fix(app): apply a wheel scroll once when the browser scrolled before the event a
- #5967 (2 files, 0 paths not in tree) fix(vscode): clamp the file picker selection during render

## 4. test 标题但触及源码的 pending（测试基建，需逐个裁定）

这批多为上游 Vitest/testkit preset 基建（fork 用 bun:test + 自有 preset，形态不同）与 Windows 套件补齐（#6056 118 文件、carried 105，属实质缺口）。逐个裁定前不批量关闭。

- #6056 (118 files, 12 paths not in tree) test: make the unit test suite pass on Windows
- #5931 (84 files, 4 paths not in tree) test(desktop): share a typed fake KimiWebApi across renderer tests
- #5981 (79 files, 38 paths not in tree) test(e2e): migrate the legacy Desktop journeys that need no product changes
- #5991 (66 files, 31 paths not in tree) chore: move brand logo kit out of the repository root
- #6012 (65 files, 41 paths not in tree) test(e2e): cover identity and input flows on every surface
- #6108 (49 files, 22 paths not in tree) test(e2e): move the built-in browser cases and check that each session keeps its
- #6095 (49 files, 5 paths not in tree) test: stop test cleanup from hanging on a file that cannot be deleted
- #5898 (48 files, 17 paths not in tree) test: run the renderer and remaining Vitest projects under the testkit preset
- #5954 (39 files, 26 paths not in tree) test(testkit): give Vitest setup files an entry with only process isolation
- #5906 (38 files, 4 paths not in tree) chore(lint): switch the type-aware oxlint backend to tsrs
- #6129 (36 files, 13 paths not in tree) test(testkit): check each request against what its real provider rejects
- #6069 (36 files, 20 paths not in tree) test(e2e): cover destructive actions and how users recover from them
- #6009 (34 files, 20 paths not in tree) test: add random operation sequences that guard the prompt cache in the engine
- #6013 (33 files, 6 paths not in tree) test: replace real waits in timeout and retry tests
- #5885 (32 files, 12 paths not in tree) test: run the remaining Node test projects under the testkit preset
- #5926 (32 files, 12 paths not in tree) test: check the prompt cache after a KAP restart, in subagent turns and for ever
- #5937 (29 files, 8 paths not in tree) test: move the plugin marketplace, HTTP proxy and model catalog fakes into testk
- #5849 (21 files, 5 paths not in tree) test(testkit): add a fake Remote Control relay and config endpoints to the fake 
- #5838 (21 files, 13 paths not in tree) test(e2e): require a compared request after every rebuild of the history
- #5959 (20 files, 2 paths not in tree) test(testkit): restore vi.stubEnv and vi.stubGlobal before and after every test
- #5859 (20 files, 2 paths not in tree) test: isolate each test file's home, env and network through a testkit preset
- #6096 (20 files, 3 paths not in tree) test: cover Windows-only cases and run more skipped tests on Windows
- #5844 (18 files, 0 paths not in tree) test: share the git and model config fixtures through the testkit
- #6093 (11 files, 5 paths not in tree) test(e2e): stand in for the browser on Windows so sign-in cases can clean up
- #5860 (10 files, 5 paths not in tree) test(testkit): bind declared prompt cache breaks to the requests after them
- #5895 (6 files, 0 paths not in tree) test(e2e): attach session records when a scenario fails
- #5856 (6 files, 2 paths not in tree) test(testkit): report how a held request ended and check the fake relay never an
- #5938 (5 files, 2 paths not in tree) test(testkit): give each test file its own temp folder in the Vitest preset
- #5866 (4 files, 1 paths not in tree) test: keep the developer's git config and git variables out of test processes
- #5930 (3 files, 0 paths not in tree) test(e2e): copy product records when listing them so a renamed file cannot hide 
- #6105 (3 files, 0 paths not in tree) test(e2e): wait for UI preferences to sync before reading the pin menu

## 5. 非产品混合类候选（未批量关闭）

共 28 个：文件构成仅 e2e/test/ci/docs/other、无产品源码，但含 clippy 工具链类条目（如 #5924 Vite/oxlint 版本、#5893 oxlint 单次运行、#5911 release-plan GH_TOKEN），需逐项判断 fork 工具链对应面后再裁定，故保留 pending 待下轮。

- #5611 (5 files, 0 paths not in tree) docs: add one test placement rule for bug fixes and features
- #5791 (2 files, 0 paths not in tree) test(agent-core-v2): keep a parallel batch with a denied call in order after res
- #5839 (23 files, 20 paths not in tree) test(e2e): explain each scenario directory in a README and check it
- #5840 (9 files, 0 paths not in tree) ci: remove the leftover legacy TUI E2E fixture
- #5853 (2 files, 0 paths not in tree) test(kap-server): route host reconnect backoff through fake timers
- #5875 (4 files, 1 paths not in tree) docs: use global .ai domain for English install and download links
- #5893 (7 files, 0 paths not in tree) chore(lint): run oxlint once in pnpm lint
- #5900 (5 files, 0 paths not in tree) test: use one jsdom version so package-level runs match CI
- #5911 (6 files, 3 paths not in tree) fix(ci): pass GH_TOKEN to release plan check and reject ignored changesets
- #5914 (2 files, 0 paths not in tree) chore: add release notes for kimi-code-desktop@1.6.0
- #5915 (2 files, 0 paths not in tree) docs(changelog): sync 2.9.0 from apps/kimi-code/CHANGELOG.md
- #5916 (2 files, 0 paths not in tree) fix(ci): check VS Code marketplaces before skipping unchanged versions
- #5921 (2 files, 0 paths not in tree) fix(scripts): canonicalize paths passed to check-comments
- #5924 (10 files, 0 paths not in tree) chore(deps): patch Vite and upgrade oxlint to 1.96.0
- #5932 (21 files, 5 paths not in tree) test(agent-core-v2): compare every harness agent with one resumed from its wire 
- #5942 (8 files, 5 paths not in tree) ci: assign Vitest files to shards by recorded durations
- #5960 (3 files, 0 paths not in tree) ci: allow manual VS Code publish from release branches
- #5965 (1 files, 0 paths not in tree) ci(e2e): stop downloading apt packages the runner image already has
- #5966 (3 files, 0 paths not in tree) ci(e2e): skip PR E2E when testkit changes only touch its Vitest preset, tests or
- #5975 (7 files, 3 paths not in tree) test: freeze direct process.env writes in Vitest tests per file
- #5976 (291 files, 15 paths not in tree) test: drop manual vi.unstubAll calls the testkit preset now covers
- #5982 (44 files, 1 paths not in tree) test(agent-core-v2): move cold engine tests and loop core requester tests to the
- #5987 (62 files, 7 paths not in tree) test: move every direct process.env write in Vitest tests to vi.stubEnv
- #5988 (5 files, 2 paths not in tree) test: use vi.stubEnv in OpenHarmony fd/rg bootstrap tests
- #6086 (12 files, 7 paths not in tree) ci: run the Windows unit suite in the E2E nightly and post one Feishu card
- #6128 (8 files, 0 paths not in tree) test: guard Web over an insecure origin and long-session replay
- #6130 (41 files, 16 paths not in tree) test(e2e): move the last four legacy Desktop journeys to new E2E, KAP and compon
- #6137 (50 files, 9 paths not in tree) test: remove the legacy Desktop E2E, its paused workflows and the checks that fr

## 6. Partial 行（代码已部分落地，尾巴待收）

- #6106 (5 files) fix(agent-core-v2): finish removing a worktree that git emptied but could not de — Partial port in 3cb8101c91: finishEmptiedCheckout in fork worktreeService at src/app/worktree (upstream features/ path not carried; fork suite at test/app/workt
- #6014 (9 files) fix(agent-core-v2): stop the session index mirror once it gives up — Partial port in 96cf8f03d4: one-shot TimeoutTimer mirror with flushRequested retry, awaitingGeneration parking, give-up at exactly five consecutive store failur
- #5986 (8 files) fix(agent-core-v2): hydrate restored blobref media with session paths — Present: loadParts takes an AbortSignal (abortable + throwIfAborted) and parseBlobRef only accepts a 64-hex hash, so a blobref whose hash is a path never reache
- #4845 (255 files) refactor(agent-core-v2): replace minidb with node:sqlite session index — Ported in b85f1c2f02 (S1-S4). Verified: sqliteQueryStore 15, sessionIndex 85+mirror 12, projectSessions 16, config 131, lifecycle 65, loop 67, fullCompaction 13
- #6125 (7 files) test: cover 8.3 short-name workspace roots on Windows and pin the retry guard — Partial port in the preceding commit: testkit shortPathOf + UNUSUAL_PATH_PART, kap fs 8.3 workspace-root escape case, watch short-path case, shortPathOf unit ca
- #6079 (5 files) test: cover engine-reachable gaps in the prompt cache catalog — Partial port in the preceding commit: llmRequester strict-retry cache-prefix case ported onto fork harness (5 pass). Not carried: dynamicActiveTools.verify addi
- #6133 (15 files) test(agent-core-v2): check session lifecycle in the engine random sequences — Partial port in 98c21e2435: sliceMainRecordsAtLatestTurn keeps pre-first-turn records (minus file-history) so a fork during the first turn keeps model/thinking/
- #6131 (9 files) fix(tower): wake the idle tower on abnormal worker death — Partial port in the preceding commit: death wake carried (recordTowerAgentDeath captures the markAgentDied entry, skips user-stopped agents via userCancellation
- #5897 (49 files) feat(telemetry): add session and auth lifecycle audit events — 47 of 49 files carried; 2 never carried - apps/kimi-code/src/cli/sub/command-harness.ts and packages/node-sdk/test/auth.test.ts. The port deliberately left the 
- #6019 (5 files) test(kap-server): settle session index read model before immediate reads — Partial port in the preceding commit: settleSessionIndexReadModel helper (waitForAssertion-adapted) + call sites in sessions (archive after resume), fs (additio
- #6210 (2 files) test(agent-core-v2): mock node:timers/promises and Date in sessionExport tests — Partial port in 60ec0241d2: repeated-export test uses jest Date fake timers instead of a 1.1s real sleep (31 pass/1 skip). Not carried: the node:timers/promises
- #6135 (30 files) feat(agent-core-v2): add skills.config to disable skills by name or path — Partial port in the preceding commit: skills.config section unified with fork hiddenFromModel/subSkills, SkillDisablePolicy + registry promotion, project/sessio
- #6157 (2 files) test(agent-core-v2): remove fixed sleeps and redundant stdio spawns in connectio — Partial port in the preceding commit: fake-timer no-retry proofs (permanent failures, missing env token), markRemoved deferred listTools gate, identical-config 

## 7. 探针审计（--verify 两轮）

首轮主台账：480 通过 / 13 跳过（Vitest 外来 runner）/ 23 失败 / 完整性 519/519。release 台账：80 通过 / 3 失败 / 完整性与缺行 0。失败逐项定性后修复 19 个探针（改名/删除/后续移植取代的后继信号或 historical: 反转探针），重跑确认转绿。本次提交的 binding.test 期望同步更新（#4840 用例：目录新增 draft-reviewer/spec-verifier（基线已过期）与 goal-verifier（本次基线））。 #5918 亦在本轮裁定（见 §1）。

仍红的 5 个探针均为真缺陷且源于 Dec 12 基线期（42476c1）移植、非本次基线提交引入：

- #5638 `dynamicActiveTools.verify`：`WireService.readLoopChain() requires open() first`（loopService 构造期快照与 wire open 顺序，#6085 引入面）。
- #6208 WaitFor steering 两时序：30s 超时挂死（#6085 harness 延迟激活与 steering 同步的交互；用例自 Dec 10 移植后未变，taskWaitTool 本次，仅超时文案变更）。
- #4890 follow-up-preferences、#5404 acp e2e-turn plan review：基线 worktree 同样失败（#5404 为 fake model 脚本步数不足）。
- #6131 tower inbox wake 文案：#6183 提交信息已记录 'pre-existing failure (inbox wake text)' 于基线。

## 8. 类型检查与本次基线验证

- 6 个基线提交全部通过 pre-commit 钩子（no-comments / anti-shell / oxlint type-aware）；过程中修复 4 处钩子问题（空 catch 改日志、正则字符类、2 处 body cancel 惯用法）。
- core、agent-core-v2 类型检查通过。kap-server/node-sdk/kimi-code 在 `persistent` 上跨包报错：两份 ThinkingConfig 定义漂移（llm-adapter 缺 `persistent` 字段而 profileService 读取它）是明确缺陷；基线 kap 亦有同类错误（3 个）。审计期间另有并发会话在编辑该功能（见 §9），其改动未纳入本报告结论。
- 未跑：desktop tsc+vue-tsc（耗时且工作区并发编辑中）、全仓 lint。

## 9. 并发会话与排除项

- 审计期间另一 kimi 会话在同一工作树并发编辑 persistent 功能（17:20–17:26 改动 profile/klient/node-sdk 等 17 个文件）。这些改动不是本次审计的产物，未提交、未回滚，留待其所属会话收尾。本报告所有台账修复仅涉及 `.upstream/ledger.tsv`、`.upstream/release-ledger.tsv` 与 binding.test 一行。
- `rust/`（35 个未跟踪文件，含 1.4MB 的 generated main.rs 与 4.1MB index.cjs）为 spike 脚手架，未提交、未删除。
- `apps/kimi-code/dist-web/index.html` 指向新哈希资源，而新资源在磁盘上但被 gitignore、旧资源已被重建删除：单独提交 index 会造成引用缺失，需整目录重建替换后另行处理，本次未提交。

## 10. 建议的后续队列（按依赖）

1. 先收 §6 的 partial 尾巴：#4845 的 minidb 包删除尾巴（memory/associativeMemory/LockFile 消费者迁移）、#6014 的 fake-timer 用例、#6106/#6131。
2. features 分层大件：#6006（378 files）、#5984（221）——与多条 pending 的文件重叠，先定其形态再逐个搬。
3. clientKind/可见性对：#5731 + #5743（#4845 已把过滤机制接好、kind 源 dormant）。
4. #5994 CLI 会话导入 + release-only #6219（同簇后续修复）。
5. §7 的 5 个真缺陷探针（#5638/#6208 修复后探针即转绿；#4890/#5404/#6131 为既有失败，修不修先立项）。
6. §5 的混合类候选逐项裁定；§4 中 #6056（Windows 套件）优先。

