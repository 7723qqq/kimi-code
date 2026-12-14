# Rust migration plan: desktop (TypeScript/JavaScript)

> Generated 2026-12-10 against an older tree; file/line counts below are
> stale. Treat as historical analysis, not current state.

1 package, 323 source files (57570 lines), 397 test files, 83 UI files, grouped into 47 units.

| Ready | Caution | Blocked | Keep in source language |
| ---: | ---: | ---: | ---: |
| 6 | 19 | 2 | 20 |

## Start here

Best first ports: safe to port (readiness) and worth porting (loops and string work, tests, size).

| # | Unit | Lines | Priority | Readiness | Tests | Bridge | Main risks |
| ---: | --- | ---: | ---: | ---: | ---: | --- | --- |
| 1 | `src/renderer/api/` | 267 | 60 | 70 | 6 | napi-rs | Async and promises (6); URL and encoding APIs (6); Exceptions (9) |
| 2 | `src/backend/diagnostics/` | 242 | 59 | 66 | 1 | napi-rs | Async and promises (17); State outside the arguments (globals, environment) (7); Callback-shaped APIs (4) |
| 3 | `src/main/terminal/` | 431 | 48 | 39 | 3 | napi-rs | String offsets and slicing (6); Regex features the `regex` crate lacks (2); Callback-shaped APIs (27) |
| 4 | `src/main/release/` | 717 | 42 | 42 | 6 | napi-rs | Date parsing (1); Callback-shaped APIs (43); Async and promises (33) |
| 5 | `src/main/window/` | 1083 | 33 | 24 | 10 | napi-rs | String offsets and slicing (1); State outside the arguments (globals, environment) (30); Callback-shaped APIs (20) |
| 6 | `src/backend/browser/` | 1239 | 33 | 18 | 4 | napi-rs | String offsets and slicing (1); Callback-shaped APIs (47); Async and promises (35) |
| 7 | `src/main/screenshot/` | 2102 | 24 | 0 | 11 | napi-rs | String offsets and slicing (8); Regex features the `regex` crate lacks (2); Async and promises (116) |
| 8 | `src/main/system/` | 1653 | 23 | 0 | 10 | napi-rs | String offsets and slicing (9); Regex features the `regex` crate lacks (4); Regexes built at runtime (1) |
| 9 | `src/main/diagnostics/` | 2065 | 22 | 0 | 19 | napi-rs | String offsets and slicing (18); Date parsing (12); Regex features the `regex` crate lacks (7) |
| 10 | `src/main/shell/` | 2006 | 22 | 0 | 12 | napi-rs | String offsets and slicing (8); Regex features the `regex` crate lacks (5); Intl and locale-aware strings (1) |

### `src/renderer/api/`

267 lines in 5 files, wave 1, priority 60, readiness 70, bridge **napi-rs**.

- 2 npm dependencies not in the crate table: check them by hand.
- Imports `src/shared/`: port it first, or port them together.
- 6 test files import it directly.
- Async and promises x6: `src/renderer/api/devBackend.ts:21`, `src/renderer/api/devBackend.ts:24`, `src/renderer/api/devBackend.ts:26`
- URL and encoding APIs x6: `src/renderer/api/config.ts:56`, `src/renderer/api/config.ts:77`, `src/renderer/api/config.ts:85`
- Exceptions x9: `src/renderer/api/config.ts:58`, `src/renderer/api/config.ts:76`, `src/renderer/api/config.ts:84`
- JSON round-trips x1: `src/renderer/api/devBackend.ts:37`

### `src/backend/diagnostics/`

242 lines in 3 files, wave 1, priority 59, readiness 66, bridge **napi-rs**.

- 2 npm dependencies not in the crate table: check them by hand.
- Imports `src/shared/`: port it first, or port them together.
- 1 test file imports it directly.
- Async and promises x17: `src/backend/diagnostics/inbox.ts:21`, `src/backend/diagnostics/inbox.ts:23`, `src/backend/diagnostics/inbox.ts:54`
- State outside the arguments (globals, environment) x7: `src/backend/diagnostics/telemetry.ts:55`, `src/backend/diagnostics/telemetry.ts:60`, `src/backend/diagnostics/telemetry.ts:95`
- Callback-shaped APIs x4: `src/backend/diagnostics/inbox.ts:12`, `src/backend/diagnostics/telemetry.ts:18`, `src/backend/diagnostics/telemetry.ts:28`
- Insertion-ordered maps and object keys x1: `src/backend/diagnostics/telemetry.ts:33`
- Exceptions x7: `src/backend/diagnostics/inbox.ts:37`, `src/backend/diagnostics/telemetry.ts:49`, `src/backend/diagnostics/telemetry.ts:86`
- Clock and random numbers x4: `src/backend/diagnostics/telemetry.ts:44`, `src/backend/diagnostics/telemetry.ts:65`, `src/backend/diagnostics/telemetry.ts:98`
- JSON round-trips x2: `src/backend/diagnostics/inbox.ts:18`, `src/backend/diagnostics/inbox.ts:40`
- Number semantics x1: `src/backend/diagnostics/telemetry.ts:65`

