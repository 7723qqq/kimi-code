# 设计：报告结构、测试分类法与两正一负模板

## 方案

### 方案 A（推荐）：只产出报告 `test-landscape.md`

实现阶段在 spec 目录写一份报告，含四部分：测试地图、runner 与运行命令矩阵、好测试准则（来源对照表）、两正一负定义与模板（含可运行示例）。优点：不动权威规则文件，结论可核查、可引用；后续若用户认可，再单独把准则沉淀进 `CONVENTIONS.md`。

### 方案 B：报告 + 回写权威文档

在方案 A 之上，把“两正一负”模板折叠进 `CONVENTIONS.md` → Testing Rules，并在 `DEVELOP.md` → Testing Instructions 加一行指针。优点：规则只有一个 owner，长期不漂移。代价：改动权威文档需额外核对该文件现行表述，审查面变大；且与“one owner per fact”一致的做法本就是改 owner 文件而非新造文档，故此方案只在用户批准时作为显式选项。

被否决：直接只改 `CONVENTIONS.md` 不写报告——用户问的是“梳理项目各种测试”，测试地图本身是交付物，折叠进规则文件会丢失盘点信息。

## 测试分类法（报告第一部分，调查已核实的骨架，实现阶段复算计数）

| 类别 | 位置 | Runner | 备注 |
| --- | --- | --- | --- |
| 单元/组件测试（主体） | `packages/*/test/**`、`apps/kimi-code/test/**`、与源码共置的 `*.test.ts` | `bun:test`，经 `scripts/run-package-tests.mjs` pooled 并行、默认 30s 超时 | 2026-12-10 计数：`packages/*/test/**/*.test.ts` = 1567 |
| Vue/web 分流套件 | `app-core/app-client/app-components/app-composer/app-ui/app-markdown` | `scripts/run-split-suite.mjs`：`kimi.vitestSuites` 与调用 `vi.resetModules()` 的文件走 Vitest，其余 bun:test + 兼容 preload、单文件单进程 | 见 `DEVELOP.md` Testing Instructions |
| Desktop 套件 | `apps/desktop/tests/{main,renderer,web,backend}/**`（312 个 `*.test.ts`） | `apps/desktop/scripts/test.mjs`：main/composable 走 Vitest（`bun --bun vitest run --configLoader native`），web/renderer/backend 按内容嗅探（`vi.hoisted` / fake timers / `importOriginal` 等）分流到 Bun 或 Vitest | 同上 |
| KAP 场景测试 | `tests/scenarios/**` | bun:test + `@moonshot-ai/testkit` fake model，驱动真实 KAP 服务端（REST/WS） | 入口见 `packages/testkit/README.md` “A scenario test”；含 `recordings/` 回放 golden |
| E2E | `apps/kimi-code/test/e2e/**`（`KIMI_E2E=1` 门控，含 real-pty、real-llm smoke）、`packages/klient/test/e2e/**`、`apps/desktop/e2e/**`（Playwright，实现阶段核对）、`apps/vscode/test/*.integration.test.ts` | 各自 harness | 不进默认 `bun run test` 的对应部分 |
| 契约/快照/夹具 | `packages/kap-server/test/apiSurface*` + `schema/` golden、`packages/core/test/llm/**/fixtures/**`、`packages/kosong/test/cache-field-parity.test.ts`、`specs/_fixtures/**` | bun:test + testkit/contract 摘要与 digest | 契约变更需按 golden 流程刷新，报告中写清命令出处 |
| Heavy 套件 | `bunfig.toml` `pathIgnorePatterns` 排除的真实 I/O 套件：agent-core-v2 tower/git/mcpCore、minidb cluster/e2e 等 | `bun run test:heavy`（CI `test-heavy` job） | 名单以各包 `bunfig.toml` 为准，报告逐包列或给定位方法 |
| Bench（非测试） | `*.bench.ts`（已见 8 个，分布于 agent-core-v2、kap-server、apps/kimi-code render-memo 等） | `scripts/perf/run-benches.mjs` manifest（W2–W6） | 明确标注“不是测试、默认不跑”，防误分类 |
| 仓库脚本测试 | `scripts/test/**`（27 个）、`scripts/checks/*.test.mjs`（CI lint job 跑）、`scripts/prompt-optimizer/test/**`（离线）、`tools/bun-migrate/test/**` | bun:test / node:test 视文件而定，实现阶段逐个核对 | `bun run test:scripts` 入口 |
| Rust 测试 | `apps/kimi-code/rust/` | `cargo test`（CI `superagent-host` job，不是 Bun） | 唯一非 TS 套件 |
| Zig 结构检查（非测试） | `tools/review/` | `zig build test` 跑其单测；结构检查本身是 CI `review` job 的门禁 | 报告中单列一节：与测试的区别、入口命令，避免误报为测试套件 |

