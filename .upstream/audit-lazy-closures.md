# 偷懒式上游关闭审计与逐项处理台账

日期：2026-12-18
范围：`.upstream/ledger.tsv`（1134 行）与 `.upstream/release-ledger.tsv`（94 行）

## 0. 原则与判定标准

上游是事实源。下列说辞一律不能作为关闭上游项的充分理由：

| 说辞 | 为什么是偷懒 | 必须做什么 |
| --- | --- | --- |
| 现有模块/已有实现可复用 | 如果本地已有实现与上游最新实现等价且更优，上游就不会改；上游改动通常修的是旧设计修不了的问题 | 逐文件读 `git show <sha>:<path>` 的完整 post-image，与 fork 对比；按上游原 diff 移植，保留 fork 自有语义时登记 `.upstream/PLAYBOOK.md` 并有用户决定 |
| 难度太高 / 大重构 / 文件太多 | 上游已给出完整改动，工作量是执行问题，不是豁免理由 | 分批移植；禁止用 `fork-shape` 整条关闭 |
| 范围太大 / out-of-boundary / 以后再说 | 边界只决定批次，不决定最终是否合并；`partial awaiting #x` 若 #x 已合并且仍未做就是漏做 | 改回待办或直接完成；不得用审批链接/批次标签关闭 |
| 缺前置模块/依赖 | 规则要求按原名原路径补齐前置依赖再移植 | 先补齐依赖/模块，再搬本条 |
| 审批链接拿不到 | approval link 只约束台账 verdict 的审批记录，不改变“代码是否已移植” | 代码完整移植后记 `ported`（不需 approval link）；不完整就补齐 |
| 测试/e2e/harness 不搬 | 上游回归测试是行为契约的一部分；fork 缺 harness 是待补工作，不是测试豁免 | 逐条判断可适配的测试/工具，不能批量 `not-applicable` |
| release metadata 不搬 | 规则要求发布内容完全合并时同批同步版本与 changelog | 按 tag 同步 `package.json`、`bun.lock`、`CHANGELOG` 与 docs changelog |
| `equivalent` 但仍有缺口 | `equivalent` 要求行为 1:1；带 `not carried/absent/allowlisted/fork-shape` 的不能算等价 | 补齐缺口或降级为待办；不得靠映射掩盖缺失文件 |

## 1. 总盘

主台账：`ported 536 / pending 166 / not-applicable 243 / equivalent 115 / blocked 74`
release 台账：`ported 40 / equivalent 24 / not-applicable 26 / blocked 4`

偷懒式关闭的分布：
- `blocked` 74 行全部挂着同一条 legacy 审批 `user (spec nova-cable-black-widow approval 2026-12-16)`；其中 73 行正文写 `approval link unavailable` / `R3 blocker`。
  - 18 行是探针已过/此前已 closed、仅因审批链接被挂 blocked（`R3 blocked residual`）。
  - 56 行是 `not carried / fork-shape / test-only / e2e / release`，等着审批链接把它关成 equivalent/NA。
- `not-applicable` 243 行：133 行 `approved_by` 只是批次名（`2.9.0 sync` 74、`2.10 sync` 58、`M42` 1），17 行没有审批人；其余标 `user`/`user (2.10 audit)`。
- `equivalent` 115 行：52 行正文带 `not carried / absent / remaining / fork-shape / allowlisted` 缺口文字；68 行 `approved_by` 为 `-`。
- release 台账：4 行 blocked（`#5516 #4971 #4876 #5166`），26 行 not-applicable 含 `#6070 #6182` 等版本升级行（直接导致版本号停在 2.9.0）。