### `src/main/terminal/`

431 lines in 2 files, wave 1, priority 48, readiness 39, bridge **napi-rs**.

- 1 npm dependency not in the crate table: check it by hand.
- parseWindowsProcesses: `output` is decoded inside (JSON.parse(output), src/main/terminal/processes.ts:81): generated strings may miss cases that depend on the decoded content. Record real payloads with `--inputs`.
- Imports `src/shared/`: port it first, or port them together.
- 3 test files import it directly.
- Status caution: listed under start here only because fewer than three units are ready. Read its risks before you pick it.
- String offsets and slicing x6: `src/main/terminal/manager.ts:205`, `src/main/terminal/manager.ts:206`, `src/main/terminal/manager.ts:285`
- Regex features the `regex` crate lacks x2: `src/main/terminal/processes.ts:28`, `src/main/terminal/processes.ts:36`
- Callback-shaped APIs x27: `src/main/terminal/manager.ts:16`, `src/main/terminal/manager.ts:17`, `src/main/terminal/manager.ts:18`
- Async and promises x12: `src/main/terminal/manager.ts:191`, `src/main/terminal/manager.ts:193`, `src/main/terminal/manager.ts:210`
- Insertion-ordered maps and object keys x6: `src/main/terminal/manager.ts:108`, `src/main/terminal/manager.ts:179`, `src/main/terminal/manager.ts:180`
- State outside the arguments (globals, environment) x4: `src/main/terminal/manager.ts:170`, `src/main/terminal/manager.ts:353`, `src/main/terminal/manager.ts:358`
- Exceptions x10: `src/main/terminal/manager.ts:214`, `src/main/terminal/manager.ts:225`, `src/main/terminal/manager.ts:228`
- Number semantics x1: `src/main/terminal/manager.ts:126`
- JSON round-trips x1: `src/main/terminal/processes.ts:81`

### `src/main/release/`

717 lines in 5 files, wave 2, priority 42, readiness 42, bridge **napi-rs**.

- 2 npm dependencies not in the crate table: check them by hand.
- Import cycle with src/main/screenshot/, src/main/shell/, src/main/window/, src/main/server/, src/main/ipc/handlers/, src/main/system/, src/main/ipc/bridge/, src/main/ipc/, src/main/browser/, src/main/app/, src/main/diagnostics/: port them together.
- Imports `src/main/app/`, `src/main/diagnostics/`, `src/main/`, `src/main/ipc/`, `src/main/server/`, `src/main/window/`, `src/shared/`: port them first, or port them together.
- 6 test files import it directly.
- Status caution: listed under start here only because fewer than three units are ready. Read its risks before you pick it.
- Date parsing x1: `src/main/release/update-rollout.ts:59`
- Callback-shaped APIs x43: `src/main/release/stable-settings-import.ts:36`, `src/main/release/stable-settings-import.ts:51`, `src/main/release/stable-settings-import.ts:105`
- Async and promises x33: `src/main/release/canary.ts:12`, `src/main/release/updater.ts:99`, `src/main/release/updater.ts:103`
- State outside the arguments (globals, environment) x2: `src/main/release/release-channel.ts:28`, `src/main/release/updater.ts:510`
- Exceptions x8: `src/main/release/stable-settings-import.ts:38`, `src/main/release/stable-settings-import.ts:68`, `src/main/release/stable-settings-import.ts:74`
- Clock and random numbers x3: `src/main/release/stable-settings-import.ts:60`, `src/main/release/updater.ts:184`, `src/main/release/updater.ts:189`
- JSON round-trips x2: `src/main/release/stable-settings-import.ts:61`, `src/main/release/stable-settings-import.ts:75`
- Number semantics x1: `src/main/release/updater.ts:244`

### `src/main/window/`

1083 lines in 5 files, wave 2, priority 33, readiness 24, bridge **napi-rs**.

