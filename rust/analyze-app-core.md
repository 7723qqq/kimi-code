# Rust migration plan: app-core (TypeScript/JavaScript)

> Generated 2026-12-10 against an older tree; file/line counts below are
> stale. Treat as historical analysis, not current state.

1 package, 158 source files (21755 lines), 110 test files, 0 UI files, grouped into 12 units.

| Ready | Caution | Blocked | Keep in source language |
| ---: | ---: | ---: | ---: |
| 5 | 5 | 0 | 2 |

## Start here

Best first ports: safe to port (readiness) and worth porting (loops and string work, tests, size).

| # | Unit | Lines | Priority | Readiness | Tests | Bridge | Main risks |
| ---: | --- | ---: | ---: | ---: | ---: | --- | --- |
| 1 | `src/browserReference.ts` | 139 | 69 | 88 | 1 | wasm-bindgen | Date parsing (2); Regex features the `regex` crate lacks (1); Insertion-ordered maps and object keys (5) |
| 2 | `src/conversation/` | 421 | 64 | 75 | 4 | wasm-bindgen | String offsets and slicing (5); Insertion-ordered maps and object keys (3); Callback-shaped APIs (2) |
| 3 | `src/lib/transcriptScroll/` | 1187 | 43 | 40 | 6 | wasm-bindgen | String offsets and slicing (4); Callback-shaped APIs (42); Insertion-ordered maps and object keys (9) |
| 4 | `src/client/` | 2419 | 24 | 0 | 13 | wasm-bindgen | String offsets and slicing (47); Regex features the `regex` crate lacks (16); Intl and locale-aware strings (3) |
| 5 | `src/lib/` | 7605 | 23 | 0 | 67 | wasm-bindgen | String offsets and slicing (165); Regex features the `regex` crate lacks (48); Date parsing (28) |
| 6 | `src/api/` | 2753 | 22 | 0 | 18 | wasm-bindgen | Callback-shaped APIs (237); Async and promises (44); Insertion-ordered maps and object keys (16) |
| 7 | `src/api/daemon/` | 6492 | 21 | 0 | 17 | wasm-bindgen | String offsets and slicing (9); Regex features the `regex` crate lacks (3); Async and promises (345) |

### `src/browserReference.ts`

139 lines in 1 file, wave 0, priority 69, readiness 88, bridge **wasm-bindgen**.

- Leaf: imports no other unit.
- 1 test file imports it directly.
- Portable code: wasm-bindgen keeps it running in browsers and Node. It needs the wasm32-unknown-unknown target and wasm-bindgen; `bridge --kind napi` runs with what Node already has.
- Date parsing x2: `src/browserReference.ts:116`, `src/browserReference.ts:117`
- Regex features the `regex` crate lacks x1: `src/browserReference.ts:116`
- Insertion-ordered maps and object keys x5: `src/browserReference.ts:91`, `src/browserReference.ts:92`, `src/browserReference.ts:95`
- URL and encoding APIs x1: `src/browserReference.ts:120`
- Exceptions x1: `src/browserReference.ts:119`

### `src/conversation/`

421 lines in 3 files, wave 0, priority 64, readiness 75, bridge **wasm-bindgen**.

- Leaf: imports no other unit.
- 4 test files import it directly.
- Portable code: wasm-bindgen keeps it running in browsers and Node. It needs the wasm32-unknown-unknown target and wasm-bindgen; `bridge --kind napi` runs with what Node already has.
- String offsets and slicing x5: `src/conversation/reducer.ts:54`, `src/conversation/reducer.ts:107`, `src/conversation/reducer.ts:156`
- Insertion-ordered maps and object keys x3: `src/conversation/reducer.ts:43`, `src/conversation/reducer.ts:61`, `src/conversation/types.ts:294`
- Callback-shaped APIs x2: `src/conversation/reducer.ts:114`, `src/conversation/reducer.ts:130`

### `src/lib/transcriptScroll/`

1187 lines in 6 files, wave 1, priority 43, readiness 40, bridge **wasm-bindgen**.