批量裁决提交（直接批量改 verdict）：
- `2149f2caa6` adjudicate eighteen §4 test-infra rows as not-applicable（18 条）
- `729af9c0b7` adjudicate §4 e2e rows：`#5981 #6012 #6069 #6093 #6108 #5838` NA，`#5895` partial
- `7986692d47` adjudicate twelve more §5 rows：`#5839 #5840 #5932 #5975 #5976 #5982 #5987 #5988 #6086 #6130 #6137` NA，`#5900` equivalent
- `d256fffe7a` adjudicate nine §5 rows：`#5911 #5916 #5924 #5942 #5960 #5965 #5966` NA，`#5914 #5915` equivalent
- `3d139f8333` close seven e2e/CI rows as not-applicable
- `db9e6375a8` / `16ead544f7` / `5209ee8c98` / `846858854b` close 2.10.0 rows / residuals as R3 blockers
- `329e1be789` close 72 more 2.9.0 rows from the file-level audit
- `08d57ecc61` close 31 remaining 2.10.0 rows using approval links（只改台账，不补文件）

## 2. 完整清单（按处置优先级）

### P0 台账与事实不符（代码已 port，行仍写 NA/blocked/equivalent）

- `#6044` `fix(core): allow quiescence with parked notifications on a held loop` — 12-13 记 not-applicable，证据称 fork 没有 `quiescent()/quiesceAndClose/hasNotify`；12-17 `ab0788b09b` 已按 `#5831, #6044` 移植，`packages/core/src/loop/loop-actor.ts:1264` 含与上游完全一致的 `hasNormal || (!held && hasNotify)` 逻辑。待改 `ported` 并补测试探针。
- `#5831` `refactor(core,agent-core-v2,node-sdk,klient): move loop holds into loop actor...` — 现记 `equivalent`（映射 e2e 路径），但 `ab0788b09b` 实际按上游移植了 loop holds/quiescence；待核对 6 个 e2e 文件后确定 `ported` 或保留已审批映射。
- `#6087` `refactor(core): calibrate LLM token usage...` — 12-12 先记 `out-of-boundary` / not-applicable，12-16 改 blocked residual（探针通过，仅缺 approval link）；需核对代码是否已完整移植。
- 其他 18 条 blocked residual 同组：`#5592 #5618 #4699 #5779 #5528 #5438 #5579 #4862 #6279 #4779 #6273 #5056 #4764 #5651 #5018 #5730 #4720`。

### P1 blocked residual（18 条，探针已过，仅被审批链接挂住）

`#5592 #5618 #4699 #5779 #6087 #5528 #5438 #5579 #4862 #6279 #4779 #6273 #5056 #4764 #5651 #5018 #5730 #4720`

### P2 blocked 产品/架构类（28 条）

`#5236 #5314 #5557 #5387 #5247 #6213 #5549 #6132 #6136 #5130 #6229 #6168 #6187 #5746 #6178 #6271 #5742 #5206 #5541 #6283 #5719 #5561 #5744 #6226 #6276 #6228 #6270 #6165`

典型：
- `#6213` 247-file scoped-service/feature/tool composition — "fork composition differs"，26/247 路径未搬。
- `#6270` 87-file KAP API DTO 统一 — 原话 "large refactor not carried"，15/87 未搬。
- `#6228` post-compaction pluggable retention — 原话 "fork has #6161-style shim not 622-line strategy"，15/15 路径都在树里。
- `#5236` loop turn 状态机 — "Fork keeps its loop-actor/state architecture instead of upstream's turn state-machine files"。
- `#5742` / `#5744` — "behavior is covered by existing suites / existing coverage"。
- `#5347`（NA 行，见 P5）— 上游修复 web/desktop 审批弹窗偶发不显示，被以 "fork broadcaster 没有 sendGlobal/resolveSessionFacts/session.updated" 跳过。

### P3 blocked 测试/CI/e2e（25 条）

`#5380 #6148 #6151 #6249 #5477 #6211 #6243 #6181 #6210 #6145 #6255 #6239 #6256 #6152 #6171 #6154 #6146 #6201 #6135 #6157 #6269 #6225 #4538 #6174 #5570`

（其中 `#5432 #6244 #5310` 为 release metadata 类 blocked，见 P4）

### P4 blocked release（3 条）