- 1 npm dependency not in the crate table: check it by hand.
- Import cycle with src/main/screenshot/, src/main/shell/, src/main/server/, src/main/release/, src/main/ipc/handlers/, src/main/system/, src/main/ipc/bridge/, src/main/ipc/, src/main/browser/, src/main/app/, src/main/diagnostics/: port them together.
- Imports `src/main/app/`, `src/main/browser/`, `src/main/diagnostics/`, `src/main/ipc/`, `src/main/release/`, `src/main/server/`, `src/main/shell/`, `src/main/terminal/`, `src/shared/`: port them first, or port them together.
- 10 test files import it directly.
- Status caution: listed under start here only because fewer than three units are ready. Read its risks before you pick it.
- String offsets and slicing x1: `src/main/window/white-screen-watchdog.ts:113`
- State outside the arguments (globals, environment) x30: `src/main/window/main-window.ts:130`, `src/main/window/main-window.ts:131`, `src/main/window/main-window.ts:151`
- Callback-shaped APIs x20: `src/main/window/main-window.ts:52`, `src/main/window/main-window.ts:98`, `src/main/window/main-window.ts:166`
- Async and promises x6: `src/main/window/white-screen-watchdog.ts:53`, `src/main/window/white-screen-watchdog.ts:107`, `src/main/window/white-screen-watchdog.ts:112`
- Insertion-ordered maps and object keys x5: `src/main/window/main-window.ts:110`, `src/main/window/main-window.ts:210`, `src/main/window/main-window.ts:220`
- Exceptions x8: `src/main/window/main-window.ts:278`, `src/main/window/main-window.ts:289`, `src/main/window/main-window.ts:336`
- Number semantics x6: `src/main/window/main-window.ts:117`, `src/main/window/white-screen-watchdog.ts:97`, `src/main/window/white-screen-watchdog.ts:181`
- JSON round-trips x3: `src/main/window/main-window.ts:337`, `src/main/window/main-window.ts:373`, `src/main/window/main-window.ts:523`
- Clock and random numbers x3: `src/main/window/main-window.ts:117`, `src/main/window/window-lifecycle.ts:18`, `src/main/window/window-lifecycle.ts:25`

## Order by package

Packages come after the workspace packages they use. Inside a package, port by wave: a unit's imports are in earlier waves.

### 1. kimi-code-app (`.`, node, 397 test files)