- Import cycle with src/client/, src/lib/, src/contracts.ts, src/api/daemon/, src/api/: port them together.
- Imports `src/lib/`: port it first, or port them together.
- 6 test files import it directly.
- Portable code: wasm-bindgen keeps it running in browsers and Node. It needs the wasm32-unknown-unknown target and wasm-bindgen; `bridge --kind napi` runs with what Node already has.
- Status caution: listed under start here only because fewer than three units are ready. Read its risks before you pick it.
- String offsets and slicing x4: `src/lib/transcriptScroll/heights.ts:6`, `src/lib/transcriptScroll/scrollController.ts:149`, `src/lib/transcriptScroll/scrollController.ts:329`
- Callback-shaped APIs x42: `src/lib/transcriptScroll/anchor.ts:19`, `src/lib/transcriptScroll/anchor.ts:20`, `src/lib/transcriptScroll/anchor.ts:21`
- Insertion-ordered maps and object keys x9: `src/lib/transcriptScroll/layoutModel.ts:51`, `src/lib/transcriptScroll/layoutModel.ts:102`, `src/lib/transcriptScroll/layoutModel.ts:104`
- Async and promises x3: `src/lib/transcriptScroll/scrollController.ts:640`, `src/lib/transcriptScroll/scrollController.ts:645`, `src/lib/transcriptScroll/scrollController.ts:655`
- Dynamic typing x1: `src/lib/transcriptScroll/scrollController.ts:172`
- Number semantics x7: `src/lib/transcriptScroll/heights.ts:9`, `src/lib/transcriptScroll/heights.ts:25`, `src/lib/transcriptScroll/heights.ts:30`
- Clock and random numbers x1: `src/lib/transcriptScroll/scrollController.ts:169`

### `src/client/`

2419 lines in 20 files, wave 1, priority 24, readiness 0, bridge **wasm-bindgen**.

- formatProviderErrorMessage: `message` is decoded inside (JSON.parse(message.trim()), src/client/noticeFormat.ts:19): generated strings may miss cases that depend on the decoded content. Record real payloads with `--inputs`.
- Import cycle with src/lib/, src/lib/transcriptScroll/, src/contracts.ts, src/api/daemon/, src/api/: port them together.
- Imports `src/api/`, `src/api/daemon/`, `src/conversation/`, `src/lib/`: port them first, or port them together.
- 13 test files import it directly.
- Portable code: wasm-bindgen keeps it running in browsers and Node. It needs the wasm32-unknown-unknown target and wasm-bindgen; `bridge --kind napi` runs with what Node already has.
- Status caution: listed under start here only because fewer than three units are ready. Read its risks before you pick it.
- String offsets and slicing x47: `src/client/diffFullTexts.ts:26`, `src/client/diffLines.ts:17`, `src/client/diffLines.ts:50`
- Regex features the `regex` crate lacks x16: `src/client/diffFullTexts.ts:14`, `src/client/parseDiff.ts:40`, `src/client/taskNotification.ts:25`
- Intl and locale-aware strings x3: `src/client/swarmGroups.ts:69`, `src/client/swarmGroups.ts:79`, `src/client/swarmGroups.ts:118`
- Date parsing x3: `src/client/conversationToTurns.ts:452`, `src/client/conversationToTurns.ts:458`, `src/client/noticeFormat.ts:40`
- Insertion-ordered maps and object keys x18: `src/client/applyRecordDiff.ts:3`, `src/client/applyRecordDiff.ts:8`, `src/client/conversationToTurns.ts:78`
- Callback-shaped APIs x12: `src/client/collectTurnImages.ts:27`, `src/client/conversationToTurns.ts:41`, `src/client/conversationToTurns.ts:42`
- Async and promises x2: `src/client/diffFullTexts.ts:50`, `src/client/diffFullTexts.ts:58`
- Dynamic typing x1: `src/client/applyRecordDiff.ts:9`
- URL and encoding APIs x1: `src/client/mcpAuthCard.ts:10`
- JSON round-trips x10: `src/client/conversationToTurns.ts:598`, `src/client/conversationToTurns.ts:647`, `src/client/noticeFormat.ts:11`
- Exceptions x5: `src/client/noticeFormat.ts:10`, `src/client/noticeFormat.ts:18`, `src/client/toolCalls.ts:45`
- Number semantics x4: `src/client/noticeFormat.ts:45`, `src/client/parseDiff.ts:42`, `src/client/parseDiff.ts:43`
- Clock and random numbers x1: `src/client/conversationToTurns.ts:92`

### `src/lib/`

7605 lines in 99 files, wave 1, priority 23, readiness 0, bridge **wasm-bindgen**.