`#5432` back-sync release/2026-11-25；`#6244` sync release/2026-12-10；`#5310` sync release 2.7.3/1.4.3 — 均以 "fork version rules / metadata not carried" 挂起。

### P5 not-applicable 需重审（243 条）

产品/工具/CI 等非纯文档类（18 条）：
`#4655 #4599 #5911 #6227 #5648 #5079 #4310 #5513 #5916 #6044 #4965 #4870 #6031 #5489 #5347 #5644 #5649 #5732`

文档/工具链（11 条）：
`#4748 #5160 #5906 #5187 #5924 #5384 #5652 #5991 #5805 #5637 #5484`

release/changeset/changelog/web-dist（30 条）：
`#4497 #4387 #4898 #4595 #4672 #4871 #4488 #4976 #4765 #4835 #4685 #4913 #4783 #4750 #5918 #4816 #4542 #5277 #5542 #5039 #4661 #4453 #4722 #4859 #5188 #4667 #5534 #4741 #4873 #4674`

测试/CI/e2e（184 条）：
`#5796 #6108 #5631 #5623 #5789 #5944 #5092 #5959 #5148 #5966 #5932 #5630 #6092 #5902 #6224 #5814 #5530 #5798 #5517 #6130 #5884 #5840 #5660 #5609 #6017 #5499 #5841 #5556 #5503 #5264 #5386 #5038 #6010 #5389 #6156 #5601 #5088 #5311 #5616 #6098 #5500 #5654 #5765 #5574 #5309 #5610 #5435 #5084 #6155 #5633 #5373 #5788 #5003 #5951 #5138 #5575 #5879 #5851 #5952 #5898 #5885 #5597 #5572 #5371 #5965 #5718 #5474 #5988 #5607 #6195 #5849 #5504 #5859 #5473 #6040 #5904 #5716 #5941 #5664 #5535 #5488 #5950 #5976 #5374 #5846 #5658 #5661 #5553 #5838 #5545 #5655 #5887 #5577 #5642 #5852 #5512 #5844 #5968 #5304 #5578 #5431 #6013 #6011 #5860 #6093 #5931 #5907 #5867 #5987 #5940 #5937 #5451 #5760 #5883 #5656 #5975 #5569 #5919 #5945 #5476 #5958 #5869 #5327 #6104 #5717 #5954 #5365 #5526 #6050 #5482 #5942 #5848 #5251 #5423 #5540 #5493 #5486 #5881 #5926 #6086 #5813 #5498 #5596 #5790 #5606 #5324 #5323 #5641 #5938 #5560 #6200 #6137 #6012 #5982 #5582 #5320 #5971 #5625 #5960 #5598 #6129 #5653 #6051 #5759 #5410 #5624 #5835 #5892 #5953 #5458 #4746 #5856 #6097 #5981 #6069 #5839 #6091 #6009 #5430 #6192 #6016 #5853 #5800 #5886`

### P6 equivalent 有水分的 52 条

`#5429 #5445 #4998 #4886 #5013 #5200 #4422 #4930 #5442 #5460 #4791 #5914 #5831 #5895 #5829 #5617 #5150 #5202 #5058 #6048 #4811 #5628 #5259 #5915 #6056 #5199 #5385 #5834 #5826 #5049 #5900 #6004 #5293 #5801 #6079 #6133 #4757 #4708 #5996 #5681 #5791 #5272 #6105 #5722 #5015 #5437 #5422 #5955 #5963 #5925 #5072 #5997`

### P7 release 台账非 ported（54 条）

blocked（4）：`#5516 #4971 #4876 #5166`
not-applicable（26）：`#4927 #5414 #6182 #- #4889 #6164 #5857 #5349 #5418 #- #- #5192 #5519 #4918 #5163 #6070 #5832 #- #5094 #5232 #4981 #4987 #- #5863 #- #5020`
equivalent（24）：`#4888 #4992 #4993 #4994 #6172 #5352 #5909 #4907 #5099 #5100 #5098 #6158 #5409 #5191 #5822 #5910 #4999 #4989 #5379 #5381 #5096 #5303 #4885 #5300`