| Wave | Unit | Status | Lines | Readiness | Bridge | Main risks |
| ---: | --- | --- | ---: | ---: | --- | --- |
| 0 | `src/renderer/web-stubs/` | keep | 4 | 100 | keep | Async and promises (1) |
| 0 | `src/main/` | caution | 6 | 99 | napi-rs | State outside the arguments (globals, environment) (1) |
| 0 | `src/renderer/public/` | ready | 89 | 98 | napi-rs | Insertion-ordered maps and object keys (1); Exceptions (1) |
| 0 | `native/clamshell-tool/` | ready | 26 | 95 | napi-rs | Async and promises (3); URL and encoding APIs (2) |
| 0 | `native/screenshot-window-list/` | ready | 72 | 94 | napi-rs | Async and promises (3); URL and encoding APIs (2) |
| 0 | `src/renderer/i18n/` | caution | 18 | 93 | napi-rs | - |
| 0 | `scripts/ci/` | caution | 38 | 92 | napi-rs | String offsets and slicing (2); Regex features the `regex` crate lacks (1) |
| 0 | `src/renderer/capture-host/` | ready | 87 | 83 | napi-rs | String offsets and slicing (1); Async and promises (5) |
| 0 | `src/renderer/inspector/` | keep | 418 | 41 | keep | String offsets and slicing (3); Regex features the `regex` crate lacks (1) |
| 0 | `src/renderer/screenshot/` | keep | 2066 | 0 | keep | String offsets and slicing (7); State outside the arguments (globals, environment) (44) |
| 0 | `src/shared/` | caution | 3359 | 0 | napi-rs | Regex features the `regex` crate lacks (37); String offsets and slicing (25) |
| 1 | `src/renderer/pin/` | keep | 60 | 93 | keep | State outside the arguments (globals, environment) (4); URL and encoding APIs (1) |
| 1 | `src/renderer/api/` | ready | 267 | 70 | napi-rs | Async and promises (6); URL and encoding APIs (6) |
| 1 | `src/backend/diagnostics/` | ready | 242 | 66 | napi-rs | Async and promises (17); State outside the arguments (globals, environment) (7) |
| 1 | `src/main/terminal/` | caution | 431 | 39 | napi-rs | String offsets and slicing (6); Regex features the `regex` crate lacks (2) |
| 1 | `scripts/` | blocked | 806 | 0 | napi-rs | String offsets and slicing (17); Regex features the `regex` crate lacks (4) |
| 2 | `src/renderer/debug/` | caution | 52 | 100 | napi-rs | Insertion-ordered maps and object keys (1); State outside the arguments (globals, environment) (1) |
| 2 | `src/main/ipc/` | caution | 253 | 88 | napi-rs | - |
| 2 | `src/renderer/components/window/` | keep | 138 | 75 | keep | String offsets and slicing (1); State outside the arguments (globals, environment) (4) |
| 2 | `src/renderer/components/feedback/` | keep | 429 | 65 | keep | String offsets and slicing (1); State outside the arguments (globals, environment) (8) |
| 2 | `src/renderer/components/dialogs/` | keep | 501 | 57 | keep | String offsets and slicing (1); Async and promises (18) |
| 2 | `src/renderer/components/onboarding/` | keep | 204 | 53 | keep | String offsets and slicing (2); Callback-shaped APIs (6) |
| 2 | `src/renderer/components/mobile/` | keep | 476 | 48 | keep | Date parsing (3); String offsets and slicing (2) |
| 2 | `src/renderer/components/remote-control/` | keep | 309 | 47 | keep | Intl and locale-aware strings (1); Date parsing (1) |
| 2 | `src/main/ipc/handlers/` | caution | 1117 | 46 | napi-rs | Async and promises (36); Insertion-ordered maps and object keys (2) |
| 2 | `src/main/release/` | caution | 717 | 42 | napi-rs | Date parsing (1); Callback-shaped APIs (43) |
| 2 | `src/main/window/` | caution | 1083 | 24 | napi-rs | String offsets and slicing (1); State outside the arguments (globals, environment) (30) |
| 2 | `src/renderer/components/terminal/` | keep | 566 | 21 | keep | State outside the arguments (globals, environment) (16); Callback-shaped APIs (9) |
| 2 | `src/main/ipc/bridge/` | caution | 1423 | 16 | napi-rs | Regex features the `regex` crate lacks (1); Callback-shaped APIs (204) |
| 2 | `src/renderer/components/` | keep | 1103 | 10 | keep | Intl and locale-aware strings (2); Date parsing (2) |
| 2 | `src/renderer/components/browser-overlay/` | keep | 529 | 10 | keep | String offsets and slicing (6); Regex features the `regex` crate lacks (3) |
| 2 | `src/renderer/components/panel/` | keep | 1151 | 8 | keep | Regex features the `regex` crate lacks (2); String offsets and slicing (1) |
| 2 | `src/main/app/` | caution | 1839 | 0 | napi-rs | String offsets and slicing (4); Async and promises (35) |
| 2 | `src/main/browser/` | blocked | 10922 | 0 | napi-rs | String offsets and slicing (65); Regex features the `regex` crate lacks (9) |
| 2 | `src/main/diagnostics/` | caution | 2065 | 0 | napi-rs | String offsets and slicing (18); Date parsing (12) |
| 2 | `src/main/screenshot/` | caution | 2102 | 0 | napi-rs | String offsets and slicing (8); Regex features the `regex` crate lacks (2) |
| 2 | `src/main/server/` | caution | 1013 | 0 | napi-rs | String offsets and slicing (7); Regex features the `regex` crate lacks (5) |
| 2 | `src/main/shell/` | caution | 2006 | 0 | napi-rs | String offsets and slicing (8); Regex features the `regex` crate lacks (5) |
| 2 | `src/main/system/` | caution | 1653 | 0 | napi-rs | String offsets and slicing (9); Regex features the `regex` crate lacks (4) |
| 2 | `src/renderer/` | keep | 3320 | 0 | keep | String offsets and slicing (29); Async and promises (149) |
| 2 | `src/renderer/components/browser/` | keep | 2122 | 0 | keep | String offsets and slicing (15); Date parsing (6) |
| 2 | `src/renderer/components/chat/` | keep | 2359 | 0 | keep | String offsets and slicing (4); State outside the arguments (globals, environment) (39) |
| 2 | `src/renderer/components/settings/` | keep | 1353 | 0 | keep | Intl and locale-aware strings (6); Date parsing (6) |
| 2 | `src/renderer/composables/` | keep | 3064 | 0 | keep | String offsets and slicing (2); Date parsing (2) |
| 2 | `src/renderer/lib/` | keep | 4239 | 0 | keep | String offsets and slicing (47); Regex features the `regex` crate lacks (5) |
| 3 | `src/backend/browser/` | caution | 1239 | 18 | napi-rs | String offsets and slicing (1); Callback-shaped APIs (47) |
| 4 | `src/backend/` | caution | 234 | 70 | napi-rs | Async and promises (24); State outside the arguments (globals, environment) (18) |

