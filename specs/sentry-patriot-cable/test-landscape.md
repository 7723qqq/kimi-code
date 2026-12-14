# 本仓测试地图与写法指南：好测试 + 两正一负

基线日期：2026-12-10。计数为当天快照，复算口径见第 1 节各行命令；文件数会随提交变化，引用时以复算为准。

规则本体不在本文：怎么跑、超时、隔离、skip、`.resolves` 禁令等现行规则见根目录 `DEVELOP.md` → Testing Instructions 与 `CONVENTIONS.md` → Testing Rules，本文只引用与落地，不复述全文，避免第二份副本漂移。

## 1. 测试地图：有哪些测试、用什么跑

| 类别 | 位置（复算口径） | 数量（2026-12-10） | Runner 与入口 | 进默认 `bun run test` |
| --- | --- | --- | --- | --- |
| 单元/组件测试（主体） | `packages/*/test/**/*.test.ts` | 1567 | `bun:test`；各包 `test` script 多为委托 `scripts/run-package-tests.mjs`（pooled 并行、默认 30s 超时），少数直跑 `bun test`（`core`、`app-i18n`、`testkit`、`vite-preset`）或单进程逐文件（`pi-tui` `--isolate`、`node-sdk` `--per-file`） | 是 |
| CLI/TUI 应用测试 | `apps/kimi-code/test/**/*.test.ts` | 360 | 同上，包内 `bun ../../scripts/run-package-tests.mjs --root=test` | 是（`test/e2e/**` 除外，见 E2E 行） |
| VS Code 扩展测试 | `apps/vscode/test/**/*.test.ts` | 30（含 `*.integration.test.ts`） | `bun:test`，包 `test` script 委托同一 runner | 是 |
| Vue/web 分流套件 | `app-core`、`app-client`、`app-components`、`app-composer`、`app-ui`、`app-markdown` 的 `test/` | 计入上方 1567 | `scripts/run-split-suite.mjs`：包内列入 `kimi.vitestSuites` 或调用 `vi.resetModules()` 的文件走 Vitest，其余在 bun:test + 兼容 preload 下单文件单进程跑 | 是 |
| Desktop 套件 | `apps/desktop/tests/**/*.test.ts`（`main/`、`renderer/`、`web/`、`backend/` 子树） | 312 | `apps/desktop/scripts/test.mjs`：main/composable 走 Vitest（`bun --bun vitest run --configLoader native`）；web/renderer 按内容嗅探分流（`vi.hoisted`、`vi.resetModules`、fake timers、`vi.mock`+`importOriginal` 等走 Vitest，其余走 Bun leg，见 `test.mjs:44-58`）；backend 子树不按嗅探、按 import 名分流：`from 'bun:test'` 走 Bun leg，否则（import vitest 或两者皆不命名）走 Vitest leg（`test.mjs:60-70`） | 是 |
| KAP 场景测试 | `tests/scenarios/**/*.test.ts` | 12（含 `recordings/` 回放 golden） | bun:test + `@moonshot-ai/testkit` 的 fake model，驱动真实 KAP 服务端走 REST/WS；入口与写法见 `packages/testkit/README.md`（scenario test 一节）、`packages/testkit/AGENTS.md` | 否：scenarios 不在根 `workspaces`（`packages/*`、`apps/*`、`docs`，见根 `package.json:6-13`），`scripts/lib/test-projects.mjs:20` 只展开根 workspaces，故根 `bun run test` 不选它；`.github/workflows/` 无 scenarios job。需进包目录单独跑（`tests/scenarios/package.json` 的 `test` script 直跑 `bun test --timeout 1000`） |
| E2E | `apps/kimi-code/test/e2e/**`（7 个 `.ts`，含 real-pty、real-llm smoke、`*.e2e.test.ts`）；`packages/klient/test/e2e/**/*.test.ts`（8 个，计入 1567）；`apps/desktop/e2e/**/*.spec.ts`（62 个，另有 fixtures/helper 共 87 文件）；`apps/vscode/test/*.integration.test.ts`（计入 30） | 见左 | CLI E2E 需 `KIMI_E2E=1`；klient 用 memory transport + legacy harness；desktop 走 `bun e2e/run.mjs`（`apps/desktop/package.json` 的 `e2e` script）；kap-server 的 `**/*.e2e.test.ts` 被其 `bunfig.toml` 默认排除 | 部分被 heavy/忽略规则移出默认运行 |
| 契约/快照/夹具 | `packages/kap-server/test/apiSurface*` + `schema/` golden、`packages/core/test/llm/**/fixtures/**`、`packages/kosong/test/cache-field-parity.test.ts`、`specs/_fixtures/**`、`tests/scenarios/recordings/**` | 计入各包总数 | bun:test + testkit/contract（OpenAPI/AsyncAPI 字段摘要与 digest）；契约故意变更后按 golden 刷新流程重生成（kap-server `schema:refresh` 一类），不要手改 golden | 是 |
| Heavy 套件 | 各包 `bunfig.toml` 的 `test.pathIgnorePatterns`：`packages/agent-core-v2/bunfig.toml:3-21`（tower 四套件、gitService、operationLog 三套件、mcpCore 两套件及 `**/*.e2e.test.ts`、`test/e2e/**`）、`packages/minidb/bunfig.toml:2`（`test/e2e/**`、`test/cluster/**`、`test/bench-json.test.ts`）、`packages/kap-server/bunfig.toml:3`（`**/*.e2e.test.ts`） | 计入各包总数 | `bun run test:heavy`（`scripts/run-test-heavy.mjs`）；CI 的 `test-heavy` job 专门跑这些被默认运行排除、真实 git 子进程/真实 socket 密集的文件 | 否 |
| Bench（不是测试） | `packages/*/test/**/*.bench.ts`（8 个）+ `apps/kimi-code/test/**/*.bench.ts`（3 个：`tui-frame`、`render-memo`、`session-stats`） | 11 | `scripts/perf/run-benches.mjs` + `scripts/perf/bench-manifest.json`（W2–W6）；包内 `test:bench` script | 否，明确排除在 `bun run test` 外 |
| 仓库脚本测试 | `scripts/test/**/*.test.ts`（27 个）、`scripts/checks/*.test.mjs`（6 个）、`scripts/prompt-optimizer/test/**`、`tools/bun-migrate/test/**/*.mjs`（25 个） | 27 + 6 + 25 等 | 根 `bun run test:scripts` 跑 `scripts/test` 与 prompt-optimizer（离线）；`scripts/checks/*.test.mjs` 由 CI lint job 用 `bun test scripts/checks/*.test.mjs` 跑；bun-migrate 为其包内套件 | 是（经根 `test` 的 test:scripts 部分计入） |
| Rust 测试 | `apps/kimi-code/rust/` | — | `cargo test --manifest-path apps/kimi-code/rust/Cargo.toml`（CI `superagent-host` job，非 Bun） | 单独 job |
| Zig 结构检查（不是测试套件） | `tools/review/`（检查实现于 `src/checks/`，注册表 `src/checks.zig`；12 个源文件含 13 项检查，`node_semantics.zig` 承载 bun-native/node-launch/bun-gap 三项） | 13 类检查（`zig-out/bin/review --list` 实测输出 13 行，含 text-as-protocol） | `zig build test` 跑其自身单测；检查本体是 CI `review` job 的结构门禁，回答“文档声称的门禁是否真的接线、workspace 测试是否有人跑”这类测试答不了的问题 | 单独 job |

