# 需求：梳理本仓测试体系 + 好测试写法 + 两正一负模板

## 目标

产出一份可核查的中文报告 `specs/sentry-patriot-cable/test-landscape.md`，回答三个问题：

1. 本项目有哪些测试（类型、位置、用什么 runner 跑、怎么跑、CI 跑哪些）。
2. 一个好测试应该怎么写：以大厂与官方一手来源为准（Google、Microsoft、Bun 官方文档），行业综合来源（Martin Fowler 测试金字塔）只作框架并明确标注。
3. “两正一负”测试应该怎么写：给出本仓口径的定义、模板与可运行示例。

## 读者

在本仓写测试的贡献者与 agent。报告应能直接指导下一步写测试，不需要再翻 `DEVELOP.md` / `CONVENTIONS.md` 全文；但规则本体仍归那两份文件所有（见边界）。

## 已核实事实（调查证据，2026-12-10）

- 本仓测试以 `bun:test` 为主，例外是 `apps/desktop` 与六个 Vue/web 客户端包的 Vitest 分流，规则与命令见 `DEVELOP.md` → Testing Instructions、`CONVENTIONS.md` → Testing Rules（本 spec 只引用，不复述）。
- `packages/*/test/**/*.test.ts` 共 1567 个文件（Glob 计数）；`apps/desktop/tests/**/*.test.ts` 共 312 个；`scripts/test/` 27 个测试文件；`tests/scenarios/` 为独立 KAP 场景套件（ fake model 经 REST/WS 驱动真实服务端）。
- 根入口 `bun run test` → `scripts/run-tests.mjs`，按 workspace 的 `test` script 逐包执行；`test:heavy` 与 bench 不在默认运行内（`DEVELOP.md` → Running tests / Benchmark commands）。
- `packages/testkit` 是共享测试基础设施（fake model / KAP driver / fixtures / contract golden），其用法在 `packages/testkit/README.md` 与 `packages/testkit/AGENTS.md`。
- “两正一负 / 正例 / 反例”在全仓零命中：这是新口径，不是既有约定，必须在本 spec 中定义，不能假装是仓内现有规则。
- 外部来源已实测可取（2026-12-10 FetchURL 成功）：Bun 官方 writing-tests 文档、Microsoft Learn 的 .NET 单元测试最佳实践页、Martin Fowler 的 Practical Test Pyramid、Google Testing Blog 首页（及 2026-06-04 的 “Choosing Values for Robust Tests”，但正文未完整取到）。Google《Software Engineering at Google》测试章的 abseil 链接返回 404，未核实前不得引用。

## 边界

- 只写报告文档，不改任何生产代码、测试代码、runner 脚本。
- 不新增测试框架、不改 `bunfig.toml`、不设覆盖率目标。
- 报告中的计数是带日期与复算命令的快照，不宣称永久准确。
- 外部论断只允许来自实现阶段逐条 FetchURL 核验过的一手/官方页面；取不到正文的来源（如 Google Testing Blog 那篇）要么取全、要么只列链接不引内容，不得凭搜索摘要编造。
- WebSearch 在本会话返回 403（订阅权限），实现阶段同样预期不可用；联网核验走 FetchURL 直取已知 URL。

## 不在范围内

- 把“两正一负”落成 lint 门禁或 CI 检查（后续另行立项）。
- 重写或补齐任何现有测试；发现缺测只记录在报告的“缺口观察”节，不在本 spec 修复。
- 把报告结论回写 `CONVENTIONS.md` / `DEVELOP.md`（默认方案不做；批准时可由用户选另一方案，见 design）。

## 待用户确认的定义：两正一负

“两正一负”无现成标准定义，本 spec 采用如下工作定义（批准时可改）：

- 正例一：典型成功路径（happy path），一个 Act，断言可观察行为。
- 正例二：与正例一不同输入类（equivalence class）的成功路径——边界值、空集合、次级分支或等价类变体；与正例一输入类相同只加断言的不算第二个正例。
- 反例：失败路径——非法输入、错误传播、取消/超时——断言错误信号（错误码/消息/事件）且关键状态不变（无部分写入、无多余副作用）。
- 三者是下限不是上限：每多一个风险面（新分支、新错误通道）就多一组。

若用户对“两正一负”另有口径（如 2 条正例指正常+边界值、反例指异常值），以用户口径为准，模板随之调整。