## npm dependencies

| Package | Units | Rust | Fit | Note |
| --- | ---: | --- | --- | --- |
| `vite` | 1 | - | none | Dev server or UI framework: keep in JS. |
| `electron` | 13 | ? | unknown |  |
| `@moonshot-ai/app-core` | 5 | ? | unknown |  |
| `@moonshot-ai/agent-core-v2` | 3 | ? | unknown |  |
| `@moonshot-ai/app-i18n` | 3 | ? | unknown |  |
| `@moonshot-ai/kimi-code-sdk` | 2 | ? | unknown |  |
| `@toon-format/toon` | 2 | ? | unknown |  |
| `typebox` | 2 | ? | unknown |  |
| `@moonshot-ai/app-client` | 1 | ? | unknown |  |
| `@moonshot-ai/core` | 1 | ? | unknown |  |
| `@moonshot-ai/kap-server` | 1 | ? | unknown |  |
| `@moonshot-ai/kimi-code-oauth` | 1 | ? | unknown |  |
| `electron-updater` | 1 | ? | unknown |  |
| `node-pty` | 1 | ? | unknown |  |
| `tsdown` | 1 | ? | unknown |  |
| `yazl` | 1 | ? | unknown |  |
| `typescript` | 1 | oxc | partial | Parsing is covered. Type checking has no Rust equivalent. |
| `zod` | 1 | serde, garde | partial | Schemas become types plus validation; error messages will differ. |
| `uuid` | 2 | uuid, nanoid | good |  |

## Blocked

- `scripts/`: `vite` has no Rust equivalent.
- `src/main/browser/`: Uses dynamic code (eval, code built at runtime or computed imports).

## Risk guide

- **String offsets and slicing** (High): Rust slices strings at UTF-8 byte offsets that fall on character boundaries. Convert offsets from the source's indexing units as needed and test with non-ASCII text.
- **Regex features the `regex` crate lacks** (High): Lookaround, backreferences and the `y` flag are not in the `regex` crate. Use `fancy-regex` for those patterns, or rewrite them, and test them on non-ASCII text: `\w`, `\b` and case-insensitive matching differ between engines even where a pattern compiles. JS `/i` without `u` never matches a non-ASCII letter to an ASCII one, Rust `(?i)` does (`ſ` matches `s`, the Kelvin sign `K` matches `k`): write `(?i-u)` or compare with `eq_ignore_ascii_case`.
- **Regexes built at runtime** (High): Patterns come from data or config, in the original language's regex syntax. Rust regex syntax differs, so user-visible behavior can change. Pin it with tests on real patterns.
- **Dynamic code (eval, code built at runtime, computed import)** (High): eval, code built and run at runtime, and computed imports have no Rust equivalent. Keep this part in the original language or replace it with an explicit registry.
- **Dynamic typing** (Medium): Values whose shape is checked at runtime need an explicit Rust enum or `serde_json::Value`.
- **Insertion-ordered maps and object keys** (Medium): JS Map, Set and object keys keep insertion order. `HashMap` does not: use `indexmap` wherever order reaches output. With serde_json's `preserve_order`, `Map::remove` swaps the last key into the hole: use `shift_remove` for JS `delete`. Sort with `js::sort` when a comparator can return NaN: the order then depends on V8's algorithm.
- **Exceptions** (Low): Represent source exceptions with `Result`. Preserve the original exception type and message when errors cross the bridge.
- **Async and promises** (Medium): Promises become futures. Bridge with napi-rs `async fn` or `wasm-bindgen-futures`, or keep the async shell in JS and port the sync core.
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

Shape: **server**.

| Entry point | Kind | Found from |
| --- | --- | --- |
| `scripts/dev.mjs` | server | `createServer(` at scripts/dev.mjs:27 |
| `src/backend/browser/browser-test-endpoint.ts` | server | `createServer(` at src/backend/browser/browser-test-endpoint.ts:18 |
| `src/backend/diagnostics/inbox.ts` | server | `createServer(` at src/backend/diagnostics/inbox.ts:49 |
| `src/main/browser/browser-host-bridge.ts` | server | `createServer(` at src/main/browser/browser-host-bridge.ts:140 |