子树计数注意：klient e2e、vscode integration、契约夹具都已计入所在包行，不要相加重复计数。

与测试相邻但不属于测试套件的门禁（`bun run check:lint` 链、`scripts/checks/*` 的 lint-staged 规则、`tools/review` 各 check、覆盖率 `--coverage` 的 lcov 报告）不在上表展开，权威说明在 `DEVELOP.md`（Quality Tooling / Structural review 两节）。

复算方法（任选其一，口径须写清）：Glob 工具看总数行，如 `packages/*/test/**/*.test.ts`；或 `rg --files -g '*.test.ts' packages apps scripts tests | Measure-Object` 一类按目录复算。注意 Glob 默认截断显示前 100 条，总数看头部 `of N`。

## 2. 怎么跑：从窄到宽的命令矩阵

现行规则（范围阶梯、禁止为变绿而加超时/重试）见 `CONVENTIONS.md` → Testing Rules。矩阵只列命令与范围，命令均与真实 script 逐字核对（根与各包 `package.json`）：

| 范围 | 命令 | 说明 |
| --- | --- | --- |
| 单个文件（最窄，自查） | `(cd packages/<pkg> && bun test --isolate <test-file…>)` | 包目录内跑，`bunfig.toml` 的 preload 生效 |
| 单条用例 | `(cd packages/<pkg> && bun test --test-name-pattern <regex>)` | 按名过滤 |
| 单个包全套 | `(cd packages/<pkg> && bun run test)` 或根下 `bun run test --package=<name>` | 走该包自己的 `test` script，与 CI 同路径 |
| 仓库脚本测试 | `bun run test:scripts` | `scripts/test` + prompt-optimizer 离线套件 |
| 全部 workspace + 脚本套件（CI 范围） | `bun run test` | `scripts/run-tests.mjs` 逐包执行，带单实例锁与 CPU 上限；`--shard=N/5` 为 CI 分片转发 |
| Heavy/E2E 集 | `bun run test:heavy`；或根 `bun run test --include-heavy` | 覆盖各包 `pathIgnorePatterns` 的真实 I/O 套件 |
| 覆盖率 | `bun run test:coverage`（逐包 lcov） | 产物按包生成，不设仓级覆盖率门槛数字 |
| Bench | `bun scripts/perf/run-benches.mjs --manifest scripts/perf/bench-manifest.json --out <result.json>`；单 workload 加 `--only W3` | 不在测试命令内，见第 1 节 Bench 行 |