（`#6070` 2.9.1、`#6182` 2.10.0、`#6244` back-sync 10 日 与版本同步缺口同一根因。）

## 3. 逐项处理顺序与门槛

每条的处理门槛（来自 `.upstream/PLAYBOOK.md` 与 `specs/upstream-sync-ledger/design.md`）：
1. `git show <sha>` 通读全部文件；对每个源文件读上游完整 post-image 并与本地对比（不只看 hunk）。
2. 必须按上游原名/原路径移植；缺依赖/前置模块先完整补齐；不改名不建近似替代。
3. 测试按 fork 的 `bun:test` 形态完整适配并运行；不删校验。
4. 台账探针改为真实可执行测试/grep；文件完整后改 `ported`（`ported` 不需 approval link）。
5. 相关检查：typecheck、受影响包测试、`check:no-comments`、必要时 `bun run lint`；更新本文件的状态。

处理队列：
1. **P0 台账纠错**（#6044、#5831、#6087 及 18 条 residual 核对）。
2. **P1** 逐条核对 18 条 residual：文件齐则直接 `ported`；缺文件补齐后再 `ported`。
3. **P2** 从产品缺口最大影响优先：先 `#5347`、`#6228`、`#5742`、`#5744`、`#5236`、`#6270`、`#6213` 等，逐条按门槛移植。
4. **P3/P4**：测试/CI/release 逐条处理；版本元数据按 2.10.0 tag 同步。
5. **P5/P6/P7**：逐条复核，撤回偷懒式 NA/equivalent，真正等价的写清逐文件证据并保留审批。

## 4. 处理记录

### 已完成

- **#6044** — 台账原判 `not-applicable` 事实错误：`ab0788b09b` 已移植 loop hold/quiescence，`packages/core/src/loop/loop-actor.ts:1264` 含上游同一行。验证：`bun test --isolate packages/core/test/loop/hold.test.ts` → 10 pass。台账 probe 改为 hold test，verdict → `ported`。
- **#5347** — 上游修审批/提问弹窗偶发不显示。按 fork 的 `event.session.work_changed` wire 适配：`enqueueWorkChanged` 在帧发送时从 live `ISessionActivityView` 读取 `pending_interaction`（读不到时回退到入队时状态），其余字段保持 activity 变化快照。移植上游 4 个回归场景（turn start/end 后紧接 approval/question、连续 approval）。验证：`sessionEventBroadcaster.test.ts` → 102 pass。台账 → `ported`，probe 为新增用例。
- **#5746** — `useSessionInfo` 及 store/panel/client/test/baseline 全部 12 文件已随 #5091 等落地（之前仅缺的 app-boundaries baseline 条目已由后续提交解决）。验证：grep probe 与文件完整性。台账 → `ported`。
- **#6227** — 补全 Canary PR preview 的 `node-pty` 加载修复：`stage-pr-preview-package.mjs` 拒绝预览 `.cjs` 中宿主模块的 `import()`（要求 require），`tsdown.config.ts` 预览构建设 `dynamicImportInCjs: false`；移植上游 4 个拒绝场景测试。验证：`apps/desktop` vitest `tests/main/release/pr-preview.test.ts` → 29 pass。台账 → `ported`。
- **#5742** — fork 已把 approval/task 动作拆到 `useApprovalActions`/`useTaskActions` 并接好 `$resetSession`；补齐缺失的 `packages/app-client/test/approvals-store.test.ts`。验证：`vitest run test/approvals-store.test.ts` → 3 pass。台账 → `ported`。
- **#6226** — 完整移植 Canary PR preview 二实例修复：`single-instance.ts` 锁只取一次，`pr-preview-boot.ts` 在计数 boot failure 前检查锁并跳过二实例的 boot 记账，rollback 改为 `rollBackPrPreview` + `logPrPreviewBootOutcome`（`index.ts` 在日志初始化后调用），screenshot-diagnostics 跳过锁；移植 lifecycle/pr-preview/single-instance 回归用例。验证：desktop vitest 三套件 → 77 pass。台账 → `ported`。
- **#6273** — 补齐两个缺失文件并完成 #6129 验收基础设施：`testkit/src/model/acceptance/*`（8 文件，含 #6273 最终 `mfjs.ts` 根类型规则）、`fake-model` 接入 `checkRequests`/`SentReplies`/tool-call `extensions`、四个协议 codec 接入 `requestProblems`、`acceptance.test.ts`（46 pass）；core 5 个 LLM 套件接入 encode 验收检查并补 3 个新夹具（133 pass）；testkit typecheck clean。testkit README/docs 更新了 `checkRequests`、`extensions` 与 Provider acceptance 说明。台账 → `ported`。
  - 注：#6129 本行仍为 `not-applicable`：其 13 个缺失文件已补 12 个，仅剩未搬运的 `packages/agent-core-v2/test/harness/resume-twin.ts` 一行调用改动（#5932 未搬的 harness）；无 approval link 不能改其 NA 证据，留待补 resume-twin harness 或审批映射。