### Every dependency

| Dependency | Declared | Used by | Rust | Fit | Note |
| --- | --- | --- | --- | --- | --- |
| `vite` | no | 1 | - | none | Dev server or UI framework: keep in JS. |
| `@moonshot-ai/app-core` | no | 22 | ? | unknown |  |
| `@moonshot-ai/app-client` | no | 19 | ? | unknown |  |
| `@moonshot-ai/app-ui` | no | 19 | ? | unknown |  |
| `vue-i18n` | no | 17 | ? | unknown |  |
| `electron` | no | 13 | ? | unknown |  |
| `@moonshot-ai/app-components` | no | 11 | ? | unknown |  |
| `@moonshot-ai/app-i18n` | no | 5 | ? | unknown |  |
| `@moonshot-ai/agent-core-v2` | no | 3 | ? | unknown |  |
| `@moonshot-ai/app-composer` | no | 3 | ? | unknown |  |
| `@moonshot-ai/app-markdown` | no | 3 | ? | unknown |  |
| `@moonshot-ai/kap-server` | no | 3 | ? | unknown |  |
| `@moonshot-ai/kimi-code-sdk` | no | 2 | ? | unknown |  |
| `@toon-format/toon` | yes | 2 | ? | unknown |  |
| `typebox` | yes | 2 | ? | unknown |  |
| `@moonshot-ai/core` | no | 1 | ? | unknown |  |
| `@moonshot-ai/kimi-code-oauth` | no | 1 | ? | unknown |  |
| `@xterm/addon-fit` | no | 1 | ? | unknown |  |
| `@xterm/addon-web-links` | yes | 1 | ? | unknown |  |
| `@xterm/addon-webgl` | yes | 1 | ? | unknown |  |
| `@xterm/xterm` | no | 1 | ? | unknown |  |
| `electron-updater` | yes | 1 | ? | unknown |  |
| `fabric` | no | 1 | ? | unknown |  |
| `node-pty` | yes | 1 | ? | unknown |  |
| `pinia` | no | 1 | ? | unknown |  |
| `qrcode` | no | 1 | ? | unknown |  |
| `tsdown` | no | 1 | ? | unknown |  |
| `yazl` | no | 1 | ? | unknown |  |
| `@modelcontextprotocol/sdk` | yes | 0 | ? | unknown |  |
| `typescript` | no | 1 | oxc | partial | Parsing is covered. Type checking has no Rust equivalent. |
| `zod` | no | 1 | serde, garde | partial | Schemas become types plus validation; error messages will differ. |
| `uuid` | no | 5 | uuid, nanoid | good |  |
| `semver` | yes | 1 | node-semver | good | Use node-semver, not semver: npm range syntax differs from Cargo's. |

### Pieces, in port order

- wave 0: `native/clamshell-tool/` (26 lines)
- wave 0: `native/screenshot-window-list/` (72 lines)
- wave 0: `scripts/ci/` (38 lines)
- wave 0: `src/main/` (6 lines)
- wave 0: `src/renderer/capture-host/` (87 lines)
- wave 0: `src/renderer/i18n/` (18 lines)
- wave 0: `src/renderer/public/` (89 lines)
- wave 0: `src/shared/` (3359 lines)
- wave 1: `scripts/` (806 lines)
- wave 1: `src/backend/diagnostics/` (242 lines)
- wave 1: `src/main/terminal/` (431 lines)
- wave 1: `src/renderer/api/` (267 lines)
- wave 2: `src/main/app/`, `src/main/browser/`, `src/main/diagnostics/`, `src/main/ipc/`, `src/main/ipc/bridge/`, `src/main/ipc/handlers/`, `src/main/release/`, `src/main/screenshot/`, `src/main/server/`, `src/main/shell/`, `src/main/system/`, `src/main/window/`, tangled: one piece (26193 lines)
- wave 2: `src/renderer/debug/` (52 lines)
- wave 3: `src/backend/browser/` (1239 lines)
- wave 4: `src/backend/` (234 lines)

### Decisions for the user

**D1** (shape): The app is a server, entered through scripts/dev.mjs, src/backend/browser/browser-test-endpoint.ts, src/backend/diagnostics/inbox.ts, src/main/browser/browser-host-bridge.ts. Port every entry point, in that shape?