- 4 npm dependencies not in the crate table: check them by hand.
- fileUrlPath: `url` is decoded inside (decodeURIComponent(parsed.pathname), src/lib/fileUrlPath.ts:5): generated strings may miss cases that depend on the decoded content. Record real payloads with `--inputs`.
- parseNotifyUserArgs: `arg` is decoded inside (JSON.parse(arg), src/lib/notifyUser.ts:19): generated strings may miss cases that depend on the decoded content. Record real payloads with `--inputs`.
- parseModelsResponseBody: `body` is decoded inside (JSON.parse(body), src/lib/providerModelsFetch.ts:123): generated strings may miss cases that depend on the decoded content. Record real payloads with `--inputs`.
- isRcLocation: `loc` is decoded inside (new URLSearchParams(loc.search), src/lib/rcDevices.ts:7): generated strings may miss cases that depend on the decoded content. Record real payloads with `--inputs`.
- withRcQuery: `search` is decoded inside (new URLSearchParams(search), src/lib/rcDevices.ts:35): generated strings may miss cases that depend on the decoded content. Record real payloads with `--inputs`.
- safeGetJson: `key` is decoded inside (JSON.parse(raw), src/lib/storage.ts:106): generated strings may miss cases that depend on the decoded content. Record real payloads with `--inputs`.
- loadUnread: `key` is decoded inside (JSON.parse(raw), src/lib/storage.ts:248): generated strings may miss cases that depend on the decoded content. Record real payloads with `--inputs`.
- parseBrowserTabTitleSegments: `raw` is decoded inside (JSON.parse(raw), src/lib/storage.ts:389): generated strings may miss cases that depend on the decoded content. Record real payloads with `--inputs`.
- Import cycle with src/client/, src/lib/transcriptScroll/, src/contracts.ts, src/api/daemon/, src/api/: port them together.
- Imports `src/api/`, `src/client/`, `src/contracts.ts`, `src/conversation/`, `src/lib/transcriptScroll/`: port them first, or port them together.
- 67 test files import it directly.
- Portable code: wasm-bindgen keeps it running in browsers and Node. It needs the wasm32-unknown-unknown target and wasm-bindgen; `bridge --kind napi` runs with what Node already has.
- Status caution: listed under start here only because fewer than three units are ready. Read its risks before you pick it.
- String offsets and slicing x165: `src/lib/activitySummary.ts:165`, `src/lib/codeLanguage.ts:79`, `src/lib/codeLanguage.ts:81`
- Regex features the `regex` crate lacks x48: `src/lib/cronSchedule.ts:3`, `src/lib/cronSchedule.ts:4`, `src/lib/cronSchedule.ts:21`
- Date parsing x28: `src/lib/formatMessageTime.ts:3`, `src/lib/formatMessageTime.ts:8`, `src/lib/formatMessageTime.ts:10`
- Intl and locale-aware strings x6: `src/lib/defaultTools.ts:20`, `src/lib/formatZonedDateTime.ts:9`, `src/lib/formatZonedDateTime.ts:12`
- Regexes built at runtime x4: `src/lib/parseWaitForResult.ts:26`, `src/lib/parseWaitForResult.ts:40`, `src/lib/searchHighlight.ts:47`
- Insertion-ordered maps and object keys x85: `src/lib/activitySummary.ts:53`, `src/lib/activitySummary.ts:72`, `src/lib/defaultTools.ts:20`
- Callback-shaped APIs x69: `src/lib/activitySummary.ts:46`, `src/lib/activitySummary.ts:47`, `src/lib/activitySummary.ts:48`
- Async and promises x36: `src/lib/clipboard.ts:11`, `src/lib/clipboard.ts:14`, `src/lib/clipboard.ts:19`
- State outside the arguments (globals, environment) x25: `src/lib/modelThinking.ts:116`, `src/lib/planMode.ts:8`, `src/lib/pointerMovement.ts:9`
- URL and encoding APIs x12: `src/lib/desktopFlag.ts:31`, `src/lib/faviconInk.ts:66`, `src/lib/fileUrlPath.ts:3`
- Reflection and prototypes x7: `src/lib/sessionEmoji.ts:27`, `src/lib/transcriptStability.ts:155`, `src/lib/transcriptStability.ts:177`
- Generators x2: `src/lib/transcriptSearch.ts:133`, `src/lib/transcriptSearch.ts:191`
- Dynamic typing x1: `src/lib/providerModelsFetch.ts:187`
- Class inheritance x1: `src/lib/rcDevicesApi.ts:19`
- Exceptions x60: `src/lib/clipboard.ts:22`, `src/lib/clipboard.ts:46`, `src/lib/desktopFlag.ts:30`
- Number semantics x32: `src/lib/cronSchedule.ts:8`, `src/lib/cronSchedule.ts:35`, `src/lib/fontMetadata.ts:16`
- JSON round-trips x16: `src/lib/notifyUser.ts:19`, `src/lib/permissionMode.ts:32`, `src/lib/permissionMode.ts:46`
- Clock and random numbers x6: `src/lib/formatMessageTime.ts:6`, `src/lib/planUsage.ts:54`, `src/lib/serverAuth.ts:38`