### 处理中 / 需审批链接才能落账

- **#5130** — 4 个缺失测试夹具已按上游补齐并注册到现有 index（`json-object`、`anthropic-heic`、`tool-result-text`、`response-format-and-tool-text`；`tool-result-text` 按 fork 后续 encoder 的 `status: 'completed'` 适配）。验证：core google-genai/kimi/openai/openai-responses 四套件 → 104 pass。台账仍为 blocked：#5130 上游还改 `pnpm-lock.yaml`，`--set ported` 因该路径缺失被 closure 拒绝；需要将 `pnpm-lock.yaml` → `bun.lock` 的 mapped equivalent 配上维护者 approval link 才能改账（代码已完成）。
- **#5206** — 应用分支 backfill-tradeoffs 的 `89423a903b`（programMcpSets 103 行 + projectWorkDir.test 48 行 + projectMcp wiring）与 `fcdda910d0`（Windows 8.3 短路径断言修复）。验证：agent-core-v2 `programMcpSets.test.ts` + `projectWorkDir.test.ts` → 3 pass。台账仍 blocked：7 个上游路径已随 fork 后续重构迁移（apps/desktop diagnostics/sessionExport/forkTurnSlice/searchService/serviceRegistry），需要维护者 approval link 才能写 mapped equivalent；文件缺口已补齐。
- **#6129** — 完整性复核补齐：testkit acceptance 46 pass；core 5 个 encode 验收套件接入 `acceptanceProblems`（现 155 pass，含 kimi schema）；`resume-twin.ts` 的 `checkRequests: false` 已在树；补齐缺失的 agent-core-v2 集成测试（standard JSON schema tools、openai/anthropic/google 签名回放、MCP 工具名 4 协议，与 legacy 用例共 18/19 pass，剩余 1 个 manual-compaction 后台通知用例为工作树既有超时）；testkit README/docs/model.md/AGENTS 已同步。
- **#6087** — 复核发现原 blocked residual 的 probe 是假阳性：probe grep 的 `tokenCountingAgentModel.ts` 是上游本次删除的旧文件，fork 仍保留它，实际 99 文件大改动未移植（7 文件 never carried、2 旧文件 kept）。列为待完整移植大项。
- **#6273** — 已在 P0 完成并改 `ported`（见上）。
- **#6229** — 按 `7cfe46e0f0` 完整移植 ModelQuickMenu→ModelSelectMenu / ModelQuickSheet→ModelSelectSheet 改名及自定义选项：新增 `ModelMenuOptionRow.vue`、`packages/app-core/src/modelSelectMenu.ts`（保留 fork 的 `defaultModelId` 与 `set-default-model`，合并上游 `select-option`/`options`），Composer 与 desktop browser-overlay 改用 `payload` + `action` API；解决 9 个冲突并保留星标默认模型、`submitOnCtrlEnter`、`focusSearch` 等 fork 特性；同步 TUI parity ledger 路径并修正 3 处过期的 `composer-menu-pop-leave-active` 断言为 `ui-menu-pop-leave-active`。验证：app-components `modelSelectMenu.test.ts` + `modelSelectSheet.test.ts` + `composerMenuViewportClamp.test.ts` → 68 pass；apps/desktop browser-overlay 四套件 → 91 pass；tuiParityEvidence/Ledger → 7 pass；apps/desktop `bun run typecheck`（tsc+vue-tsc）通过。台账 probe 改为新增选项用例，updated 2026-12-19，verdict `ported`。
- **#6136** — 按 `6def98c150` 移植 provider model list 走 kap-server：新增 `@moonshot-ai/kimi-code-product/provider-models` 公共库（URL 候选、headers、解析、响应分类/脱敏、2 MiB 限制）与 `packages/kap-server/src/services/providerModelsFetch.ts`，接入 `POST /api/v1/providers:fetch_models`、app-core daemon client/types/hostRouting、app-client `useModelProviderState`/`useKimiWebClient`、`ProviderForm` 与 desktop overlay bridge，刷新 KAP schema/API surface digest 并新增 changesets。fork 适配：`fetchProviderModelsRequestSchema` 加 `.strict()` 满足 fork 请求体守卫；`useModelProviderState` 传入 fork 的 `KimiWebApi` 对象；kap 新测试改用 `bun:test` + `setEnv/restoreEnvs/waitForAssertion`；`defaultModelsBaseUrl` 与 2 个对应测试保留。验证：product 50 pass；app-core 81 pass；app-client `modelThinking` 105 pass；desktop provider bridge 30 pass；kap-server fetch/surface 24 pass；kap-server typecheck + desktop typecheck 通过；locale keys/placeholders、strict-request-bodies 通过。台账 probe 改为 fetch surface 用例，updated 2026-12-19，verdict `ported`。