> Yes: an axum front door (`app front-door`) takes the server over first

**D2** (desktop shell): This is an Electron app. Its main process is Node code that can move to Rust; its windows are web pages. Port the main-process logic and keep the web UI?

> Yes: port the main process piece by piece and keep the renderer as it is. Whether the UI later moves to Tauri (the same web UI on a Rust backend) is a separate choice, made once the logic is Rust

**D3** (keep src/renderer/): src/renderer/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D4** (keep src/renderer/components/): src/renderer/components/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D5** (keep src/renderer/components/browser-overlay/): src/renderer/components/browser-overlay/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D6** (keep src/renderer/components/browser/): src/renderer/components/browser/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D7** (keep src/renderer/components/chat/): src/renderer/components/chat/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D8** (keep src/renderer/components/dialogs/): src/renderer/components/dialogs/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D9** (keep src/renderer/components/feedback/): src/renderer/components/feedback/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D10** (keep src/renderer/components/mobile/): src/renderer/components/mobile/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D11** (keep src/renderer/components/onboarding/): src/renderer/components/onboarding/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D12** (keep src/renderer/components/panel/): src/renderer/components/panel/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D13** (keep src/renderer/components/remote-control/): src/renderer/components/remote-control/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D14** (keep src/renderer/components/settings/): src/renderer/components/settings/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D15** (keep src/renderer/components/terminal/): src/renderer/components/terminal/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D16** (keep src/renderer/components/window/): src/renderer/components/window/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D17** (keep src/renderer/composables/): src/renderer/composables/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D18** (keep src/renderer/inspector/): src/renderer/inspector/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D19** (keep src/renderer/lib/): src/renderer/lib/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D20** (keep src/renderer/pin/): src/renderer/pin/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D21** (keep src/renderer/screenshot/): src/renderer/screenshot/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D22** (keep src/renderer/web-stubs/): src/renderer/web-stubs/ stays in the source language (UI code: keep in the original language). What replaces it in the Rust app, or does it stay outside?

> Keep it outside the Rust app, behind the front door, and decide its replacement once the rest is Rust

**D23** (blocked scripts/): scripts/ is blocked: `vite` has no Rust equivalent. Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D24** (blocked src/main/browser/): src/main/browser/ is blocked: Uses dynamic code (eval, code built at runtime or computed imports). Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D25** (dependency vite): No crate does what vite does (used by 1 unit; Dev server or UI framework: keep in JS). Reimplement what the app uses, or drop the feature?

> Reimplement only the part the app uses, proved by its recorded cases

**D26** (dependency @moonshot-ai/app-core): Which crate replaces @moonshot-ai/app-core (used by 22 units)?

> Research it against primary sources into rust/research/@moonshot-ai-app-core.md before porting what uses it

**D27** (dependency @moonshot-ai/app-client): Which crate replaces @moonshot-ai/app-client (used by 19 units)?

> Research it against primary sources into rust/research/@moonshot-ai-app-client.md before porting what uses it

**D28** (dependency @moonshot-ai/app-ui): Which crate replaces @moonshot-ai/app-ui (used by 19 units)?

> Research it against primary sources into rust/research/@moonshot-ai-app-ui.md before porting what uses it

**D29** (dependency vue-i18n): Which crate replaces vue-i18n (used by 17 units)?

> Research it against primary sources into rust/research/vue-i18n.md before porting what uses it

**D30** (dependency electron): Which crate replaces electron (used by 13 units)?

> Research it against primary sources into rust/research/electron.md before porting what uses it

**D31** (dependency @moonshot-ai/app-components): Which crate replaces @moonshot-ai/app-components (used by 11 units)?

> Research it against primary sources into rust/research/@moonshot-ai-app-components.md before porting what uses it

**D32** (dependency @moonshot-ai/app-i18n): Which crate replaces @moonshot-ai/app-i18n (used by 5 units)?

> Research it against primary sources into rust/research/@moonshot-ai-app-i18n.md before porting what uses it

**D33** (dependency @moonshot-ai/agent-core-v2): Which crate replaces @moonshot-ai/agent-core-v2 (used by 3 units)?

> Research it against primary sources into rust/research/@moonshot-ai-agent-core-v2.md before porting what uses it

**D34** (dependency @moonshot-ai/app-composer): Which crate replaces @moonshot-ai/app-composer (used by 3 units)?

> Research it against primary sources into rust/research/@moonshot-ai-app-composer.md before porting what uses it