## Order by package

Packages come after the workspace packages they use. Inside a package, port by wave: a unit's imports are in earlier waves.

### 1. @moonshot-ai/app-core (`.`, portable, 110 test files)

| Wave | Unit | Status | Lines | Readiness | Bridge | Main risks |
| ---: | --- | --- | ---: | ---: | --- | --- |
| 0 | `src/nativeMenu.ts` | ready | 36 | 100 | wasm-bindgen | - |
| 0 | `src/browserReference.ts` | ready | 139 | 88 | wasm-bindgen | Date parsing (2); Regex features the `regex` crate lacks (1) |
| 0 | `src/conversation/` | ready | 421 | 75 | wasm-bindgen | String offsets and slicing (5); Insertion-ordered maps and object keys (3) |
| 1 | `src/contracts.ts` | keep | 117 | 84 | keep | Callback-shaped APIs (28); Reflection and prototypes (8) |
| 1 | `src/lib/transcriptScroll/` | caution | 1187 | 40 | wasm-bindgen | String offsets and slicing (4); Callback-shaped APIs (42) |
| 1 | `src/api/` | caution | 2753 | 0 | wasm-bindgen | Callback-shaped APIs (237); Async and promises (44) |
| 1 | `src/api/daemon/` | caution | 6492 | 0 | wasm-bindgen | String offsets and slicing (9); Regex features the `regex` crate lacks (3) |
| 1 | `src/client/` | caution | 2419 | 0 | wasm-bindgen | String offsets and slicing (47); Regex features the `regex` crate lacks (16) |
| 1 | `src/lib/` | caution | 7605 | 0 | wasm-bindgen | String offsets and slicing (165); Regex features the `regex` crate lacks (48) |
| 2 | `src/quickModelMenu.ts` | ready | 22 | 100 | wasm-bindgen | - |
| 2 | `src/composables/` | keep | 560 | 37 | keep | Regex features the `regex` crate lacks (2); String offsets and slicing (1) |
| 3 | `src/index.ts` | ready | 4 | 100 | wasm-bindgen | - |

## npm dependencies

| Package | Units | Rust | Fit | Note |
| --- | ---: | --- | --- | --- |
| `@moonshot-ai/app-i18n` | 1 | ? | unknown |  |
| `@moonshot-ai/kimi-code-product` | 1 | ? | unknown |  |
| `@noble/hashes` | 1 | ? | unknown |  |
| `partial-json` | 1 | ? | unknown |  |
| `pinyin-pro` | 1 | ? | unknown |  |
| `fuse.js` | 1 | nucleo, fuzzy-matcher | partial | Scores and ranking order differ. |
| `diff` | 1 | similar | good |  |

## Risk guide