另有非套件质量门（`bun run check:lint` 链、tools/review 各 check）不算测试，只给指针链接到 `DEVELOP.md` 对应节，不展开。

## 好测试准则（报告第三部分：来源对照表）

每条准则一行：`准则 | 来源（URL+取证日期） | 对本仓的落地形态`。已核实可取的来源：

1. Bun 官方《Writing tests》（bun.sh/docs/test/writing-tests）：描述性命名、相应 matcher、测错误条件、setup/teardown、`test.each` 参数化、带条件的 `skipIf`。
2. Microsoft Learn《Best practices for writing unit tests》：AAA（Arrange-Act-Assert）、一个测试一个 Act、命名三段式（被测对象_场景_期望）、最小输入、单元测试不依赖基础设施。
3. Martin Fowler《The Practical Test Pyramid》（行业综合、非大厂一手，明确标注）：底层单元层厚、E2E 只覆盖最高价值用户旅程、E2E 易 flaky 且维护成本高。
4. Google Testing Blog（testing.googleblog.com）：作为大厂测试博客的一手来源；“Choosing Values for Robust Tests”（2026-06-04）正文须在实现阶段取全才可引用其观点，取不到则只列链接并注明未取正文。

落地形态必须映射到本仓已立规矩并以链接引用（不复述全文）：`.resolves/.rejects` 急切结算禁令、超时不当挂起掩盖、skip 必须带探测条件与原因、scoped run 先窄后宽，均见 `CONVENTIONS.md` → Testing Rules 与 `DEVELOP.md` → Testing Instructions。

每条外部论断须标注来源类型：`大厂一手`（Google/Microsoft 官方文档与博客）、`官方文档`（Bun）、`行业综合`（Fowler）。取不到的大厂页面（如 Meta）不写，不用搜索摘要冒充。

## 两正一负模板（报告第四部分）

定义见 `requirements.md`。模板固定三段式（每条用例独立 `it`，单 Act）：

- 正例一（典型）：Arrange 最小输入 → Act 一个动作 → Assert 可观察行为（返回值/状态/事件）。
- 正例二（变体）：换输入类——边界值、空值、次级分支；输入类与正例一相同则用 `test.each` 参数化合并并注明等价类，而不是复制一条假正例。
- 反例（失败）：触发非法输入或错误通道 → Assert 错误信号（错误码/错误类型/事件名或消息片段）且关键状态不变（计数、落盘内容、已发事件数与 Act 前一致）。

本仓特有约束（全部以链接引用现行规则）：异步断言先 `await` 再 assert，不对未结算 promise 用 `.resolves/.rejects`；命名写清“当 X 时应 Y”；skip 必须以能力探测（`skipIf`）给出条件与运行时打印原因；失败路径优先断言本仓的错误码/事件契约而非本地化文案（i18n 规则见 `CONVENTIONS.md`）。

示例二则，均从本仓真实测试提炼并注明出处行号，不新造 API：

1. 纯同步：以 `packages/core/test/tool/args.test.ts` 的 `parseToolCallArguments` 三条为骨架（合法 JSON / 空参归一 / 畸形 JSON 不抛错而置 `parseFailed`），改写成自洽可独立运行的 bun:test 片段。
2. 异步场景：以 `tests/scenarios/conversation.test.ts` + testkit fake model 为骨架（`model.script(bash(...), say(...))` 驱动工具调用回传为正例一、manual 审批流为正例二变体、`httpError`/`streamError` 步为反例），注明 `model.verify()` 的严格校验来自 `packages/testkit/README.md`。

反例节里再给三条明确禁止写法，各配一行原因：同一用例塞多个 Act；正例二与正例一同输入类重复；对未结算 promise 挂 `.resolves`（死锁机制见 `CONVENTIONS.md` 引用的 bun issue）。

## 验证方式

- 计数：报告给每类计数附复算命令（Glob/Grep 口径写清），验收时抽查 2–3 类复算一致。
- 示例：纯同步示例片段在实现阶段实际以 `bun test` 跑通（临时文件放 `.tmp/`，跑完删除），把命令与通过输出记入 `progress.md`。
- 来源：每个 URL 附实现阶段的取证状态（FetchURL 成功日期）；403/404 的来源不引用。
- 全程只应新增 `specs/sentry-patriot-cable/test-landscape.md` 一个文件（方案 A）；`git status` 为验收手段之一。