runner 机制要点（细节见 `DEVELOP.md` → Testing Instructions）：默认 pooled 并行为每文件新全局/模块注册表（`--parallel` 隐含 `--isolate`）；`--timeout` 是唯一能约束 hook 的旋钮（wrapper 默认 30s，少数包 `--test-timeout` 调低）；同一时刻只允许一个套件实例（`.tmp/test-suite.lock`）。CI job 对应：`test`（5 分片）、`test-heavy`、`lint`（含 `bun test scripts/checks/*.test.mjs`）、`review`（Zig）、`typecheck`、`superagent-host`（Rust）；`test-windows` 当前 `if: false` 停放，不在合并门内。

本节实测（2026-12-10）：`(cd packages/core && bun test --isolate test/tool/args.test.ts)` → 14 pass / 0 fail，41 个 expect，exit 0。

## 3. 好测试应该怎么写：准则与来源对照

取证日期均为 2026-12-10（FetchURL 直取；本会话 WebSearch 返回 403，不可用，未用搜索摘要充数）。来源类型：`大厂一手` = 公司官方文档/博客，`官方文档` = 工具官方文档，`行业综合` = 框架性文章须标注而非冒充大厂。

| 准则 | 来源（类型） | 对本仓的落地 |
| --- | --- | --- |
| AAA：Arrange 准备最小输入、Act 一个动作、Assert 可观察结果，三段分开写 | Microsoft Learn《Best practices for writing unit tests》（大厂一手，learn.microsoft.com/dotnet/core/testing/unit-testing-best-practices） | 本仓 bun:test 无强制分段注释，靠用例名与变量命名体现三段；Act 只留一个被测调用，多 Act 就拆用例或参数化 |
| 一个用例一个 Act；多场景用参数化（`[Theory]`/`InlineData`）而不是一例塞多次 Act | 同上 | bun:test 对应 `test.each`/`describe.each`（Bun 官方文档有 parametrized tests 一节）；正二为同结构变体时用 `each`，不要复制整条用例 |
| 用例名三要素：被测对象_当什么场景_应得什么行为；名称可读性优先，失败时看名字就知道哪条行为坏了 | 同上；Bun 官方《Writing tests》之 "Use Descriptive Test Names" 与 "Test Error Conditions"、"Use Setup and Teardown"（官方文档，bun.sh/docs/test/writing-tests） | 本仓惯用 `it('does X when Y')` 句式（两正一负示例见第 4 节）；名中写清输入类的来源比缩写重要 |
| 输入取最小集，只喂验证当前行为所需的信息；断言行为而非实现细节，减少对未来重构的脆弱性 | Microsoft 同上（"Write minimally passing tests"） | 优先断言返回值、状态、事件等可观察面；内部调用次数类断言只在契约本身（协议适配、去重）时写 |
| 单元测试不引入基础设施依赖（真实网络/磁盘/子进程归集成与 heavy 集） | Microsoft 同上（unit 不依赖 infra，单独测试工程） | 本仓对应 bunfig `pathIgnorePatterns` 的 heavy 分流与 testkit 的 fake model：纯逻辑进默认套件，真实 git/子进程进 heavy；需要“像网络一样响应”的行为用 `@moonshot-ai/testkit/model` 的脚本步，而不是真发请求 |
| 必测错误条件；setup/teardown 成对（临时 home、mock 恢复、进程关闭都在 fixture 里收尾） | Bun 官方《Writing tests》Best Practices（官方文档） | 本仓另有强规则：不对未结算 promise 手挂 `.resolves`/`.rejects` 而要先 `await`（急切结算会死锁），`mock.module` 靠 pooled 隔离防泄漏——规则本体见 `CONVENTIONS.md` → Testing Rules 对应条，此处不复述 |
| 金字塔：底层大量小而快单元测试，向上递减；E2E 只留最高价值用户旅程的最小集，因为 E2E 易 flaky、慢、维护贵；下层测过的边界不要到上层重复测 | Martin Fowler《The Practical Test Pyramid》（行业综合，martinfowler.com/articles/practical-test-pyramid.html；原文援引 Mike Cohn 金字塔，配比无统一数字，勿编 7:2:1 之类） | 本仓形态天然符合：1567+360 个包级用例 vs scenario 12 与 desktop e2e 62 个 spec；新增 E2E 前先问这条旅程是否已在下层覆盖、是否属于“少数核心旅程” |
| 未引述准则（仅列链接）：该文正文在取证时未取全，不据其推导任何准则 | Google Testing Blog《Choosing Values for Robust Tests》（大厂一手博客，testing.googleblog.com/2026/06/choosing-values-for-robust-tests.html，2026-06-04，TotT 系列）——取证仅得标题/日期，正文未取全 | 无落地映射；第 4 节正二的选值依据来自本文定义与 Bun/Microsoft 来源，不引此文 |