- **String offsets and slicing** (High): Rust slices strings at UTF-8 byte offsets that fall on character boundaries. Convert offsets from the source's indexing units as needed and test with non-ASCII text.
- **Regex features the `regex` crate lacks** (High): Lookaround, backreferences and the `y` flag are not in the `regex` crate. Use `fancy-regex` for those patterns, or rewrite them, and test them on non-ASCII text: `\w`, `\b` and case-insensitive matching differ between engines even where a pattern compiles. JS `/i` without `u` never matches a non-ASCII letter to an ASCII one, Rust `(?i)` does (`ſ` matches `s`, the Kelvin sign `K` matches `k`): write `(?i-u)` or compare with `eq_ignore_ascii_case`.
- **Regexes built at runtime** (High): Patterns come from data or config, in the original language's regex syntax. Rust regex syntax differs, so user-visible behavior can change. Pin it with tests on real patterns.
- **Dynamic typing** (Medium): Values whose shape is checked at runtime need an explicit Rust enum or `serde_json::Value`.
- **Insertion-ordered maps and object keys** (Medium): JS Map, Set and object keys keep insertion order. `HashMap` does not: use `indexmap` wherever order reaches output. With serde_json's `preserve_order`, `Map::remove` swaps the last key into the hole: use `shift_remove` for JS `delete`. Sort with `js::sort` when a comparator can return NaN: the order then depends on V8's algorithm.
- **Exceptions** (Low): Represent source exceptions with `Result`. Preserve the original exception type and message when errors cross the bridge.
- **Async and promises** (Medium): Promises become futures. Bridge with napi-rs `async fn` or `wasm-bindgen-futures`, or keep the async shell in JS and port the sync core.
- **Generators** (Medium): Lazy generators become iterators, or return a collected Vec across the bridge.
- **Class inheritance** (Medium): Class hierarchies become traits plus composition; `instanceof` checks become enums.
- **Reflection and prototypes** (Medium): Proxy, Reflect, Symbol and prototype tricks need a redesign, not a translation.
- **Callback-shaped APIs** (Medium): Function-typed parameters and methods cross the bridge on every call. Keep boundaries coarse: pass data in, get data out.
- **Number semantics** (Low): JS numbers are f64; bitwise ops truncate to i32; parseInt is lenient. Pick Rust integer types deliberately. Printing differs: `${n}` gives `1e+21`, `1e-7` and `0` for -0 where Rust's `{}` does not, so use `js::number_to_string`. `Math.round` rounds halves up (-2.5 gives -2), Rust's `round` away from zero: use `js::math_round`. `toFixed` rounds exact halves up ((2.5).toFixed(0) is "3"), Rust's `{:.0}` to even.
- **JSON round-trips** (Low): JSON.stringify key order and number formatting must match `serde_json` output if the result is user-visible.
- **Clock and random numbers** (Low): Results that depend on the time or on random numbers differ on every run, so a plain recording cannot pin them down. Record with `record --pin-clock` (TS/JS with the napi bridge, Python): `Date.now()`, `new Date()` and `Math.random` (`time.time`, `datetime.now` and `random`) then return fixed values during record, diff and gate, and the port reads the same ones from `src/port/pinned.rs` (`now_ms()`, `random()`, a documented mulberry32). Or pass the time and the seed in as parameters.
- **Intl and locale-aware strings** (High): `Intl.Segmenter`, `Intl.Collator`, `normalize` and the `toLocale*` methods run on the engine's ICU data. ICU4X (`icu_segmenter`, `icu_collator`, `icu_normalizer`) covers them, but engines still differ at the edges: V8 splits a katakana compound such as "ドラゴンクエスト" with its CJK dictionary where ICU4X keeps it whole. Record CJK, Thai and accented inputs, and list a difference you accept in `known-diffs.jsonl`.
- **Date parsing** (High): `Date.parse` and `new Date(string)` accept implementation-defined formats: V8 takes `Wed, 25 Nov 2026 10:00:00 GMT`, `May 1, 21` and `Wed Sep 1 2021 08:43:51 (Coordinated Universal Time)`, rolls `2026-02-30` over to 2 March, and reads a date-time without a zone in local time. No crate parses the same set. Port the formats the data really holds, and test them with a generator of date strings, not only the recorded cases: dates inside other encodings rarely come out of `record` or `fuzz`.
- **URL and encoding APIs** (Medium): `new URL` and `URLSearchParams` follow the WHATWG URL standard: the `url` crate does too (`host` with a default port dropped, IDNA to Punycode, `query_pairs` for `searchParams`). `atob` validates its input before decoding, `TextDecoder` replaces bad UTF-8 and drops a leading BOM, `btoa` takes Latin-1: port each exactly, and record malformed inputs.
- **State outside the arguments (globals, environment)** (Medium): A function that reads or changes a module, package or global variable, or reads the environment, does not depend on its arguments alone: a port owns a second copy of the variable (other code of the source module no longer sees its changes) and a recording holds this machine's value. `bridge` keeps such an export in the source language; port it together with the state, or pass the state in as a parameter.

## Whole app

Shape: **library**.

| Entry point | Kind | Found from |
| --- | --- | --- |
| @moonshot-ai/app-core: `.` | library | no main and no server: the package's public API |

### Every dependency