### 2026-12-19 已存在项完整性复核（#6273/#6129/#6228/#5744/#5247）

- **#6273**：`schema.ts` 根类型修复与 `schema.test.ts`（31 pass）在位，但复核发现 `testkit/src/model/acceptance/mfjs.ts` 仍保留已被 #6273 删除的 `type` next to `anyOf/oneOf` 拒绝规则、`acceptance.test.ts` 仍是旧 `Composite` 用例、README 仍写旧规则，且缺少 `testkit-model.test.ts` 的 legacy root-oneOf MCP 恢复用例。已全部补齐并验证；台账 probe/evidence 更新为实际测试。
- **#6129**：复核发现仅 core 验收套件与 testkit acceptance 半落地——`core/test/llm/harness.ts` 无 `rejections` 参数、5 个核心 LLM 套件未调用 `acceptanceProblems`、`testkit-model.test.ts` 缺 4 个上游集成用例，testkit 文档也未更新。已补 `rejections` 验收接线（155 pass）与 4+1 用例（18/19 pass；1 个既有 manual-compaction 后台通知用例超时），并补 testkit README/docs/AGENTS 文档。台账 probe 改为 `reports a request the real provider would reject through verify()`。
- **#6228**：复核发现仅 retention 策略与多数测试在位；`fullCompaction.test.ts` 缺 5 个上游用例，3 个 changeset 未搬，未版本化 legacy replay 因改用 `selectLegacyCompactionUserMessages` 行为漂移。已恢复 `selectLegacyTruncatedUserMessages`（legacy replay 用例通过）、补 3 个 changeset；但用上游 5 个用例验证时发现 pending-prompt 水位/触发依赖尚未移植的 **#6087**（`checkAutoCompaction` 仍按 `tokenCountWithPending()` 而非最新 assistant usage；`protectedTailStart` 把 pending prompt 归入 exempt tail 导致超大 prompt 不被裁剪），因此 #6228 行已从 `ported` 降为 `pending`，待 #6087 一并完成；`fullCompaction.test.ts` 当前 143 pass，`context.test.ts` retention 相关 10 pass（另有 4 个既有投影断言 `toolCalls: []` 过期失败）。
- **#5744**：源码与 tests 文件已在树，唯一缺失的 `clears only the target session goal and version` 用例已补；`goal-actions/goal-store/session-deleted-teardown/workspace-state` 289+26 pass，台账 probe 更新。
- **#5247**：复核发现多处缺口并补齐：`app-core/modelSwitchConfirm` 与上游不一致（session_type 必填/警告/通配符/移除 `new` 动作；18 tests pass），`useKimiWebClient` 仍保留旧 `new` 迁移与缺 `applySelectModel`（app-client switch/gate 44 pass）；desktop browser-overlay 缺 `size: 'xs'`、`submitOnCtrlEnter` 透传、mobile effort-confirm 守卫及 IME/highlight/onDismiss 测试（27 pass）；`app-core/nativeMenu.ts` 补 note `size`。既有 `agentStateFrames.test.ts` 仍有 3 个与本次无关的乐观 model 写入失败（先前已存在，待后续处理）。
- 验证基线：`apps/desktop` typecheck（tsc+vue-tsc）通过；`check:locale-keys`、`check:locale-placeholders`、`check:strict-request-bodies` 通过；`check:no-comments` 仅剩既存 `completionGuard` 50 条违规（非本轮改动）。

