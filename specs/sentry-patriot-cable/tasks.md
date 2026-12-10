# 任务：本仓测试梳理与两正一负指南

实现阶段只新增 `specs/sentry-patriot-cable/test-landscape.md`（方案 A 批准时）；方案 B 批准时在报告之外另允许两处既有文件改动：`CONVENTIONS.md` → Testing Rules 一节内加入两正一负模板要点、`DEVELOP.md` → Testing Instructions 加一行指向 `test-landscape.md` 的指针，验收口径见 T5。进度记入 `progress.md`，不要改本文件与 `verification.md`。

### T1 复算计数并定稿测试分类表

Covers: requirements 目标 1、design 分类法。

- Verify: 对下列口径逐个用 Glob（`head_limit: 0` 或记录总数行）复算并记录数值与命令：`packages/*/test/**/*.test.ts`、`apps/desktop/tests/**/*.test.ts`、`apps/kimi-code/test/**/*.test.ts`、`apps/vscode/test/**/*.test.ts`、`scripts/test/**/*.test.ts`、`tests/scenarios/**/*.test.ts`、`packages/*/test/**/*.bench.ts`；另核对 design 表中每个类别的位置与 runner 入口确实存在（读对应 `package.json` 的 `test` script 与 `bunfig.toml` 的 `pathIgnorePatterns`）。
- Pass: `test-landscape.md` 含分类表，11 类齐全（主体、分流、desktop、场景、E2E、契约、heavy、bench、脚本、Rust、Zig 检查），每类有位置、runner、入口命令、是否进默认 `bun run test`；每个计数旁有复算命令与日期（2026-12-10 调查基线 1567 / 312 / 27 作为对照，复算不一致须写明差异原因而非直接覆盖）。
- Evidence: 各 Glob 的总数输出或命令输出摘录，记入 `progress.md`。
- Report: verifier 在 `verification.md` 的 T1 节复算至少 2 类计数并与报告比对，逐类标注一致/不一致与行号。

### T2 运行命令矩阵

Covers: requirements 目标 1（怎么跑、CI 跑哪些）。

- Verify: 从根 `package.json` 与 `DEVELOP.md` → Testing Instructions/Running tests 核对：根 `bun run test`、`bun run test:scripts`、`bun run test:heavy`、`bun run test:bench`、包内 `bun run test`、单文件 `bun test --isolate <file>`、按名过滤 `--test-name-pattern`，及 CI 的 test/test-heavy/lint/review/superagent-host 各 job 对应关系；并实跑一条窄命令证明矩阵可执行：`(cd packages/core && bun test --isolate test/tool/args.test.ts)`。
- Pass: 报告含“从窄到宽”命令矩阵表（改动范围 → 命令 → 预期范围），每个命令与真实 script 逐字一致；窄跑命令 exit 0 且输出被引用（含 pass 数）；明确标注 test-windows 当前 `if: false` 停用、bench 不进默认运行。
- Evidence: 实跑命令与结尾输出（pass/fail 计数行）记入 `progress.md`。
- Report: verifier 复核矩阵每行命令能在 `package.json` 中找到对应 script，并重跑该窄命令确认 exit 0。

### T3 好测试准则与来源对照表

Covers: requirements 目标 2。

- Verify: 用 FetchURL 逐个取全文：Bun《Writing tests》（https://bun.sh/docs/test/writing-tests）、Microsoft Learn 单元测试最佳实践（https://learn.microsoft.com/en-us/dotnet/core/testing/unit-testing-best-practices）、Fowler《The Practical Test Pyramid》（https://martinfowler.com/articles/practical-test-pyramid.html）、Google Testing Blog 的 “Choosing Values for Robust Tests”（https://testing.googleblog.com/2026/06/choosing-values-for-robust-tests.html ，正文取全才可引观点，取不到只列链接并注明）。
- Pass: 报告含对照表，每条准则标来源类型（大厂一手 / 官方文档 / 行业综合）与取证日期，至少覆盖：AAA 结构、单 Act、命名三要素、最小输入、错误条件必测、参数化（test.each）、金字塔配比与 E2E 最小集；每条准则的“本仓落地”列链接到 `CONVENTIONS.md`/`DEVELOP.md` 现行规则而非复述；表中无任何取证失败（404/403/仅摘要）的论断。
- Evidence: 四个 URL 的 FetchURL 成功摘录（标题或代表段落）记入 `progress.md`，失败的明确记录失败状态。
- Report: verifier 逐 URL 复取并核对报告引用与原文一致，标注类型无冒充。

### T4 两正一负定义、模板与可运行示例

Covers: requirements 目标 3。

- Verify: 按 requirements 的定义写模板（三段表 + 本仓约束）；同步示例改写自 `packages/core/test/tool/args.test.ts` 的 `parseToolCallArguments` 用例组、异步示例改写自 `tests/scenarios/conversation.test.ts` 与 `packages/testkit/README.md` 的 fake model 步（`model.script`/`httpError`/`streamError`），API 名逐一核对真实存在并给出文件出处；同步示例在 `.tmp/` 下临时文件实际运行 `bun test`，跑完删除该文件。
- Pass: 报告含定义、模板、两则示例、三条禁止写法；同步示例实跑 exit 0，输出（含 pass 数）记入 `progress.md`；反例节明确“错误信号 + 状态不变”双断言，与示例中负例的断言逐行对应；全文无同输入类冒充正例二的表述。
- Evidence: 临时测试文件路径、运行命令、通过输出三行；两则示例的出处文件与行号。
- Report: verifier 按出处重读两个源测试文件核对 API 与语义未被改写，并复跑示例（从报告片段重建临时文件）确认通过。

### T5 定稿与范围自检

Covers: 三项目标的完整性。

- Verify: 通读 `test-landscape.md` 对照本文件 T1–T4 的 Pass 逐项勾销；`git status --porcelain` 确认变更仅限 `specs/sentry-patriot-cable/`（方案 A），或方案 B 时另加 `CONVENTIONS.md` 与 `DEVELOP.md` 两处（diff 只落在 CONVENTIONS 的 Testing Rules 一节与 DEVELOP 的 Testing Instructions 一行指针内）。
- Pass: 四部分齐全（地图、命令矩阵、准则对照表、两正一负），文首注明计数基线日期与复算方法；无代码文件被修改；无占位符文字（TBD/TODO 式空节）。
- Evidence: `git status` 输出与最终文件行数记入 `progress.md`。
- Report: verifier 在 `verification.md` 给 T1–T5 逐项结论（通过/未通过+证据行号），并确认工作区无范围外变更。