未引用的线索（如实记录，防止后续当证据）：Google《Software Engineering at Google》测试章的 abseil.io 链接在取证时返回 404，未核实可达 URL 前不引用；Meta 等其他大厂在本次取证中未取得一手页面（搜索通道 403），不写其论断。

## 4. 两正一负：定义、模板与示例

### 4.1 定义

“两正一负”在本仓此前无定义（全仓检索 `两正一负|正例|反例` 零命中，2026-12-10），本文给出工作定义，作为每条新行为的最小用例组：

- **正例一（典型）**：最常见的成功输入走通，断言可观察行为。
- **正例二（变体）**：换一个输入类（equivalence class）仍成功——边界值、空集合、缺省参数、次级分支。与正例一输入类相同只多加断言的，不算正例二（那是同一条用例在自说自话）。
- **反例（失败路径）**：非法输入或错误通道触发失败，断言“错误信号 + 状态不变”双面：信号是错误码/错误类型/事件名或可辨识的错误信息片段，状态不变是关键可观察量（落盘内容、已存条目、已发事件数、返回值里的部分数据）与失败前一致或为空。

三条是下限不是上限：每多一个分支或错误通道（同步抛错、异步 reject、流式 error 事件、取消），各加一条；风险面决定数量，2 正 1 负只是保底。