| Dependency | Declared | Used by | Rust | Fit | Note |
| --- | --- | --- | --- | --- | --- |
| `@fontsource-variable/jetbrains-mono` | yes | 1 | ? | unknown |  |
| `@fontsource-variable/noto-sans-sc` | yes | 1 | ? | unknown |  |
| `@fontsource-variable/schibsted-grotesk` | yes | 1 | ? | unknown |  |
| `@moonshot-ai/app-i18n` | yes | 1 | ? | unknown |  |
| `@moonshot-ai/kimi-code-product` | yes | 1 | ? | unknown |  |
| `@noble/hashes` | yes | 1 | ? | unknown |  |
| `partial-json` | yes | 1 | ? | unknown |  |
| `pinyin-pro` | yes | 1 | ? | unknown |  |
| `shiki` | yes | 0 | ? | unknown |  |
| `vue` | yes | 0 | ? | unknown |  |
| `fuse.js` | yes | 1 | nucleo, fuzzy-matcher | partial | Scores and ranking order differ. |
| `diff` | yes | 1 | similar | good |  |

### Pieces, in port order

- wave 0: `src/browserReference.ts` (139 lines)
- wave 0: `src/conversation/` (421 lines)
- wave 0: `src/nativeMenu.ts` (36 lines)
- wave 1: `src/api/`, `src/api/daemon/`, `src/client/`, `src/lib/`, `src/lib/transcriptScroll/`, tangled: one piece (20456 lines)
- wave 2: `src/quickModelMenu.ts` (22 lines)
- wave 3: `src/index.ts` (4 lines)

### Decisions for the user

**D1** (shape): The app is a library, entered through @moonshot-ai/app-core (.). Port every entry point, in that shape?

> Yes: the Rust crate's public API becomes the library's front door

**D2** (keep src/composables/): src/composables/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D3** (keep src/contracts.ts): src/contracts.ts stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D4** (dependency @fontsource-variable/jetbrains-mono): Which crate replaces @fontsource-variable/jetbrains-mono (used by 1 unit)?

> Research it against primary sources into rust/research/@fontsource-variable-jetbrains-mono.md before porting what uses it

**D5** (dependency @fontsource-variable/noto-sans-sc): Which crate replaces @fontsource-variable/noto-sans-sc (used by 1 unit)?

> Research it against primary sources into rust/research/@fontsource-variable-noto-sans-sc.md before porting what uses it

**D6** (dependency @fontsource-variable/schibsted-grotesk): Which crate replaces @fontsource-variable/schibsted-grotesk (used by 1 unit)?

> Research it against primary sources into rust/research/@fontsource-variable-schibsted-grotesk.md before porting what uses it

**D7** (dependency @moonshot-ai/app-i18n): Which crate replaces @moonshot-ai/app-i18n (used by 1 unit)?

> Research it against primary sources into rust/research/@moonshot-ai-app-i18n.md before porting what uses it

**D8** (dependency @moonshot-ai/kimi-code-product): Which crate replaces @moonshot-ai/kimi-code-product (used by 1 unit)?

> Research it against primary sources into rust/research/@moonshot-ai-kimi-code-product.md before porting what uses it

**D9** (dependency @noble/hashes): Which crate replaces @noble/hashes (used by 1 unit)?

> Research it against primary sources into rust/research/@noble-hashes.md before porting what uses it

**D10** (dependency partial-json): Which crate replaces partial-json (used by 1 unit)?

> Research it against primary sources into rust/research/partial-json.md before porting what uses it

**D11** (dependency pinyin-pro): Which crate replaces pinyin-pro (used by 1 unit)?

> Research it against primary sources into rust/research/pinyin-pro.md before porting what uses it

**D12** (dependency shiki): Which crate replaces shiki (declared, no unit imports it)?

> Research it against primary sources into rust/research/shiki.md before porting what uses it

**D13** (dependency vue): Which crate replaces vue (declared, no unit imports it)?

> Research it against primary sources into rust/research/vue.md before porting what uses it

**D14** (dependency fuse.js): fuse.js maps to nucleo, fuzzy-matcher only in part (used by 1 unit; Scores and ranking order differ). Use it?

> Use nucleo, fuzzy-matcher, and record cases for the behavior it does not cover

**D15** (tangled units): src/api/, src/api/daemon/, src/client/, src/lib/, src/lib/transcriptScroll/ import each other (20456 lines). Port them as one piece?

> Yes: one piece in wave 1, no glue between its parts

