# Spec Preflight Review

- draft sha256: fc9ee1ce7df71cf781b8b8d7116cdfe9317704965e29c56a92f57f55de95f1b7
- verdict: passed
- summary: 当前草案可提交用户批准：此前方案 B 范围矛盾已修复（tasks 绪言与 T5 均允许 CONVENTIONS.md 与 DEVELOP.md 两处改动且限定 diff 范围）；目标、边界、非目标、两正一负待确认定义、T1-T5 的 Covers/Verify/Pass/Evidence/Report 均齐备；关键仓库事实经复核成立。剩余问题均为建议级骨架精度，不阻断批准，实施阶段 T1/T2 已设复算与核对门。

## Findings

- [suggestion] scope: design Bench 行写 *.bench.ts 已见 8 个且分布含 apps/kimi-code render-memo，但 Glob 实得 packages 下 8 个（agent-core-v2 6、kap-server 2）加 apps/kimi-code/test/tui 下 3 个共 11 个，8 的口径与包含 apps 的表述不一致。 (required fix: 把计数口径写清为全仓 11 个（packages 8 + apps/kimi-code 3），或明确 8 仅指 packages 口径并单列 apps 的 3 个。)
- [suggestion] scope: design Desktop 行把 web/renderer/backend 一并描述为按 vi.hoisted/fake timers/importOriginal 内容嗅探分流；实际 apps/desktop/scripts/test.mjs:45-58 的嗅探只针对 web/renderer，backend 在 :60-70 按是否 import 'bun:test' 路由、其余走 Vitest leg。 (required fix: 在分类表骨架中分开两条路由规则（UI 嗅探清单 vs backend 按 import 名），或注明该细节以 T1 核对 test.mjs 为准。)
- [suggestion] requirements: requirements 三个目标只有自然编号 1/2/3 而无稳定需求 ID，tasks Covers 以目标 n 引用，T5 Covers 三项目标的完整性较笼统。 (required fix: 给三目标补 R1/R2/R3 式 ID 并让 T5 Covers 逐条列出，便于 verifier 勾销。)
- [suggestion] scope: design 主体行称经 run-package-tests.mjs pooled 并行、默认 30s 超时，未注例外（DEVELOP.md:607 core/app-i18n/testkit/vite-preset 跑 plain bun test、pi-tui 特殊，:611 多个包降超时到 1s/5s）；脚本行以 bun run test:scripts 为入口也不准确，package.json:56 该脚本只含 scripts/test 与 scripts/prompt-optimizer/test，scripts/checks/*.test.mjs 走 CI lint job（.github/workflows/ci.yml:204）。 (required fix: 骨架中补例外指针（DEVELOP.md:607-611）并拆开脚本行入口：test:scripts 覆盖范围、CI lint job 的 checks 测试、tools/bun-migrate 自有 runner 各自标注。)

## Checked

- 计数复核：Glob packages/*/test/**/*.test.ts 显示 1566-1567/1567、apps/desktop/tests 显示 311-312/312、scripts/test 恰 27 个，与 requirements 已核实事实一致；packages bench 8 个、apps/kimi-code bench 3 个
- 根入口 package.json:54-61,96（bun run test、test:scripts、test:heavy、test:bench）存在；DEVELOP.md:635-645 窄跑命令形态与 T2 的 (cd packages/core && bun test --isolate test/tool/args.test.ts) 一致
- DEVELOP.md:600-626 Testing Instructions 与 CONVENTIONS.md:146-158 Testing Rules 存在，.resolves 急切结算禁令（:151）、skip 须带条件与原因（:158）、先窄后宽（:153）与 design 引用一致，未见全文复述
- 方案 B 对齐：tasks 绪言允许 CONVENTIONS.md Testing Rules 加模板要点并在 DEVELOP.md Testing Instructions 加一行指针，T5 git status 白名单含两文件且限定 diff 落点，与 design 方案 B 及 requirements 不在范围内回写默认不做、批准可选一致
- 示例出处：packages/core/test/tool/args.test.ts:21-41 确有 parseToolCallArguments 三组用例；tests/scenarios/conversation.test.ts:64 bash 回传、:85-86 manual 审批、:214/:232 httpError；packages/testkit/README.md:59,115 model.verify 与 :90 streamError 均存在，packages/testkit/src/model/steps.ts:136 定义 streamError
- 分类骨架其余项：六个 Vue/web 包与 run-split-suite 分流见 DEVELOP.md:608；apps/desktop/scripts/test.mjs:48-56 UI 嗅探与 :94-110 Vitest leg；packages/kosong/test/cache-field-parity.test.ts、apps/vscode/test/*.integration.test.ts 存在；scripts/perf/run-benches.mjs:22-26 manifest 驱动
- CI 核对：.github/workflows/ci.yml:105 test-heavy、:135-138 test-windows if:false、:184-204 lint job 跑 scripts/checks/*.test.mjs、:211-259 review job 跑 zig build test、:20 superagent-host 存在
- 全仓 Grep 两正一负|正例|反例 仅命中 specs/sentry-patriot-cable 本身（spec-review.md:23 记录写就前零命中），支持须在本 spec 定义的论断
- not checked: 外部来源（Bun/Microsoft Learn/Fowler/Google Testing Blog 四个 URL）——本审查环境无 FetchURL 工具，未复取正文；规格已把逐条取证设为 T3 且要求取证失败来源不得引用论断
- not checked: T2 窄命令实跑与 T4 同步示例实跑——本审查只读无执行工具，未运行 bun test；规格已把实跑与输出留痕设为 T2/T4 的 Pass/Evidence