### 4.2 模板

```ts
import { describe, expect, it } from 'bun:test';

describe('<被测对象> — 两正一负示例', () => {
  it('正一: <典型输入> 时 <期望行为>', () => {
    // Arrange: 最小输入
    // Act: 一个被测调用
    expect(<行为>).toEqual(<期望>);
  });

  it('正二: <另一输入类，如边界/空值/次级分支> 时 <期望行为>', () => {
    // 与正一不同输入类；同结构多取值时改用 test.each，不要复制用例
    expect(<行为>).toEqual(<期望>);
  });

  it('反一: <非法输入或错误通道> 时 <错误信号> 且 <状态不变>', () => {
    const before = <失败前的关键状态>;
    // Act: 触发失败（必要时 await，见下方本仓约束）
    expect(<错误信号>).to<...>(...);
    expect(<失败后状态>).toEqual(before); // 或 toEqual({}) / toHaveLength(0)
  });
});
```

本仓特约（规则本体链接引用，不复述）：异步先 `await` 再断言、不用未结算 promise 的 `.resolves/.rejects`；超时是挂起信号不准靠加时长/retry 变绿；skip 必须带能力探测条件并打印原因；错误断言优先错误码与事件契约而非本地化文案。见 `CONVENTIONS.md` → Testing Rules、`DEVELOP.md` → Testing Instructions → Platform gates。

### 4.3 示例一：纯同步（已实跑）

改写自 `packages/core/test/tool/args.test.ts:22-41` 的 `parseToolCallArguments` 用例组（合法 JSON / 空参归一 / 畸形 JSON 不抛错）。以下片段即是本次实跑的文件内容（临时放在 `packages/core/test/tool/__landscape_example.test.ts`，跑完已删）：

```ts
import { describe, expect, it } from 'bun:test';
import { parseToolCallArguments } from '#/tool/args';

describe('parseToolCallArguments — 两正一负示例', () => {
  it('正一: parses a valid JSON object argument string', () => {
    const parsed = parseToolCallArguments('{"path":"src/a.ts","line_offset":1}');
    expect(parsed).toEqual({ data: { path: 'src/a.ts', line_offset: 1 }, parseFailed: false });
  });

  it('正二: treats missing, undefined and empty raw arguments as an empty object', () => {
    for (const raw of [null, undefined, ''] as const) {
      expect(parseToolCallArguments(raw)).toEqual({ data: {}, parseFailed: false });
    }
  });

  it('反一: reports malformed JSON without throwing and without partial data', () => {
    const parsed = parseToolCallArguments('{"value":1,}');
    expect(parsed.parseFailed).toBe(true);
    expect(parsed.data).toEqual({});
    expect(parsed.error).toBeTypeOf('string');
  });
});
```

实跑记录（2026-12-10）：`(cd packages/core && bun test --isolate test/tool/__landscape_example.test.ts)` → 3 pass / 0 fail，7 个 expect，exit 0（输出见 progress.md）。要点：正二是空参等价类（null/undefined/空串归一），不是把正一换个字段名重测一遍；反一同时断言失败信号（`parseFailed`、error 类型）与状态不变（`data` 为空、未抛错）。

### 4.4 示例二：异步场景（骨架，出处见行内注）

改写自 `tests/scenarios/conversation.test.ts:63-90` 与 `packages/testkit/README.md` 的 fake model 步表（`bash`/`say`/`httpError`/`streamError`）。这是骨架演示结构，完整可跑版本以源文件为准；要点在三条的分工与 fake model 的 `verify()` 严格性（未编排请求、未用掉的步都会失败，见 testkit README "Strict by default"）：