**D35** (dependency @moonshot-ai/app-markdown): Which crate replaces @moonshot-ai/app-markdown (used by 3 units)?

> Research it against primary sources into rust/research/@moonshot-ai-app-markdown.md before porting what uses it

**D36** (dependency @moonshot-ai/kap-server): Which crate replaces @moonshot-ai/kap-server (used by 3 units)?

> Research it against primary sources into rust/research/@moonshot-ai-kap-server.md before porting what uses it

**D37** (dependency @moonshot-ai/kimi-code-sdk): Which crate replaces @moonshot-ai/kimi-code-sdk (used by 2 units)?

> Research it against primary sources into rust/research/@moonshot-ai-kimi-code-sdk.md before porting what uses it

**D38** (dependency @toon-format/toon): Which crate replaces @toon-format/toon (used by 2 units)?

> Research it against primary sources into rust/research/@toon-format-toon.md before porting what uses it

**D39** (dependency typebox): Which crate replaces typebox (used by 2 units)?

> Research it against primary sources into rust/research/typebox.md before porting what uses it

**D40** (dependency @moonshot-ai/core): Which crate replaces @moonshot-ai/core (used by 1 unit)?

> Research it against primary sources into rust/research/@moonshot-ai-core.md before porting what uses it

**D41** (dependency @moonshot-ai/kimi-code-oauth): Which crate replaces @moonshot-ai/kimi-code-oauth (used by 1 unit)?

> Research it against primary sources into rust/research/@moonshot-ai-kimi-code-oauth.md before porting what uses it

**D42** (dependency @xterm/addon-fit): Which crate replaces @xterm/addon-fit (used by 1 unit)?

> Research it against primary sources into rust/research/@xterm-addon-fit.md before porting what uses it

**D43** (dependency @xterm/addon-web-links): Which crate replaces @xterm/addon-web-links (used by 1 unit)?

> Research it against primary sources into rust/research/@xterm-addon-web-links.md before porting what uses it

**D44** (dependency @xterm/addon-webgl): Which crate replaces @xterm/addon-webgl (used by 1 unit)?

> Research it against primary sources into rust/research/@xterm-addon-webgl.md before porting what uses it

**D45** (dependency @xterm/xterm): Which crate replaces @xterm/xterm (used by 1 unit)?

> Research it against primary sources into rust/research/@xterm-xterm.md before porting what uses it

**D46** (dependency electron-updater): Which crate replaces electron-updater (used by 1 unit)?

> Research it against primary sources into rust/research/electron-updater.md before porting what uses it

**D47** (dependency fabric): Which crate replaces fabric (used by 1 unit)?

> Research it against primary sources into rust/research/fabric.md before porting what uses it

**D48** (dependency node-pty): Which crate replaces node-pty (used by 1 unit)?

> Research it against primary sources into rust/research/node-pty.md before porting what uses it

**D49** (dependency pinia): Which crate replaces pinia (used by 1 unit)?

> Research it against primary sources into rust/research/pinia.md before porting what uses it

**D50** (dependency qrcode): Which crate replaces qrcode (used by 1 unit)?

> Research it against primary sources into rust/research/qrcode.md before porting what uses it

**D51** (dependency tsdown): Which crate replaces tsdown (used by 1 unit)?

> Research it against primary sources into rust/research/tsdown.md before porting what uses it

**D52** (dependency yazl): Which crate replaces yazl (used by 1 unit)?

> Research it against primary sources into rust/research/yazl.md before porting what uses it

**D53** (dependency @modelcontextprotocol/sdk): Which crate replaces @modelcontextprotocol/sdk (declared, no unit imports it)?

> Research it against primary sources into rust/research/@modelcontextprotocol-sdk.md before porting what uses it

**D54** (dependency typescript): typescript maps to oxc only in part (used by 1 unit; Parsing is covered. Type checking has no Rust equivalent). Use it?

> Use oxc, and record cases for the behavior it does not cover

**D55** (dependency zod): zod maps to serde, garde only in part (used by 1 unit; Schemas become types plus validation; error messages will differ). Use it?

> Use serde, garde, and record cases for the behavior it does not cover

**D56** (tangled units): src/main/app/, src/main/browser/, src/main/diagnostics/, src/main/ipc/, src/main/ipc/bridge/, src/main/ipc/handlers/, src/main/release/, src/main/screenshot/, src/main/server/, src/main/shell/, src/main/system/, src/main/window/ import each other (26193 lines). Port them as one piece?

> Yes: one piece in wave 2, no glue between its parts