### 可复用的分支工作（未合入 main）

- 仓库另有工作树 `D:/kimi/kimi-code-backfill`（分支 `feat/backfill-tradeoffs`，tip `27f0c86503`），包含 21 个本地提交，覆盖 #6228（compactionRetention 609–698 行 + 16 文件）、#5247（workspace/swarm/effort-switch 行为）、#5557（图标注册表下移 162 文件）、#5489+#5644（移除内置工具/默认设置）、#4599（删除 kosong 包）、#4965（移除废弃路由）、#5206 初版、#6135 测试回填、#5721、#5929、#6061、#5998/#5880、OpenHarmony、minidb S5 等。该分支与 main 合并存在多处冲突（`git merge-tree` 已确认），且不在 HEAD 祖先链中；本轮只取其中无冲突的 #5206 wiring（`89423a903b` + `fcdda910d0`）应用到 main，其余提交可作为后续移植的现成实现参考/需要用户决定是否合并。

### 工作树临时说明

- 工作区原有未提交修改中有两处导致测试无法加载：`packages/agent-core-v2/src/app/clientKind/clientKind.ts` 删除了 `isImportableClientKind`/`ImportableClientKind` 但 `sessionImportHint.ts` 仍引用；`features/tower/towerService.ts` 引用不存在的 `TurnStarted`。测试期间临时补回/回退了这两处，结束前已恢复原件，不纳入本次改动。当前工作树仍处于这两处预存破损状态（与本次改动无关）。

### 本轮剩余队列（下一轮继续，按顺序）

1. **#6087**：99 文件大项（当前 probe 是假阳性）。按 `git show 37e1da286b` 分 core usage/completion、compaction 锚定、tokenCounting 删除、testkit/kap/node-sdk/vis 适配逐批移植，补 7 个 never-carried 文件。
2. **被 closure 规则卡住、代码已完成的 row**（需维护者给 GitHub approval link 才能落 `equivalent` + mapped paths）：#5130（pnpm-lock→bun.lock）、#6165（7 个 browser 路径）、#5955/#5395/#5834/#6048（allowlisted 路径）、#6187（request-cost baseline）、#6279（e2e 文件）等；另 18 条 R3 residual（#5592 等）只差 approval link 或路径映射。
3. **release 版本同步**：按 2.10.0/2.10.1 tag 同步 `package.json`、`bun.lock`、`CHANGELOG` 与 docs changelog（见上一轮结论；`apps/kimi-code` 仍 2.9.0）。

已完成项（#6273、#6129、#5744、#5247、#6229、#6136 等）见上方「已完成」与复核记录；#6228 已降为 `pending`，原因与剩余工作见「已存在项完整性复核」；#6087 是解除 #6228 阻塞的下一项。