```ts
import { expect } from 'bun:test';
import { bash, say } from '@moonshot-ai/testkit/model';
import { scenarioTest } from './support/scenario';

const test = scenarioTest();

test('正一: runs a tool call and sends its result back to the model', async ({ kap, model }) => {
  model.script(bash('echo testkit-ok'), say('done'));
  const session = await kap.createSession();
  await kap.prompt(session.id, 'run it');
  await kap.waitIdle(session.id);
  const followUp = model.request(1);
  expect(followUp.view.messages.find((m) => m.role === 'tool')).toMatchObject({
    callId: model.callId(0, 0),
    text: expect.stringContaining('testkit-ok'),
  });
});

test('正二: waits for approval in manual mode and runs the tool once approved', async ({ kap, model }) => {
  // 变体是权限模式（manual 审批流），不是换个回显文本；逐字源自 conversation.test.ts:85-100
  model.script(bash('printf approved-run'), say('done'));
  const session = await kap.createSession();
  await kap.prompt(session.id, 'run it', { permissionMode: 'manual' });
  const interaction = await kap.waitForInteraction(session.id);
  expect(interaction).toMatchObject({ kind: 'approval', tool_call_id: model.callId(0, 0), request: { tool_name: 'Bash' } });
  expect(model.requests()).toHaveLength(1);
  await kap.answer(session.id, interaction.interaction_id, { kind: 'approval', decision: 'approved' });
  await kap.waitIdle(session.id);
  expect(model.request(1).view.messages.at(-1)).toMatchObject({
    role: 'tool',
    text: expect.stringContaining('approved-run'),
  });
});

test('反一: tells the model when the user rejects a tool call, and the tool never runs', async ({ kap, model }) => {
  // 源用例 conversation.test.ts:102-120：拒绝信号（feedback 回传）+ 状态不变（命令输出从未产生）
  model.script(bash('printf never'), say('understood'));
  const session = await kap.createSession();
  await kap.prompt(session.id, 'run it', { permissionMode: 'manual' });
  const answered: string[] = [];
  await kap.waitIdle(session.id, {
    onInteraction: async (interaction) => {
      answered.push(interaction.kind);
      await kap.answer(session.id, interaction.interaction_id, { kind: 'approval', decision: 'rejected', feedback: 'not now' });
    },
  });
  expect(answered).toEqual(['approval']);
  const result = model.request(1).view.messages.at(-1);
  expect(result?.role).toBe('tool');
  expect(result?.text).not.toContain('never');
  expect(result?.text).toContain('not now');
});
```

imports 相应为 `bash, say`（`httpError` 等错误步在 testkit README 的步表中，用于 provider 错误通道用例，写法同理以源套件为准）。`model.verify()` 由 `scenarioTest` fixture 在每条后自动执行（见 testkit README），未用完的脚本步会让用例失败——这等于免费的反向断言。

### 4.5 禁止写法（各一条，原因见第 3 节来源）

1. **一例多 Act**：组内先断言 A 再 Act B，失败时分不清坏在哪、后面的断言还可能根本没跑（Microsoft：单 Act + 参数化）。
2. **假正二**：与正一同输入类、同路径，只换取值或把断言拆重。它防不住任何正一防不住的回归；真变体必须是不同等价类/分支（空、边界、次级模式、另一协议）。
3. **未结算 promise 挂 `.resolves`/`.rejects`**：Bun 急切结算会把测试挂死且连超时一起吞掉（`CONVENTIONS.md` Testing Rules 首条，含 bun issue 出处）；先 `await promise` 再对值断言。另一个同类错误是只测 mock 被调用、不测可观察行为——那测的是替身不是被测对象。

## 5. 缺口观察（不在本报告修复范围）

- `test-windows` job 在 `ci.yml` 中 `if: false` 停放（`DEVELOP.md` CI pipeline 一节自述），Windows 全量套件近期没有常规 CI 覆盖，靠 test-code-runtime-windows 一项局部兜底。
- 大厂来源覆盖面：本次取到 Microsoft（大厂一手）、Bun 官方、Fowler（标注为行业综合）；Google 仅有博客链接级证据，Meta 等未取到一手页。补齐大厂对照需要可用的联网搜索或已知直达 URL，不在本报告结论内。
- 本文中两正一负为新口径（仓内零命中先例），若后续要把下限提升为门禁，需要另行在 `CONVENTIONS.md` Testing Rules 立规则并配检查，不属本文范围。
