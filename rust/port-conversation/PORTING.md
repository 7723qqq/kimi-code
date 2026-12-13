# TS → Rust line mapping ledger: `packages/app-core/src/conversation/`

Scope: `index.ts` (2 lines), `reducer.ts` (163 lines), `types.ts` (307 lines).
Rust side: `src/port.rs` (reducer logic), `src/lib.rs` (bindings + wire schemas),
`src/js.rs` (JSON transport + markers), `src/wire.rs` (binary wire),
`src/utf16.rs` (JS string indexing helpers), `index.cjs` (JS bridge).

Verification (2026-12-11):

- `rust-anything diff .`: **1245/1245 cases match exactly** (`comparison: exact`,
  zero known-diffs; 264 recorded errors compared by class only).
- Rust unit tests: 23 passing (`cargo test`), including ports of the four
  reducer cases in `packages/app-core/test/conversation.test.ts` (:205, :226,
  :264, :277) at value level.
- The other 39 cases in `conversation.test.ts` exercise `src/client/*`
  (`conversationToTurns`, `mcpAuthCard`, projector, …), which is **outside**
  the ported unit (`recorded-from.json` declares only `src/conversation/`);
  there is intentionally no Rust implementation of them.

## `reducer.ts` → `port.rs`

| TS lines | Content | Rust |
| --- | --- | --- |
| 19–20 | `applyConversationFrame` entry, `switch (frame.type)` | `apply_conversation_frame` port.rs:370 (null/undefined split via `cannot_read` :65) |
| 21–23 | `turn.started`/`turn.ended` → `upsertTurnHeader` | port.rs arm in `apply_conversation_frame`; missing/null header semantics (empty view appends `{items: []}`, non-empty throws) |
| 24–29 | `turn.updated`: `step === undefined ? turn.steps : upsertStep(...)`, `retry: frame.retry` | port.rs arm; step filtered on `$undefined` (port.rs step arm), absent steps key re-inserted as undefined, retry absent → `$undefined` marker key |
| 30–32 | `item.started`/`item.ended` → `upsertItem` | port.rs arm; missing/null item appends only into empty items, else throws (TS reads `item.item_id`) |
| 33–34 | `item.updated`: `{...item, ...frame.set}` | port.rs arm; set spread by kind (object keys, string/array indices, null/undefined no-op) |
| 35–36 | `item.delta` → `appendDelta` | port.rs arm; delta extracted as UTF-16 units (`str_units_field` :122) |
| 37–41 | `item.removed`: filter by `item_id` | port.rs arm; retain with pre-scanned `JsId`s (null items throw, as TS) |
| 42–46 | `turns.removed`: `new Set(turn_ids)` + `has(turn.turn_id)` | port.rs arm; SameValueZero via `js_id_svz_eq` (:91), string turn_ids iterates chars, missing/null turn_ids = empty set |
| 47 | fallthrough → implicit `undefined` | port.rs `_ => Ok(js::undefined())`; wire OUT schema is `OptJs` (lib.rs) so the wire also returns true `undefined` |
| 50–55 | `mergeLatestPage` | `merge_latest_page` port.rs:601; `$undefined` first turn takes the page path; null first turn throws only when view non-empty |
| 57–59 | `prependOlderPage` | `prepend_older_page` port.rs:666 |
| 61 | `UNDOABLE_ORIGINS` set | inlined match in `undoable_opener` port.rs:693 |
| 63–67 | `undoableOpener` | port.rs:693 (first `user_message`+`opener`, then origin-kind gate) |
| 69 | `TurnResult` type | returned as Rust `String` (port.rs:731) |
| 71–81 | `turnResult` | port.rs:731 (`running` > `failed` > `interrupted`→`cancelled` > `completed`) |
| 83–94 | `findPromptMessage` | `find_prompt_message` port.rs:745 + `find_prompt_message_units` :750 (promptId compared by UTF-16 units; array-like turns and string items mirror JS iteration) |
| 96–109 | `upsertTurnHeader` | port.rs:138; first-match by `JsId` equality; existing `items` always written (`undefined` when absent); ordinal insertion via decoded `$num` numbers (`num_field` :134 uses `js::as_number`) |
| 111–124 | `updateTurn` (`findLastIndex`) | port.rs:191 (`rposition` scan, throwing candidate reads, owned-value update) |
| 126–142 | `updateItem` (first match) | port.rs:311 |
| 144–150 | `upsertItem` | port.rs:227 |
| 152–157 | `upsertStep` | port.rs:258 (+ `idx_key` :250; missing index matches missing, NaN never matches, `-0 === 0`) |
| 159–163 | `appendDelta` | port.rs:283 (string/`$utf16` append by units; `$undefined`/missing → delta; other types unchanged) |
| 12–17 | `ConversationView`, `EMPTY_CONVERSATION` | no struct (serde `Value`); `empty_conversation()` port.rs:350, exported to JS as `EMPTY_CONVERSATION` |

Identity (`===` on objects, TS structural sharing / React bail-out) has no
counterpart in the `Value` clone domain: results are value-equal everywhere,
never reference-equal. This is structural, not a line gap.

## `types.ts` (307 lines, compile-time only)

No runtime validation exists in TS either. Correspondence = the fields the
reducer reads, plus lossless passthrough of everything else:

- Read by the reducer/port: `turn_id`, `ordinal`, `kind`, `status`, `outcome`
  (turnResult), `steps[].index`, `retry` (whole value), `items[].item_id`,
  `type`, `placement`, `origin.kind`, `prompt_ids`, the delta `field` name,
  `has_more`→`hasMore`. All via `field_str`/`js_id_field`/`num_field`
  (port.rs:27–137), so `$utf16`/`$num`/`$undefined` encodings decode exactly
  as the JS values they stand for.
- Everything else (`ConversationError`, `ConversationUsage`, timing/debug,
  attachment/skill/tool/notification/compaction/fork fields, `end_reason`,
  `continuation`, `error`, `usage`, …) is never read by either reducer and is
  carried byte-for-byte by object clone + wire `Dyn` (lib.rs schemas +
  wire.rs `Obj` unknown-key fallback, which preserves unknown fields).
- `types.ts:294-307` `CONVERSATION_FRAME_TYPES` → `port::CONVERSATION_FRAME_TYPES`
  (port.rs:355), exported to JS as a real `Set` from `index.cjs`.
- `ConversationFrame` non-event variants (`turns`, `turns.failed`, `notice`,
  types.ts:288–292) hit the switch fallthrough on both sides → `undefined`.
- `ItemDeltaField` (types.ts:259) is a type only; both sides accept any field
  name dynamically, as TS does.

## `index.ts` (2 lines)

Barrel re-exports → Rust: `pub mod port` + napi exports in lib.rs; desktop
consumer re-export in `rust/desktop/src/conversation.rs`.

## Infrastructure correspondence

- Markers (`$undefined/$utf16/$num/$bigint/$date/$bytes/$buffer/$map/$set/$object`):
  identical lists in `js.rs` and `index.cjs`. Rust produces/decodes
  `$undefined`, `$utf16`, `$num`; the rest pass through opaquely (JSON path
  `$object`-escapes them in `index.cjs`).
- Wire `$object` escape: single-key marker-shaped *user* objects arriving via
  tag 7 are wrapped on read and unwrapped on write, so e.g. a metadata value
  `{"$num":"NaN"}` stays an object end-to-end. Known limitation: user data
  nested two or more `$object` levels deep loses one level of wrapping
  distinction in the `Value` domain (each marker-shaped tag-7 node wraps on
  read); single-level shapes — the realistic metadata case — round-trip
  exactly. The JSON path has the mirror-image limitation for marker-shaped
  objects in *read* positions (`frame.step` etc.).
- `index.cjs` is generated by rust-anything but carries four hand edits that a
  `refresh` would revert: the `OptJs` tag handling in `applyConversationFrame`'s
  decode, the removed lone-surrogate throw in `findPromptMessage`, the
  `WireFlush` return check, and the `EMPTY_CONVERSATION` /
  `CONVERSATION_FRAME_TYPES` exports at the end. Reapply after any refresh
  (grep for `optTag` and `conversationFrameTypes` to confirm they survived).
- Depth caps (serde recursion limit on JSON, 512 on wire) turn previously
  aborting deep inputs into errors; no legal KAP frame nests anywhere near
  these limits.
- `utf16.rs` helpers correspond to JS `String` indexing semantics generally;
  the reducer itself never slices strings, so they have no reducer callers.
- Error *classes* match TS (`TypeError:` prefix preserved through
  `index.cjs`); message texts are Rust-authored and differ from V8 wording
  (the replay compares only classes for its 264 error cases).

## Tests

TS `conversation.test.ts` reducer cases ported to Rust unit tests:
`:205` applies frames, `:226` shallow-merge + named-field delta, `:264`
mergeLatestPage anchoring, `:277` prependOlderPage — all in `port.rs`
`ts_parity_tests`, plus regression tests for every divergence fixed in this
audit ($num step index, lone-surrogate delta, turns.removed undefined,
missing-items key, merge first-undefined, unknown-frame undefined,
frame-type list, wire marker-object round-trip).

---
# TS → Rust line mapping ledger (part 2): `packages/app-core/src/client/` projection closure

Scope (the transitive closure `conversation.test.ts` exercises, plus its `lib/`
helpers): `client/conversationToTurns.ts` (677), `client/toolCalls.ts` (459),
`client/mcpAuthCard.ts` (65), `client/userMessageText.ts` (78),
`client/diffLines.ts` (156), `client/types.ts` (374, types only), and
`lib/mediaMime.ts` (11), `lib/normalizeToolName.ts` (42), `lib/notifyUser.ts`
(38), `lib/shellDanger.ts` (26), `lib/browserToolName.ts` (1) — 1927 TS lines.
All of it lives in `rust/port-conversation/src/client.rs` (~5100 lines of
implementation + ~1100 lines of tests), with bindings in `lib.rs` and JS
wrappers at the end of `index.cjs`.

Out of scope (not imported by the projection closure; listed so the boundary
is auditable): `applyRecordDiff.ts` (`applyRecordDiff`),
`browserPanelState.ts` (`BrowserPanelSession`), `collectTurnImages.ts`
(`collectTurnImages`, `turnAttachmentToMedia`, `collectTurnAttachmentImages`),
`diffFullTexts.ts` (`DiffFullTexts`, `MAX_FULL_DIFF_LINES`,
`MAX_HIGHLIGHT_CHARS`, `reconstructOldText`), `noticeFormat.ts`
(`formatDetailValue`, `formatProviderErrorMessage`, `errorInfo`,
`errorStack`, `formatTimestamp`, `formatDuration`), `parseDiff.ts`
(`parseDiff`), `rowMemo.ts` (`RowMemo`, `createRowMemo`,
`createSessionRowMemo`, `createWorkspaceGroupMemo`), `sessionTasks.ts`
(`sessionTasksToAppTasks`, `subagentDisplayName`), `swarmCardRows.ts`
(`SwarmCardRow`, `swarmMemberActivity`, `swarmMemberDetail`,
`buildSwarmCardRows`), `swarmGroups.ts` (`SwarmMember`, `SwarmGroup`,
`phaseForTask`, `buildSwarmGroups`, `countSwarmMembers`,
`swarmMembersByToolCall`), `taskNotification.ts` (`NotificationStatus`,
`notificationStatus`, `NotificationVariant`, `notificationVariant`,
`isStockNotificationTitle`, `StockNotificationBody`,
`splitNotificationWallTime`, `formatNotificationDuration`), `toolDiff.ts`
(`buildEditDiffLines`, `WriteContent`, `buildWriteContent`, `toolFilePath`),
`workspaceFolders.ts` (`WorkspaceFolder`, `workspaceFolders`).

## `conversationToTurns.ts` → `client.rs`

- 39-48 options/projector types → `ProjectionOptions` (callbacks become URL
  lookup maps + identity tokens; see Declared divergences).
- 70 module `WeakMap` tool-call cache → **not carried** (identity has no Value
  counterpart; `tool_call_of` recomputes — value-equal).
- 77-130 `createConversationProjector` → `ConversationProjector`
  (`project`/`forget`). Anchor scan runs before segment projection and is
  persisted before it (TS order, trap A1-2). Segment cache retained; the
  `===` turn-identity leg becomes deep equality (cross-napi identity is
  unreachable anyway). `new Date().toISOString()` → injected `now_iso`
  string, sampled once per `project` call by the JS wrapper.
- 132-137 `conversationToTurns` → `conversation_to_turns` (fresh projector).
- 139-173 `pendingPromptTurn` → `pending_prompt_turn` (incl. skill/bundled
  skill activations, steered metadata, composer snapshot).
- 175-189 `conversationTurnError` → `conversation_turn_error`;
  191-203 `conversationTurnRetry` → `conversation_turn_retry`;
  205-215 `sessionPlansOf` → `session_plans_of` (via `plan_of`).
- 217-226 `splitSegments` → `split_segments` (index ranges);
  228-234 `sameOptions` → token comparison.
- 236-414 `projectTurns` → `project_turns` + `ProjectState` (group arena;
  object aliasing becomes arena indices — candidate block, chat-after-close
  writes). `close` does in-place `Object.assign` key insertion in TS order;
  `markFinal`/`absorb`/`continues`/`assistantGroup`/`userMessage` map 1:1
  (`user_message` opener identity for `undoTurnId` uses
  `port::undoable_opener_index` by position).
- 416-460 `streaming`/`debugOf`/`mergedDebug`/`mergeBlocks`/`mergeThinking`
  → same names (+ `js::date_parse_ms`, ISO subset).
- 462-513 `userTurn`/`withAttachments` → same names.
- 515-532 `turnAttachmentOf`, 534-559 `pendingAttachmentOf` → same names.
- 561-583 `compactionTurn`/`compactionErrorOf` → same names (conditional
  spreads stay absent keys).
- 585-616 `toolCallOf` → `tool_call_of` (evaluation order preserved;
  WeakMap leg dropped).
- 618-629 `startsRound`/`nearestStepIndex` → same names.
- 631-649 `notificationOf` → `notification_of` (`raw` via `js::js_stringify`
  pretty-2, marker-aware).
- 651-662 `toolMediaOf` → `tool_media_of`; 664-677 `planOf` → `plan_of`.

## `toolCalls.ts` → `client.rs`

- 8-16 regex constants → hand-written unit scanners (`read_media_name_re`,
  `data_url_parse`, `media_path_tag_full`/`media_path_in_text`,
  `regex_mime`, `regex_size`, `dimensions_from_media_text` with the
  downsampled > region > original priority).
- 19-25 `dimensionsFromMediaText` → `dimensions_from_media_text`;
  27-34 `fileIdFromCachePath`/`FILE_STORE_ID_RE` → `file_id_from_cache_path`/
  `file_store_id_re`; 36-40 `bytesFromBase64` → `bytes_from_base64`
  (bug-for-bug length counting incl. newlines).
- 42-51 `contentPartsFromOutput` → `content_parts_from_output`;
  53-87 `mediaUrlPart` → `media_url_part`; 89-97 `savedAttachmentPath` →
  `saved_attachment_path` (serde JSON parse; lone-surrogate escapes are the
  documented serde divergence).
- 99-138 `browserToolMedia` → `browser_tool_media`;
  140-200 `normalizeToolMedia` → `normalize_tool_media`;
  202-217 `withReadMediaDetails` → `with_read_media_details`.
- 219-250 trailer (`TRAILING_ATTACHMENT_NOTICE_RE`, caption peel,
  `parseToolResultTrailer`) → hand-written pointer parser
  (`match_notice_at`, `find_notice`, `trailing_caption_start`,
  `parse_tool_result_trailer`); body returns the untrimmed remainder exactly
  as TS; `stripToolResultNotices` → `strip_tool_result_notices`.
- 252-262 `toolResultText` → `tool_result_text`;
  264-284 `normalizeToolOutput` → `normalize_tool_output_lines` (+ wrapper);
  286-293 `agentIdFromOutput` → `agent_id_from_output` +
  `match_agent_id_line`.
- 295-321 `toAgentMember` → `to_agent_member`;
  323-450 `buildApprovalBlock` → `build_approval_block` (browser-first by
  toolName, per-kind literals, `||` vs typeof-string distinctions preserved);
  452-459 `parsePlanSavedPath` → `parse_plan_saved_path_lines`.

## `mcpAuthCard.ts` → `client.rs`

- 4-16 `record`/`isMcpAuthorizationUrl` → `is_record_value` +
  `is_mcp_authorization_url` (WHATWG subset: C0/space trim, tab/LF/CR
  removal, scheme lowercasing, special-scheme slash skipping, last-`@`
  userinfo with empty-string truthiness, port validation, percent-decoded
  host, WHATWG IPv4 number forms, bracketed IPv6 via `Ipv6Addr`).
- 18-65 `mcpAuthCardOf` → `mcp_auth_card_of` (phase order and
  `Number.isSafeInteger` gate preserved; `expiresAt` cloned raw).

## `userMessageText.ts` → `client.rs`

- 3-38 `maskImageSpans` → `mask_image_spans` (two-stack pairing, backslash
  skips, equal-length space masking — all on `&[u16]`).
- 40-78 `inlineReferencedIndexes` → `inline_referenced_indexes` (returns
  `(Vec<f64>, Vec<f64>)` — JS `Number()` semantics incl. overflow to
  Infinity; JS wrapper re-wraps in `Set`s).

## `diffLines.ts` → `client.rs`

- 15-24 `splitLines`/`appendNoEolSentinel` → `split_lines_units`/
  `append_no_eol_sentinel` (unit domain; `'' → []` vs `'\n' → ['']`
  distinction preserved).
- 26-61 `buildWholeFileDiffLines` → `build_whole_file_diff_lines` returning
  `WholeFileDiffOutcome::{Rows, Unavailable}` (the `onUnavailable` callback
  becomes the `Unavailable` payload; the JS wrapper invokes the callback).
  The npm `diff` v9 Myers (`diffArrays`) is ported faithfully in
  `diff_arrays`/`diff_add_to_path`/`diff_extract_common`/`diff_build_values`:
  component chains as `Rc` links, `bestPath` take-on-read, diagonal pruning
  bounds, strict-inequality tie-breaking (`removePath.oldPos <
  addPath.oldPos` prefers add), and the single timeout check at the top of
  each edit-length round (`Instant` deadline; the seed snake runs unchecked
  before it, as in `base.js`). Sentinel `\u0000` stripping is unconditional
  per output line (bug-for-bug with `diffLines.ts:50`).
- 68-123 `buildDiffLines` → `build_diff_lines` (flat LCS DP; backtrack
  `>=` prefers add — do not flip).
- 125-146 `buildVerbatimDiffLines` → `build_verbatim_diff_lines`
  (500-row caps, `… N more lines …` rows with no line-number keys).
- 148-156 `diffStats` → `diff_stats`.

## `types.ts` (374 lines) + `lib/*` helpers

Type-only except `FILE_PREVIEW_MAX_BYTES` (= 10_485_760) and
`MAX_TURN_DIFF_CHARS` (= 1_048_576), both exported from `client.rs` and the
JS wrapper. Output shapes follow the construct literals field-by-field
(undefined-valued keys present vs conditionally-spread absent keys — see the
T1 rule in Infrastructure correspondence below). `lib/mediaMime.ts` →
`is_model_supported_image_mime`; `lib/normalizeToolName.ts` →
`normalize_tool_name_units` (+ 34-entry alias table; see divergence note);
`lib/notifyUser.ts` → `is_notify_user_tool_units`, `parse_notify_user_args`,
`strip_leading_markdown_units`; `lib/shellDanger.ts` →
`detect_shell_danger` (quote-span blanking, then the ten patterns in table
order as hand-written scanners; ASCII `\b`/`\d`, JS `\s` set);
`lib/browserToolName.ts` → `BROWSER_TOOL_NAME`.

## Infrastructure correspondence (client part)

- Undefined-key rule (T1): TS literal keys are always inserted (value may be
  the `$undefined` marker); conditional spreads (`streaming`, `debug`,
  compaction `error`/`statusCode`/`requestId`, block `final`) are inserted
  only when TS would create them. This matches the conversation part's
  convention and is what wire/JSON revival observes.
- `js.rs` gained `js_stringify` (marker-aware `JSON.stringify`, compact and
  pretty-2, integer-key reordering, `\udXXX` escapes for lone surrogates,
  `$bigint` throws), `js_to_string`, `date_parse_ms` (ISO-8601 subset;
  non-ISO V8 formats → NaN, missing offset treated as UTC), `is_js_ws` /
  trim-on-units, and `js_to_lowercase_units` (per-scalar; the contextual
  final-sigma rule is not applied — ASCII tool names unaffected).
- `port.rs` helpers were widened to `pub(crate)` (no behavior change) and
  `undoable_opener` was refactored onto `undoable_opener_index` (shared scan;
  its null-item error now comes from `cannot_read` like the rest).
- `lib.rs` carries a hand-written client binding block (JSON-string exports
  per function + the `ConversationProjectorNative` napi class with
  `Mutex<ConversationProjector>`). `index.cjs` ends with a hand-written
  wrapper block: callback identity tokens (WeakMap), file-id pre-collection
  (deep walk with cycle guard) building `fileUrls`/`sessionMediaUrls` maps,
  one `new Date().toISOString()` per project call, and per-function wrappers
  mirroring each TS signature (`buildWholeFileDiffLines` fires
  `onUnavailable`; `buildDiffLines` maps undefined back to `null`;
  `inlineReferencedIndexes` re-wraps results in `Set`s). **A
  `rust-anything refresh` would revert both the `lib.rs` client block and
  the `index.cjs` wrapper block** (grep for `ConversationProjectorNative`
  and `buildProjectionOptions` to confirm they survived).
- Options JSON shape crossing napi: `{sessionId, fileUrls, sessionMediaUrls
  (key: sid + "\u0000" + fid), fileUrlToken, sessionMediaToken, hasFileUrl,
  hasSessionMediaUrl}`. File ids travel as JSON object keys, so a lone-
  surrogate file id cannot be keyed exactly (ASCII `f_…` ids unaffected).

## Declared divergences (client part)

1. **Object identity** (WeakMap tool-call cache, segment `===` turns, opener
   `===` item, candidate/chat aliasing): modeled by value/deep-equality and
   arena indices (the conversation part's standing rule). Observable only
   through identity assertions (`toBe`) and stale-cache reads after in-place
   item mutation, neither of which the Value domain can express.
2. **Callbacks are pre-resolved**, not lazy: the JS wrapper calls
   `getFileUrl`/`getSessionMediaUrl` once per collected file id per call, so
   pure builders agree but invocation counts/order and mid-call callback
   mutation differ from TS. A callback returning `null` keeps TS `??`
   semantics at each site (map stores the null; sites that `?? ''` collapse
   it, `toolMediaOf` keeps it).
3. **Clock**: one injected ISO timestamp per `project` call (TS samples per
   anchor). Anchors created in the same call share the value; the
   daemon-vs-local distinction and cross-call anchoring are preserved.
4. **Regexes are hand-written ASCII subsets** (`\s` = JS whitespace set on
   units, `\b`/`\d` ASCII, `i`-fold ASCII-only): exotic foldings (e.g.
   U+017F matching `s` under `/i`) and full-Unicode case folding are not
   reproduced. Engine-generated payloads (tool names, MIME/size notes,
   trailers) are ASCII and unaffected.
5. **URL parsing** is the WHATWG subset listed above: IDNA/punycode for
   non-ASCII hosts is approximated (cannot match the http whitelist either
   way; https non-empty-host acceptance preserved). Percent-decoding and
   numeric IPv4 forms are handled.
6. **`Date.parse`** accepts only the ISO subset engines emit; other V8
   formats yield NaN (which then propagates into merged `durationMs` exactly
   as TS). Missing zone offset is read as UTC, not local time.
7. **Whole-file diff timeout** is wall-clock based (`Instant` deadline,
   checked per edit-length round like `base.js`): near the 200 ms boundary
   Rust may succeed where JS timed out (or vice versa). No test depends on
   the boundary.
8. **`normalizeToolName` alias lookup** uses a plain table; JS object
   prototype leakage (`NAME_ALIASES['constructor']` → the `Object`
   constructor) is not reproduced — the only in-closure consumers compare
   against `'task'`/`'notifyuser'`, where the table is exact.
9. **`parseNotifyUserArgs`/`savedAttachmentPath`** parse JSON with serde:
   inputs containing lone-surrogate escapes (`\udXXX`), which JS
   `JSON.parse` accepts, are rejected by serde and take the empty/catch
   branch.
10. **Error message texts** match TS only by class (`TypeError:` prefix);
    several port-side messages are Rust-authored approximations (e.g.
    `name.trim is not a function`).
11. **`sessionPlansOf` keys** follow insertion order; JS integer-like item
    ids would be reordered numerically by the engine — `Value` maps keep
    insertion order (documented in the conversation part for records).

## Tests (client part)

- `client.rs::ts_parity_tests` (27 tests): the `conversation.test.ts` client
  cases — MCP auth (`:141-202`), turn error/retry (`:289`, `:307`),
  ReadMediaFile description and delivered dimensions (`:331`, `:364-396`,
  `:398`), projection shapes (`:410`, `:426`, `:445`, `:480`, `:515`,
  `:536`, `:548`, `:570`, `:619`, `:643`, `:670`, `:686`, `:714`, `:724`,
  `:744`, `:753`, `:770`), pending bubbles (`:784`, `:806`), segment reuse
  and the thinking clock (`:841`, `:855`, `:884` — identity assertions
  became value assertions; clock ranges became fixed-clock equalities) —
  plus the `lib-logic.test.ts` diff suite (`:351-469`) and lib helper tables
  (shellDanger ten patterns, tool-name aliases, MIME, notify-user args,
  trailer stripping, inline indexes).
- Bun smoke against the real TS implementation (`client/index.ts` +
  `lib/*`): 220 checks comparing TS vs Rust-wrapper outputs (semantic deep
  equality with undefined-aware normalization, plus key-order spot checks)
  — all passing at the time of writing.

## Remaining `client/` files (part 2, added after the projection closure)

The 13 files previously listed as out of scope are now ported into the same
`client.rs` (plus `api/daemon/sliceEquality.ts` and `lib/formatDuration.ts`;
`lib/parseSwarmResult.ts` reaches this closure as types only). Runtime
exports, file by file:

- `applyRecordDiff.ts` (13) → `apply_record_diff` (in-place key set/delete in
  TS loop order; `Object.is` comparison — NaN equal, -0 ≠ 0). The JS wrapper
  copies the returned record back onto the caller's object to preserve
  mutation identity.
- `browserPanelState.ts` (6) — interface only, no runtime code; nothing to
  port (recorded here so the file is accounted for).
- `collectTurnImages.ts` (39) → `collect_turn_images`,
  `turn_attachment_to_media`, `collect_turn_attachment_images` (the
  `hiddenKeys` callback is pre-resolved by the wrapper into per-turn key
  lists; the hidden key is built as `` `${sessionId ?? ''}:${fileId}` `` with
  JS template conversion).
- `diffFullTexts.ts` (64) → `reconstruct_old_text`, `build_full_diff_texts`
  (the async `readNewText` await and the truncated early-return stay in the
  JS wrapper; the native core applies the char/line caps and reconstruction).
  `MAX_FULL_DIFF_LINES`/`MAX_HIGHLIGHT_CHARS` exported.
- `noticeFormat.ts` (46) → `format_detail_value`,
  `format_provider_error_message`, `error_info`, `format_timestamp`
  (epoch-ms → ISO via `js::civil_from_days`, expanded years included).
  `Error`-instance detection cannot cross the marker channel, so
  `formatDetailValue`/`errorInfo`/`errorStack` handle `Error` inputs in the
  JS wrapper with the TS's own three-line logic and delegate the rest.
  `formatDuration` (the noticeFormat one) is wrapper-only JS
  (`` `${Math.round(ms)}ms` ``); the lib `formatDuration` is the Rust core
  `format_duration_lib_units`, exposed as `formatDurationLib`.
- `parseDiff.ts` (71) → `parse_diff` (header skipping only outside hunks,
  `\\` line skipping, hunk rows).
- `rowMemo.ts` (58) → `RowMemoState`/`WorkspaceGroupMemoState`
  (`stabilize(rows, keys, equal_flags)`). Identity semantics become value
  semantics as declared for the conversation part: the same-array/same-row
  `===` guarantees cannot be observed across the Value boundary, but the
  kept/replaced *values* and the unchanged-detection (same key at same index
  + equal) follow the TS algorithm. Custom `equal` callbacks are evaluated
  by the JS wrapper (which mirrors `prevByKey` over the caller's row refs)
  and passed in as per-row flags. `keyOf` results cross as strings
  (`String(k)` in the wrapper), so non-string Map keys are stringified —
  a documented boundary for composite/malformed rows.
- `sessionTasks.ts` (62) → `session_tasks_to_app_tasks`,
  `subagent_display_name` (code-point truncation at 40 with JS trimEnd).
- `swarmGroups.ts` (122) → `phase_for_task`, `build_swarm_groups`,
  `count_swarm_members`, `swarm_members_by_tool_call` (`Map` returned as a
  record; wrapper rebuilds the `Map`). Sorting uses JS-number coercion with
  NaN-as-equal, then `localeCompare` approximated as lowercase-units compare
  with a code-unit tiebreak (ICU locale details are not reproduced).
- `swarmCardRows.ts` (91) → `swarm_member_activity`, `swarm_member_detail`,
  `build_swarm_card_rows` (shared-type suffix stripping; result-only rows
  only for aborted/not-started subs not covered by a member).
- `taskNotification.ts` (147) → `notification_status`, `notification_variant`,
  `is_stock_notification_title`, `split_notification_wall_time`,
  `format_notification_duration` (delegates to the lib duration formatter),
  `compact_notification_output_path`, `clean_notification_rest`,
  `parse_stock_notification_body` (the three stock regexes as lazy scanners:
  status, stopped, then v1 — order matters, e.g. a trailing ` lost.` is
  claimed by the status regex before v1 sees `was killed:`
  `stock_notification_display`. The `finish()` description blanking for
  `Background process`/`Background agent` is preserved.
- `toolDiff.ts` (88) → `build_edit_diff_lines` (single and multi-edit with
  `···` separators and continuous numbering; multi-edit rows carry
  always-present `oldNo`/`newNo` keys per the TS spread-then-assign),
  `build_write_content`, `tool_file_path`. Arg JSON is parsed with serde
  (lone-surrogate escapes diverge as declared for `parseNotifyUserArgs`).
- `workspaceFolders.ts` (15) → `workspace_folders`.
- `api/daemon/sliceEquality.ts` (20) → `shallow_equal_record`,
  `shallow_equal_array` (Object.keys semantics incl. string/array boxing;
  `===` on values, identity unobservable across the boundary).
- `lib/formatDuration.ts` (14) → `format_duration_lib_units` (floor-based
  `s`/`m`/`h` composition with caller units).

Bindings: a second hand-written block in `lib.rs` (JSON exports +
`RowMemoNative`/`WorkspaceGroupMemoNative` napi classes) and a second
wrapper block in `index.cjs`. A `rust-anything refresh` would revert both
(grep for `RowMemoNative` and `wrapRowMemo` to confirm survival).

Tests: `client.rs::ts_parity_tests_2` (15 tests) ports the suites named in
its header; plus a 123-check bun smoke (TS vs Rust wrapper) covering these
files end to end. The `lib-logic.test.ts` parseDiff/toolDiff fixtures are
included in both.

With part 2, every runtime line of `packages/app-core/src/client/` (2649
lines incl. `types.ts`/`index.ts`) has a Rust counterpart or an explicitly
declared equivalent above.

## Tool-result parsers, cronSchedule, api/errors (part 3)

Next pure closure, all in `client.rs`:

- `lib/textElements.ts` → `text_attributes_units` (name-char classes
  `[\w-]` / `[a-z_]`), `first_delimited_text`.
- `lib/parseSwarmResult.ts` → `parse_swarm_result` (+ `parse_counts`,
  `parse_subagents` with the TS stack semantics: only depth-0 frames emit,
  nested frames are consumed and discarded; `<subagent` requires a non-word
  next char). Attr unescaping keeps the TS replaceAll order
  (`&quot;`/`&lt;`/`&gt;` before `&amp;`).
- `lib/parseTaskToolResult.ts` → `parse_task_fields` (exported fields as
  ordered pairs), `parse_task_list_result`, `parse_task_output_result`,
  `parse_task_stop_result`. The `FIELD_LINE` value `.*` terminator rule is
  preserved (a `\r` in the value defeats the field match and lands in the
  previous field's continuation).
- `lib/parseCronToolResult.ts` → `parse_cron_create_result`,
  `parse_cron_delete_result` (`\S+` backtracks to leave the final dot),
  `parse_cron_list_result` (count must equal the number of complete jobs).
- `lib/parseWaitForResult.ts` → `parse_wait_for_result` (trailing
  `[wait_warning]` peel, finished/extras/still-running section validation
  incl. the blank-line-before rule and the no-following-bracket rule for
  still-running, `[output]` preview cut at later validated sections,
  samples capped at `min(3, runningCount)` with JS slice truncation).
  `Number(string)` is approximated by `js_number_from_units`
  (trim, Infinity forms, 0x/0b/0o, decimal; other JS-only forms → NaN).
- `lib/cronSchedule.ts` → `humanize_cron_schedule` / `cron_schedule_text`
  taking a `Translator` closure. At the napi boundary vue-i18n is replaced
  by a template map: the JS wrapper renders every `tools.cron.schedule.*`
  key with brace-sentinel params to recover templates, and Rust substitutes
  `{n}`/`{minute}`/`{time}`/`{day}`/`{date}`/`{month}` (single pass;
  unknown placeholders stay literal). The date is composed through the
  `dateMD` template (the zh form `9月19日` comes from the template, not a
  hardcoded join). Missing keys fall back to the key string, matching
  vue-i18n's missing-key return apart from interpolation of any braces in
  the key itself (none exist).
- `api/errors.ts` → predicates and helpers over plain Values
  (`is_daemon_api_error`, `is_daemon_network_error`, `is_daemon_timeout_error`,
  `is_file_too_large_error`, `is_page_token_mismatch_error`,
  `is_session_stale_error`, `is_session_occupied_error`,
  `worktree_remove_failure`, `session_occupied_holder_client`,
  `session_occupied_holder_display_name`), the 15 error-code constants, and
  the three constructors as data builders (`daemon_api_error`,
  `daemon_network_error`, `file_too_large_error`). **Named divergence:**
  the `instanceof` branches of the predicates and the Error class identity
  itself have no Value-domain counterpart — predicates implement the TS
  duck-typing branches (which is also what they reduce to for any value
  that crossed JSON/wire), and the JS wrapper defines real `Error`
  subclasses assigning the native-built fields, so `instanceof` works
  within the wrapper world. DaemonNetworkError's `cause` is assigned after
  `super()` on real instances exactly as in TS.

Bindings: a third hand-written block in `lib.rs` and a third wrapper block
in `index.cjs` (grep `formatDurationLib`/`wrapRowMemo`/`cronTemplatesFor`
to confirm survival after any refresh).

Tests: `client.rs::ts_parity_tests_3` (7 tests) + a 163-check bun smoke
against the real TS modules (incl. en/zh cronSchedule through the real
i18n, the WaitFor fixtures from `parseWaitForResult.test.ts`, and
cross-world predicate checks on wrapper-constructed errors).

## Path helpers, agent result body, eventReducer (part 4)

- `lib/workspacePathInput.ts` → `is_workspace_path_input`,
  `expand_workspace_path_tilde`, `is_windows_path`,
  `parse_workspace_path_input`, `join_workspace_path_candidate`,
  `current_validated_workspace_path` (all on UTF-16 units; the
  `//`-not-`///` UNC forward-slash rule, drive/root lengths, trailing
  separator stripping, and parent/base splitting mirror the TS).
- Path micro-helpers → `path_basename` (`lib/pathBasename.ts`),
  `path_dirname` (`lib/pathDirname.ts`), `is_absolute_local_path`,
  `path_relative_to` (case-insensitive compare slices the *original* string
  by the lowercased prefix length, bug-for-bug with the TS), `native_path`,
  `normalize_relative_path`, `resolve_local_path`, `resolve_relative_path`
  (UNC/drive/root handling with the TS regex order: UNC, then leading `/`,
  then drive), `workspace_root_key` (`lib/rootKey.ts`), `file_url_path`
  (`lib/fileUrlPath.ts`: WHATWG file-URL subset — preprocessing, authority
  split, host branch backslash conversion, `decodeURIComponent` semantics
  with strict UTF-8, drive-letter strip only on the local branch), and
  `strip_surrounding_quotes`.
- `lib/parseAgentToolResult.ts` → `agent_result_body` (note the passthrough
  branch returns the raw chunks untouched when there is no header line).
- `api/daemon/eventReducer.ts` → `create_initial_state`,
  `is_model_turn_error_notice`, `build_agent_error_notice`,
  `reduce_app_event`, over plain Values. The state containers are deep-cloned
  instead of the TS shallow record copies (values identical; aliasing is the
  standing Value-domain divergence). Session merge semantics
  (model/usage/messageCount/pullRequest fallbacks, pendingInteraction
  clearing rules, externalOwner conditional spread) mirror the TS switch.
  `ReduceContext.t` crosses as a template map (same sentinel recovery as
  cronSchedule; the default context is the identity translator, and missing
  templates fall back to the key). The `logWarn` side effect for unhandled
  `event.*` frames is replicated in the JS wrapper.
- `lib/log.ts` is console/`window.kimiDesktop` glue with no portable logic;
  it is replicated verbatim in the JS wrapper block (grep `logForward`).
- `isPlaceholderSessionUsage` (the one `mappers.ts` function this closure
  needs) is ported; `mappers.ts` itself remains deferred.

Bindings: a fourth hand-written block in `lib.rs` and `index.cjs` (grep
`logForward` and `reduceTemplatesFor` to confirm survival after a refresh).

Tests: `client.rs::ts_parity_tests_4` (5 tests) + a 108-check bun smoke
against the TS modules (path helper tables, workspace-path parsing,
agentResultBody variants, and reducer scenarios incl. idle-clearing,
placeholder-usage preservation, dedupe, and unknown-event warnings).

## toolText + activitySummary (part 5)

- `node_modules/partial-json` (the `OBJ` allow bit only, as used by
  `parsePartialArg`) is ported in `parse_partial_json_obj`: tolerant object
  recovery with the original's exact failure points (unterminated numbers at
  EOF are `Partial`, dropping their key; unterminated strings throw `Partial`
  unless inside a value slot, where the object accumulator returns what it
  has; the number fallback cuts at the last `e` of the *whole input*,
  bug-for-bug). Numbers go through f64 like JS `JSON.parse`.
- `lib/toolText.ts` → `tool_label`, `tool_summary`, `activity_tool_summary`,
  `tool_chip`, `computer_use_arg_fields`, `computer_use_tool_name`,
  `parse_partial_arg`. All `Translator` calls cross as a template dictionary
  recovered in the JS wrapper (sentinel rendering, including vue-i18n plural
  recovery: the wrapper renders count=1 (sentinel), count=987654321 and
  count=0 forms and reassembles `one | other` / `=0 zero | one | other`
  templates; Rust `interpolate_template` implements the matching plural
  selection — explicit `=N` first, then 0/1/other). `urlHost` is a WHATWG
  subset (scheme/authority/path-segment; invalid hosts take the TS catch
  branch of stripping `http(s)://`).
- `lib/activitySummary.ts` → `summarize_activity` / `summarize_live` over
  plain Values with a `ClauseProvider` closure trait on the Rust side.
  **Named divergence:** providers are JS closures and cannot cross napi; the
  JS wrapper forwards only provider *kinds* (grouping preserved, custom
  clause text from `done`/`doing`/`tail`/`detail` not reproduced on the
  wrapper path). The core raises `TypeError` when a kind in the aggregate
  has a provider without `done`, mirroring the TS's unchecked call.
  `current` in `summarizeLive` is `null` (not undefined) when absent.
  The one production provider (`browserClauseProvider` in app-components,
  with its browser-digest machinery) is a separate app-components closure
  and is not part of this port.

Bindings: a fifth hand-written block in `lib.rs` (plus plural-aware
`interpolate_template` shared with the cron/reducer templates) and a fifth
wrapper block in `index.cjs` (grep `TOOL_TEXT_TEMPLATE_KEYS` and
`recoverTemplate` to confirm survival after a refresh).

Tests: `client.rs::ts_parity_tests_5` (8 tests) + a 237-check bun smoke
against the real TS modules with real en/zh i18n (toolSummary computer-use
table, cron humanization through toolSummary, activity aggregation/live
scenarios from `activitySummary.test.ts`, partial-arg truncations).

## Session/workspace/model cluster (part 6)

- `lib/sessionWorktree.ts` → classification predicates, `sessionWorktreeCard`,
  `sessionWorkingDirectory`, branch resolution (`defaultWorktreeSourceBranch`,
  `canIncludeLocalChanges`, `resolveWorktreeSource`),
  `buildWorktreeSetupRequest`, `effectiveNewSessionEnvironment`,
  `groupWorktreesByProject`. Null-worktree reads throw in TS (`worktree.path`
  on null); those malformed paths return `TypeError` errors here. Unknown
  failure kinds in the card lookup yield `undefined`, exactly as the TS
  record indexing does. `sessionWorktreeCard`/`resolveWorktreeSource`/
  `defaultWorktreeSourceBranch` return `null` (not undefined) on the empty
  paths, matching their TS signatures.
- `lib/mergeWorkspaces.ts` → `merge_workspaces` (root-key bucketing via the
  ported `workspaceRootKey`, hidden filtering, implicit workspace synthesis,
  count = hasMore===false ? local : max(server, local), implicit-zero skip,
  derived workspaces sorted by root with the localeCompare approximation
  declared in part 2).
- `lib/gitStatusSummary.ts` → `pull_request_display`, `summarize_git_status`
  (display gating of pullRequest/pullRequestError, `Object.keys(entries)`
  change detection).
- `lib/sessionDisplayStatus.ts` → `session_display_status`,
  `open_tab_attention` (approval > question > aborted > unread).
- `lib/sessionEmoji.ts` → `split_session_emoji`, `apply_session_emoji` with a
  hand-written grapheme-cluster subset (RI pairs, Extend/SpacingMark ranges,
  ZWJ chains, Hangul Jamo medial/trailing treated as extend) and
  Emoji_Presentation / Regional_Indicator / Extended_Pictographic range
  tables. Declared divergence: full UAX #29 segmentation and the Unicode
  property tables are approximated (notably some Indic conjuncts and newer
  emoji); `Intl.Segmenter` absence in TS returns `{emoji: null, rest}` for
  every title, which this port does not reproduce.
- `lib/sessionRecency.ts` → `insert_session_by_recency` (string `<` on
  updatedAt is code-unit order).
- `lib/pinnedSessions.ts` → key builders/parser (returns `null` on invalid),
  `reconcile_pinned_order`, `insert_pinned_order_key`, `split_pinned_order`,
  `pin_session_id`, `unpin_session_id`, `partition_by_pinned`, and the two
  drag MIME constants. `parsePinnedEntryKey` returns `null`, matching TS.
- `lib/modelThinking.ts` → availability/default/segments/config conversions
  and the pending-write token protocol. The module-global
  `thinkingWriteSeq` counter becomes a static `AtomicU64` (first token 1).
  Mutating state functions return the mutated record maps through the
  bindings; the JS wrappers copy them back onto the caller's state object.
- `lib/fileTypeIcon.ts` → `file_type_icon` (special filenames, prefix icons
  in table order, extension table; `Object.hasOwn` semantics via table
  membership, so prototype names like `constructor` correctly miss).

Bindings: a sixth hand-written block in `lib.rs`/`index.cjs` (grep
`markThinkingPending` to confirm survival after a refresh).

Tests: `client.rs::ts_parity_tests_6` (10 tests) + a 181-check bun smoke
against the TS modules (worktree classification/card matrix, merge
scenarios, git summary displays, emoji splits incl. ZWJ/skin-tone/keycap,
pinned order ops, thinking-level matrix + pending sequence, icon table).

## Small pure lib batch (part 7)

The remaining small pure-function files of `lib/`, in `client.rs`:

- Formatting/time: `formatTokens` (+ estimate/share), `formatMessageTime`
  (now + local offset injected by the wrapper — the offset is taken at the
  current instant, so dates across a DST transition can differ from the
  TS's per-date local offset), `formatStepMs`, `js_to_fixed` (exact
  integer-arithmetic `toFixed`, ties picking the larger digit like JS).
  `formatZonedDateTime` is Intl locale formatting and stays verbatim JS in
  the wrapper.
- Display helpers: `modelDisplayName`/`subagentEffortSuffix`/
  `providerDisplayName` (managed-provider label via a one-key template),
  `hostDisplayState`/`isHostBlocked`/`hostDisplayName`, `parseReadOutput`,
  `utf8ByteLength`/`applyTaskOutputChunk`/`collapsePrompt`,
  `requestInputTotal`/`requestCacheHitRate`/`requestTps`,
  `buildSecondaryModelPatch`.
- `planUsage`: quota rows, monthly breakdown (round-then-clamp order kept),
  quota/reset labels through the template channel (`Date.now()` injected),
  severity/percent, level gates, `moneyParts` (exact `toFixed(2)`).
- `workspaceOrder`: reconcile (incl. initialRank record form), stable sorts
  (rank maps cross as records; `Map` results are rebuilt by the wrappers),
  `moveInOrder`, recency floor reconcile/build/prune, `currentActivityKeys`
  (the `workspaceIdFor` callback is pre-applied by the wrapper into a
  parallel array).
- `modelSwitchConfirm` + `effortSwitch`: config parsers (localized-string
  validation, rule filtering), rule matching (exact/`*` — no globbing, like
  TS), hint/warning resolution.
- `defaultTools`: enabled checks, `setDefaultToolEnabled` diff application,
  `rebaseDefaultToolsConfig`, `TOWER_MODE_TOOL_NAMES`.
- `permissionMode` pure cores (mode validation, sticky-at computation,
  per-session map decoding); storage glue is JS (safeStorage replicated in
  the wrapper, `STORAGE_KEYS` carries the permission keys this closure
  touches — the full `storage.ts` table remains deferred).
- `searchHighlight` (`escapeHtml`/`escapeRegExp`/`pathSearchKey`/`snippet`/
  `highlightHtml` — the `[\\/]` class construction and the double-backslash
  rewrite order are replicated literally), `sourceMappedText` (replacement
  maps, trim spans, offsets), `sessionRoute` (`encodeURIComponent` subset
  with URIError on lone surrogates; `decodeURIComponent` strict UTF-8),
  `openGroups`, `panelRoots`, followScroll's pure parts.
- `shortcutKeys` (binding parsing, caps; `isApplePlatform` stays a JS
  navigator probe and is passed in), `sessionSearchShortcut` /
  transcriptSearch-find / select-all key predicates.
- `pinnedSectionLayout` numerics, `oauthLoginCards`, `connectIssue`
  (wrapper pre-flattens `Error` instances to plain `{name, message, ...}`
  records because enumerable-only encoding would drop `message`).
- Pending-write protocols for swarm/tower/plan (same AtomicU64 + copy-back
  pattern as `modelThinking`).
- `upgrade`: only `getUpgradeUrl` is native; region caching, probe racing
  and `window.open` orchestration are replicated in JS (module state).
- `faviconInk`: `classifyFaviconPixels` (NaN-propagating channel math like
  TS) and `adaptsToColorScheme` (data-URI + forgiving-base64 + strict
  percent-decoding) are native; canvas sampling and the verdict cache are
  JS.
- `fontMetadata`: `parseFontNames` (sfnt name-table parsing; UTF-16BE
  strict decode like `TextDecoder({fatal:true})`, MacRoman via a generated
  high-byte table, and shift_jis/big5/euc-kr/gb18030 returning empty —
  `TextDecoder` codecs for those are not reproduced, so legacy-encoded
  CJK font names are dropped) and `fontMetadataText` scoring; Blob reads
  stay in JS.
- `bundledFonts` (table + lookups), `BUNDLED_FONTS` exported as data.
- `codeLanguage` (extension/special-filename tables; `png` etc. deliberately
  unmapped, matching TS).
- `providerPresets`: preset table, Kimi endpoint overrides, name cleanup
  (`\p{L}\p{N}` approximated by Rust alphabetic/numeric — Other_Alphabetic
  marks are the known divergence), catalog matching by id/name/host
  (WHATWG host subset: userinfo strip, default-port drop, case fold).
- `providerForm`: key-value line codecs, model rows from config records,
  id derivation, validation error precedence, add/update input builders
  (conditional spreads, `defaultModel: null` reset path), managed-OAuth
  check. `PROVIDER_ID_PATTERN` is also exported as a JS RegExp literal.
- `transcriptSearch` pure core: key predicate, whitespace modes/maps,
  case folding with the supplement table (per-code-point lowering, so no
  final-sigma context — matching the TS), needle pattern construction,
  segment matching (gap separators, `\s+` backtracking, dedup), occurrences.
  `matchSegmentsLazy` is eager on the Rust side (the JS `collectMatchRanges`
  replays the cap logic afterwards) — same results, different laziness.
  DOM collection and CSS highlights are replicated in JS.
- `emojiData`: the 429-entry table is generated from the TS source into a
  Rust const array (regenerate rather than hand-edit); `searchEmojis` and
  `pushRecentEmoji` are native, `EMOJI_ENTRIES`/`EMOJI_GROUPS` exported.

JS-only replicates in `index.cjs` (verbatim logic, no Rust core):
`desktopFlag`, `nativeWorkspaceDrop`, `snapshotSync`, `serverAuth`,
`transcriptStability` (probe + target description), `collectMatchRanges`'s
DOM walk, `setSearchHighlights`/`clearSearchHighlights`,
`nestedScrollerTakesUpwardScroll`, `transcriptSelectAll`'s DOM helpers,
`pointerMovement`'s state machine, `readFontMetadata`'s Blob loop, and the
`upgrade` state machine.

Bindings: seventh hand-written block in `lib.rs`/`index.cjs` (grep
`planUsageTemplatesFor` and `createStabilityProbe` to confirm survival
after a refresh).

Tests: `client.rs::ts_parity_tests_7` (12 tests) + a 151-check bun smoke
against the TS modules (real en i18n for planUsage money/labels, a
constructed TTF name table, provider form build/validate matrix, transcript
search folding/gaps, emoji table equality).

Still deferred after this batch: `uiPreferences` (needs the product
`ui-preferences` module), the rest of `storage.ts`, `transcriptScroll`
(DOM), and the `api/daemon` IO layer (http/ws/client/mappers/wire).

## uiPreferences + product ui-preferences (part 8)

- `packages/product/src/ui-preferences/common/keys.ts` → merge-kind table,
  `UI_PREFERENCE_KEYS`, `ui_preference_definition` (scalar fallback),
  `is_ui_preference_key` (segment pattern), size/DOCUMENT max constants.
- `packages/product/src/ui-preferences/common/ops.ts` →
  `is_plain_preference_object` (typeof-object test; the `$undefined` marker
  object is explicitly excluded), `same_ui_preference_value` (JSON.stringify
  equality; bigint stringify errors propagate like TS), `apply_ui_preference_op`
  (set/unset/add/remove/set_field/unset_field with the TS ok/expected result
  shapes; unknown ops are a TypeError like the TS `result.ok` deref).
- `lib/uiPreferences.ts` → `ui_preference_write_ops` (scalar short-circuit,
  set/map diffs, >50-op collapse to `set`, set-merge verification by replay)
  and the `UiPreferencesState` machine as a stateless core over a state
  record: bind (cache/outbox seeding), write (supersede + outbox + local
  apply), takeQueued/settle/requeue (inflight accounting, skipped-while-
  pending revision tracking), applySnapshot (queued replay), applyEvent
  (ignored/behind/applied), fallBackToLocal. Op-set membership (superseded /
  settled) uses JSON-value equality in place of TS object identity — the
  standing Value-domain approximation, observable only for two distinct but
  identical ops. Storage side effects are returned as ordered actions
  (cacheSet/cacheRemove/outboxSet/outboxRemove) and executed by the JS
  wrapper through safeStorage before listener notification, in TS order.
  The JS `UiPreferencesState` class owns the record + listener sets;
  `uiPreferences` singleton and `followUiPreferences` are wrapper JS.
  `UI_PREFERENCE_KEYS`/`UI_PREFERENCE_DEFINITIONS`/`UI_PREFERENCE_KEY_PATTERN`
  are exported as literal data in the wrapper.

Bindings: eighth hand-written block in `lib.rs`/`index.cjs` (grep
`UiPreferencesState` to confirm survival after a refresh).

Tests: `client.rs::ts_parity_tests_8` (3 tests) + a 15-check bun smoke whose
centerpiece is a full state-machine scenario (bind/write/take/event-pending/
settle-stale/snapshot/imported/fallback) run against both implementations
with separate in-memory localStorage stubs, comparing the outcome log, the
listener firing sequence, and final storage contents.

## storage.ts (part 9)

`lib/storage.ts` is split along its existing seam: pure decoders/parsers are
native, and the PREF binding orchestration (which threads the
`uiPreferences` singleton and safeStorage) is replicated in the JS wrapper
in the same shape as the TS.

Native cores (`client.rs`, part 13):

- Preference decoders: `decode_string_list` (string filter),
  `decode_boolean`, `decode_one_of`, `decode_recency_floor` (arrays count as
  objects with index keys, exactly like the TS `typeof` check + entries),
  `decode_pinned_order` (ws:/session: filter).
- Unread store: `load_unread` (JSON parse with the array-index quirk,
  only `true` values kept) and `merge_unread` (truthy sets, falsy deletes).
- Browser tab title: `normalize_browser_tab_title_segments` (dedupe +
  defaults completion), `parse_browser_tab_title_segments`,
  `format_browser_tab_title_mode`.
- `load_name_overrides_by_id` (string-valued entries only, array index
  quirk included).
- `migrate_workspace_local_overrides` core: root-key → id mapping (first
  wins, via the ported `workspaceRootKey`), hidden-id union with dedupe,
  name-override remapping; returns migrated flags so the wrapper performs
  the legacy-key removals and re-saves in TS order.
- Draft keys: `composer_session_scope` + the four draft key builders.

JS wrapper (`index.cjs`, part 9): the full `STORAGE_KEYS` table (replacing
the partial part-7 export; `locale` is `kimi-locale` from app-i18n
constants), `safeGetJson`, the `PREF` binding table with the onboarded
legacy-string codecs, `readLegacyPreference`/`readPreference`/
`writeLegacyPreference`/`writePreference` routing through the
`uiPreferences` singleton, its module-load `onChange` legacy-mirror
subscription, `legacyUiPreferenceValues`, all load/save pairs, and the
migration orchestration. Storage itself is the part-7 safeStorage
replication (guarded `localStorage`).

Bindings: ninth hand-written block in `lib.rs`/`index.cjs` (grep
`migrateWorkspaceLocalOverrides` to confirm survival after a refresh).

Tests: `client.rs::ts_parity_tests_9` (5 tests) + a 7-check bun smoke that
runs an end-to-end storage scenario (defaults, round-trips, unread merges
and quirks, tab-title normalization, legacy migration) against both
implementations with separate in-memory storage stubs and compares the
outcome log and final storage contents byte-for-byte, plus full
`STORAGE_KEYS` equality.

## api/daemon mappers + hostRouting (part 10)

`api/daemon/wire.ts` is types-only (no runtime code; accounted for here).
`api/daemon/mappers.ts` is ported in full into `client.rs`:

- Session/worktree mapping: external-owner extraction (metadata
  `external_lock`, finite-pid gate, empty display name → undefined),
  `toAppSession` (activity-derived busy/mainTurnActive, interrupted →
  cancelled, empty workspace_id → undefined, parent_session_id from
  metadata, pullRequest null-coalescing, conditional externalOwner/worktree
  spreads), session worktree setup/steps/failure/held-prompt mapping,
  setup-request both directions, action segments, retry body.
- Worktree inventory: list/risk/inspection/lookup (lookup returns `null`),
  created-worktree, removal check, listing/managed forms.
- Git: branches, delete-session result (conditional worktree block),
  status entry (imperative conditional assignments in TS order),
  batch results, pull-request single/batch (details-object status/error
  copying).
- Workspace/host/model/provider/catalog/config direct mappings, including
  config providers record building and the promptOptimizer/advisor
  conditional sub-objects.
- Content: prompt content both directions (image sources incl.
  session_media rename, unknown passthrough `{type:'unknown', raw}`,
  unrecognized types → undefined exactly like the TS fall-through),
  held prompts.
- Interactions: ended/requested event construction (outcome default
  `cancelled`, response feedback/label optional chaining, toolCallId
  fallback to interaction id), question answers both ways, approval
  response.
- Tasks/fs/rating/agent-state: session task state derivation
  (running/outcome/lost), fs entry, rating offer/report, agent state.
- Goal snapshot parsing: camel/snake fallback chains, finite-number
  record readers, nullable budget numbers, upcoming-goals filtering.
- Capability/plugin/mcp: install progress, status, summary/capabilities/
  info (spread order), marketplace locale block remapping
  (`default_locale` → `defaultLocale`, snake→camel sub-fields), locator
  and auth-begin shapes.
- `toAppEvent`: the legacy `session`/`workspace`/`config`/`invalidated`
  envelopes plus all `event.*` envelopes (session created activity
  coercion, archived/restored/deleted session-id resolution, workspace
  CRUD, meta patch title/lastPrompt precedence, config changedFields
  camel-then-snake, model-catalog flatMap filtering, capability install
  confirmation merge, hosts array gate, session work_changed with the
  `__global__` fallback and external-owner null/object/undefined tri-state,
  ui_preferences revision/changed validation), unknown fallback carrying
  the raw wire. `wireEventSessionId` (`'session' in wire` precedence).

Error conventions: required-array reads (`.map` sites) and null-dereference
reads raise `TypeError`s mirroring the TS throw sites (convert-null and
cannot-read classes); optional/`?? []` sites default instead.

`api/hostRouting.ts`: the `ROUTES` table (213 entries, generated into a
Rust const from the TS source — regenerate rather than hand-edit) and
`routeForMethod`/`isRoutedMethod` are native. `HostRouter` itself is an
async routing class over live `DaemonKimiWebApi` objects (Proxy dispatch,
promise lookups with in-flight dedupe, stream fan-out with per-host
connection lifecycle, custom route handlers), so it is replicated in JS in
`index.cjs` (types stripped), delegating the route table to native.

Bindings: tenth hand-written block in `lib.rs`/`index.cjs` (grep
`HostRouter` and `routeTable` to confirm survival after a refresh).

Tests: `client.rs::ts_parity_tests_10` (6 tests) + a 52-check bun smoke:
field-for-field mapper fixtures for every function, the full `toAppEvent`
envelope matrix, and a scripted HostRouter scenario against fake
local/remote clients (host refresh, unknown-session lookup, workspace
routing, fork owner recording, null-owner batch fan-out, sessionSync
fire-and-forget lookup, event fan-out with rewrite + hostId tagging,
dispose) comparing call logs and outcomes between the TS class and the
wrapper.

## transcriptScroll pure cores + api/config + queues (part 11)

- `transcriptScroll/heights.ts` → `HistoryHeights` (Fenwick tree with the
  TS's exact index arithmetic, including that `set` beyond the built tree
  range does not extend the tree — `top` then reads the stale tree, bug-
  compatible) as a napi class.
- `transcriptScroll/layoutModel.ts` → `RowHeightCache` (LRU touch/evict)
  and `LayoutModel` (row records shared with the cache by reference in TS;
  here the cache is an `Arc<Mutex<..>>` shared between cache and model
  natives, and `measure` writes measured records back into the cache) as
  napi classes, with `sharedRowHeightCache` as a process-wide Arc. Learned
  bucket ratios, contribution drop/relearn, freshness by width/fontScale/
  rev, environment/scope resets, and render ranges (overscan/window/tail/
  protected) mirror the TS. JS wrapper classes delegate and convert
  `Set` protected keys to arrays.
- `transcriptScroll/anchor.ts`: `sameAnchorPath` is native (with JS falsy
  semantics for the `!a || !b` guard); `resolvedExactly` and
  `createDomAnchors` (pick/resolve/pathOf over the markdown-owned-children
  rules) are replicated in JS.
- `transcriptScroll/intent.ts`: `isUnexpectedScroll` is native;
  `isScrollbarPointer` and `readScrollIntent` are JS (they read DOM event
  geometry and call the already-wrapped nested-scroller/key helpers).
- `transcriptScroll/scrollController.ts`: `createDomScrollAdapter` and
  `createScrollController` are replicated in JS (the controller is a
  closure state machine over the adapter interface + injected observers/
  frame scheduler; defaults use ResizeObserver/MutationObserver/rAF).
  Constants FOLLOW_THRESHOLD/SCROLL_ANIMATION_MS/HOLD_MS exported.
- `api/daemon/backgroundRequests.ts`: `BackgroundRequestQueue` replicated
  in JS (concurrency-2 drain, AbortSignal wiring, dispose rejection).
- `api/daemon/superagentWs.ts`: `SuperAgentSocket` replicated in JS
  (bearer subprotocol from the credential store, snapshot/attention/
  unavailable frame routing with the 40423 default, heartbeat, exponential
  reconnect backoff capped at 30s).
- `api/config.ts`: `buildRestUrl` (string concat) and
  `buildWsUrl`/`buildSuperAgentWsUrl` (URL parse subset: scheme validation,
  authority presence, protocol swap https→wss else ws; the origin path is
  retained because TS concatenates before parsing) are native.
- `api/types.ts` runtime exports: `GOAL_OBJECTIVE_MAX_LENGTH`,
  `BUSINESS_WORKSPACE_DISABLED_ERROR_CODE`, `MANAGED_KIMI_CODE_PROVIDER_ID`
  constants (wrapper literals) and `is_business_membership_revoked_code`
  (native). Everything else in types.ts is type-only.

Bindings: eleventh hand-written block in `lib.rs`/`index.cjs` (grep
`LayoutModelNative` and `createScrollController` to confirm survival after
a refresh).

Tests: `client.rs::ts_parity_tests_11` (5 tests) + an 11-check bun smoke:
Fenwick operations, LRU eviction, a LayoutModel exercise (measure/learn/
refresh/shared-cache/scope/range), anchor/intent predicates, config URLs,
business codes, the request queue's concurrency/abort/dispose sequence,
SuperAgentSocket against a stubbed WebSocket (protocols, frame routing,
unavailable default code), and a full ScrollController scenario against a
fake adapter + manual frame clock (sync, user scroll-up anchoring, smooth
navigate, snapshot/restore, writes/changes logs).

## Daemon IO layer: http/ws pure cores + transport classes (part 12)

- `api/daemon/http.ts` pure helpers are native: `buildQueryString`
  (URLSearchParams semantics — set-vs-append positioning and
  x-www-form-urlencoded byte encoding), `isErrorEnvelope`,
  `traceRequestHeaders` (Authorization masking), `createRequestId`
  (ULID-style base32 over injected now/random bytes, including the
  fractional-index `"undefined"` quirk), `responsePreviewText` (500-unit
  preview), `checkAuthStatus`, and the auth/timeout constants.
  `DaemonHttpClient` itself (fetch/XHR transport, envelope handling,
  background queueing, tracer reporting, blob streaming limits) is
  replicated in JS in `index.cjs`, delegating those helpers and the
  batch-3 error classes. One correction landed here: the wrapper
  `DaemonNetworkError` now preserves the original `cause` object instead
  of the marker-encoded copy.
- `api/daemon/ws.ts`: `DaemonEventSocket` is replicated in JS (connection
  lifecycle, subscribe/watch registries, response routing, task-output
  offsets via native `utf8ByteLength`, subscribe-retry backoff state
  machine, stale-socket watchdog, reconnect). Native pure helpers:
  `subscribeRetryDelay`, `isPermanentSubscribeFailure` (40001/40401/40930),
  `reconnectDelay`, `taskOutputKey`, `isConversationFrameType` /
  `CONVERSATION_FRAME_TYPES` (the latter binding already existed from the
  conversation batch; the first data binding attempt collided and was
  removed in favor of it).
- `api/daemon/client.ts`: the pure helpers are native —
  `fromWireManagedWorkspace`, `fromWireManagedError`,
  `safeExportFileName` (RFC 5987 `filename*` decoding with strict UTF-8,
  quoted/plain filename forms, traversal/length/non-zip rejection),
  `errorTraceMetadata` (typeof-based errorName for non-objects),
  `toWireProviderFields`, `toWireProviderModel`,
  `toProviderRefreshResult`, `isTextLikeMime`, `toWireHostDefinition`.
  The `DaemonKimiWebApi` class (~2700 lines of HTTP method bodies over
  the http/ws clients and mappers) is **deferred to the next batch** —
  it is transport orchestration with injected dependencies, in the same
  category as the already-replicated HostRouter/client classes, and will
  be ported as a JS replicate over the native mappers/helpers rather than
  as native code. `createKimiWebApi` (the factory) goes with it.
- `contracts.ts` runtime values used here: `noopTracer` is exported as a
  plain `{}` from the wrapper.

Bindings: twelfth hand-written block in `lib.rs`/`index.cjs` (grep
`DaemonHttpClient` and `DaemonEventSocket` to confirm survival after a
refresh).

Tests: `client.rs::ts_parity_tests_12` (5 tests) + a 6-check bun smoke:
query-string/envelope/request-id unit checks, a full `DaemonHttpClient`
scenario against a stubbed `fetch` (envelope success, 401 auth hook,
network/parse failures with error-field scrubbing, 204, allowCodes,
getBlob limits and error-envelope short-circuit, postZip success/invalid/
api-error, postForm success/parse-failure, putText; comparing fetch call
shapes and tracer sequences), and a `DaemonEventSocket` scenario against
a stubbed WebSocket (bearer subprotocol, subscribe/watch flows, frame
routing incl. conversation gating, ping/pong, task-output offsets,
subscribe retry at 250 ms and permanent-failure suppression, close).

## DaemonKimiWebApi + createKimiWebApi (part 13)

`api/daemon/client.ts`'s `DaemonKimiWebApi` class (~2700 lines of method
bodies) is replicated in JS in `index.cjs`, delegating every wire mapping
to the native mappers from part 10 and every pure helper to the part-12
natives. The replication covers, in TS order: health/meta (with the
experimental beta/features conditional spreads), remote-control device
CRUD, session listing (workspace-cursor hosts suppression, pagination
fields), session CRUD/profile updates (agent_config assembly),
rating report/evaluate, file-history changes/content/warnings with
background defaults, archive/restore/reload/takeover/delete (worktree
outcome passthrough), worktree actions, batch archive/restore, feedback
(+attachment upload via FormData), agent turns/context items, session
export (desktop-flag retry on validation-failed 40001, filename
sanitizing), prompt submit/steer (tracer key events with
errorTraceMetadata on failure), abort/cancel/compact/undo/title/fork/btw/
close/predict flows, interaction responses, tool catalog, skills (uiMode
scope filtering, activation body), capabilities, plugins + marketplace,
MCP servers/auth (locator conversion, cwd query), the fs suite
(list/read/search/suggest/grep), git status/pull-request (incl. batch and
postWithDetails), file download URLs, workspaces, hosts (connect/test/
copy-providers), fs home/mkdir, models/providers/catalog (add/update via
the native field converters, refresh results), config get/set (key map
with promptOptimizer/advisor sub-object conversion), host text file
read/write (40409 → empty revision-null result, size cap, fatal UTF-8
decode, NUL binary rejection, SHA-256 revision via `crypto.subtle`),
auth/OAuth (login start validation-failed fallback to bare body, poll,
cancel, logout reason, usage/userinfo), managed workspaces
(personal/business targets, error kind passthrough), OAuth region probe
(5s race with abort), client-config reads, ui-preferences get/patch/
import, spec/tower/goal-queue/hello-world/plan/optimize/operations,
plugin commands, session import, workspace dirs/git branches, the full
worktree lifecycle (create/list/remove/inspect/lookup/enclosing-root,
slow-timeout refresh/removal), MCP server CRUD/test/inspect, cron tasks,
SuperAgent tickets/policy/evaluations/sources + socket connect, file
upload/download/media, host file content (text-like MIME branch,
base64 via FileReader), and `connectEvents` wiring (wire events mapped
through `toAppEvent`/`wireEventSessionId`, interaction mapping, agent
feed frame fan-out to state/usage/goal/todos handlers, task list/task/
output routing, connection wrapper).

`createKimiWebApi(deps)` is replicated alongside: local client with
`includeHosts`, per-host proxy clients under
`{origin}/api/v1/hosts/{hostId}/proxy`, composed through the wrapper
`HostRouter` from part 10.

No new native code in this batch (all wire shaping already landed in
parts 10/12), so there is no `ts_parity_tests_13` module; verification is
the bun smoke below, consistent with the other JS-replication batches.

Tests: a 3-check bun smoke with stubbed `fetch` and stubbed `WebSocket`:
(1) a DaemonKimiWebApi scenario (health/meta mapping, session listing
query shapes, create with worktree+agent_config, prompt tracer events
and failure metadata, fork, desktop export retry, workspace/host
listing, OAuth region, host text read text/binary branches, 404 error
shape) comparing mapped results, fetch call shapes, and tracer sequences;
(2) `createKimiWebApi` + HostRouter integration (listHosts refresh,
workspace host recording, unknown-session lookup routed to the remote
proxy origin); (3) `connectEvents` wiring (event/interaction/agent/goal
frames mapped to handler calls with session metadata).

## Remaining small files: picker/submenu/models-fetch/rc/browser/font prefs/composables (part 14)

Inventory first: of the unported surface found by diffing TS exports
against the wrapper's export list, this batch closes the small-file tail.
Still remaining after this batch: `quickModelMenu.ts` / `nativeMenu.ts`
(type-only interfaces, no runtime exports), the desktop consumption side,
and `contracts.ts` InjectionKey symbols (see below).

Native cores (`client.rs`, part 17):

- `workspacePicker.filterWorkspaces` (hostText callback pre-applied by the
  wrapper into per-workspace parallel arrays; pathSearchKey matching).
- `submenuPlacement.resolveSubmenuPlacement` (room/flip arithmetic).
- `providerModelsFetch` pure parts: `defaultModelsBaseUrl`,
  `buildModelsUrlCandidates` (version-segment, compat-suffix stripping,
  dedupe), `buildModelsRequestHeaders` (anthropic/google/bearer shapes),
  `parseModelsResponseBody` (data/models entry shapes, models/ prefix
  strip, owned_by string gate, id dedupe + locale sort; returns `null` on
  parse/shape failure per the null-return convention).
- `rcDevices` location helpers: `isRcLocation`, `readDeviceIdFromLocation`
  (strict decodeURIComponent segment), `stripRcDevicePrefix`, `deviceUrl`
  (encodeURIComponent subset), `withRcQuery` (rc/from carry-over with
  URLSearchParams set/toString semantics). `readRcDeviceId`'s
  sessionStorage side effect stays in the JS wrapper.
- `placeholderHtml`/`placeholderText` (`<kbd>` pair scanning with
  escapeHtml reuse; unclosed tags stay literal).
- `browserReference`: `browserCaptureBindingId`, `isBrowserReferenceId`
  (1–128 char id alphabet), `parseBrowserReference`, `parseBrowserCapture`
  (full validation: ISO-Z timestamp round-trip via civil-date conversion,
  URL protocol allowlist subset, attribute name allowlist + size budgets,
  locator/framePath rules, screenshot crop-within-viewport), and
  `removedBrowserCaptureBindings` (Map-order dedupe by binding id).
- product `cacheHint`: `evaluateCacheHint` (all nine skip reasons in TS
  order) and `formatIdleDuration`. The zod schemas
  (`cacheHintModelRuleSchema`/`cacheHintConfigSchema`) are built in the
  wrapper with `require('zod')` when resolvable, else exported `null`.
- `defaultFontFamilies` pure parts: `fontFamilyKind`,
  `parseFontFamilyList` (quote stripping + case-insensitive dedupe),
  `resolvePrimaryFontFamilies` (renders callback pre-evaluated by the
  wrapper into parallel latin/cjk flag arrays).
- `useFontPrefs` pure core: targets/follows, `fontModes`,
  `defaultFontMode`, `defaultFontPrefs`, `kimiCodeFontFamilies`,
  `systemFontKeyword`, `isGenericFontFamily`, `sanitizeFontPrefs`
  (family sanitizing with generic-break, size clamping — batch smoke
  caught and fixed a clamp-order bug — mode resolution incl. the
  follow-default rule), `effectiveFontPrefs`, `quoteFontFamily`,
  `fontCssVars`. Constants (FONT_TARGETS/FOLLOWS/SIZE bounds/
  FAMILIES_MAX/DEFAULT_FONT_MODE) are wrapper literals.
- `useLocalFonts.filterFontFamilies` (trimmed lowercase substring).
- `notifyUser.parseNotifyUserArgs` was already ported in an earlier
  batch (duplicate definition in this batch's draft was removed at
  compile time; the earlier port is the live one and was re-verified by
  this batch's smoke).

JS wrappers (`index.cjs`, part 14):

- `providerModelsFetch` orchestration: web impl (fetch + AbortSignal
  timeout), desktop bridge impl (window bridge guards), default impl,
  and `fetchProviderModels` candidate loop (auth/http/parse/timeout/
  network/notFound kinds).
- `rcDevices.readRcDeviceId` (sessionStorage), `rcDevicesApi` (fetch
  wrappers + `RcDevicesFetchError` class), `clipboard.copyTextToClipboard`
  (desktop bridge → navigator.clipboard → legacy execCommand copy, all
  guarded), `riveInputs` (find/fire/set over injected rive objects) and
  `rivePlayback.bindRivePlayback` (visibility/intersection sinks with
  defaults), `bootStage.BOOT_STAGES`, `readSystemFontFamilies`
  (getComputedStyle + canvas probe renders).
- Vue composables replicated with minimal `{value}` ref shims (module
  state, immediate-apply sync, storage writes mirror the TS):
  `useAppearance` (color scheme/font scale with legacy px migration/
  mermaid flag, meta theme-color pinning), `useIsDark` (dataset +
  matchMedia + MutationObserver, guarded), `useFontPrefs` (storage load/
  sanitize, DOM apply with bundled-font loading, storage-event reload),
  `useLocalFonts` (queryLocalFonts state machine, representatives/search
  name maps, permission-gated ensure), `useSessionMentions`,
  `useSidebarTabs`, `useContextInspector` (storage-seeded boolean refs).
  Declared divergence: vue's `readonly()`/`watch()` reactivity is not
  reproduced — returned refs are plain mutable `{value}` objects shared
  module-wide, and applies run synchronously at start/setter time.

Also verified this batch: every runtime export of `api/index.ts` is
present on the wrapper (DaemonKimiWebApi, createKimiWebApi,
DaemonHttpClient + auth codes, DaemonEventSocket, SuperAgentSocket,
mappers subset, eventReducer subset, sliceEquality, config builders,
errors incl. FS_/SESSION_/WORKTREE_ codes and predicates, types
constants). `contracts.ts` InjectionKey symbols (`ResolveImageKey` etc.)
are not yet exported by the wrapper — they are identity tokens for
vue inject() consumers on the TS side; wrapping them would need
symbol-identity-compatible exports, deferred with the desktop
consumption side.

Bindings: fourteenth hand-written block in `lib.rs`/`index.cjs` (grep
`filterWorkspaces` and `useFontPrefs` to confirm survival after a
refresh). No new generated tables in this batch.

Tests: `client.rs::ts_parity_tests_14` (6 tests: workspace/submenu,
provider models, rc/placeholder, browser reference, cache hint, font
prefs incl. the size-clamp regression) + a 23-check bun smoke (picker
with hostText, submenu placements, models fetch scenarios against fake
impls covering ok/auth/http/timeout/network/parse/notFound, rc location
helpers, placeholder escaping, browser capture accept/reject matrix,
all cache-hint reasons, font prefs sanitize/effective/css-vars,
notify args, rive inputs/playback with fake sinks, clipboard in the
no-DOM environment, rcDevicesApi against stub fetch, appearance and
font-prefs composable scenarios against seeded in-memory storage
comparing final storage contents, filterFontFamilies).

## contracts symbols + slashCommands + worktreeDiskReminder (part 15)

Export audit first: statically extracting every runtime export reachable
from `packages/app-core/src/index.ts` (following `export *` barrels) and
diffing against the wrapper's export list showed exactly nine missing
names — the reactive-contract InjectionKey symbols. A full-file audit
additionally surfaced the unported `lib/slashCommands.ts` surface and
the unexported `worktreeDiskReminder` helpers / `TASK_OUTPUT_STREAM_MAX_CHARS`
constant.

- `contracts.ts`: all nine Symbol keys (`HistoryStateKey`,
  `TranscriptScrollKey`, `ResolveImageKey`, `OpenSidebarBrowserUrlKey`,
  `OpenLocalHtmlFileKey`, `OpenFileLinkKey`, `OpenSessionLinkKey`,
  `OpenHtmlFileInPanelKey`, `OpenMarkdownImageKey`) are exported from the
  wrapper as `Symbol(...)` with identical descriptions. Symbol identity is
  module-local (wrapper consumers share the wrapper's instances), which
  matches the within-module contract of the TS keys. `noopTracer` was
  already exported in part 12.
- `lib/slashCommands.ts` (574 lines): pure helpers are native —
  `normalizeSlashAlias`, `modeCommandFor`, `parseSlash`,
  `matchSlashItem` (exact → skill:-prefixed → bare-skill resolution),
  `stripSkillPrefix`, `skillIdentity`, `defaultSkillPath`,
  `skillRefMatches`, `skillSourceKind`, `skillDirectoryName` (empty input
  → undefined; smoke caught a missing length guard), `skillCommandArgs`,
  `buildSlashItems` (builtin tower/plan/swarm/goal gating, plugin items,
  skill items with always-present keys), `formatSkillSourceLabel`
  (template pre-resolved by the wrapper). The `SLASH_COMMANDS` table (53
  entries) is generated into a Rust const by `.tmp/gen_slash.py` and into
  JS literals (`SLASH_COMMANDS`, `SLASH_COMMAND_ALIASES`,
  `MODE_COMMANDS`) by `.tmp/gen_slash_js.py` — regenerate, never hand-edit.
  `analyzeLeadingSlashCommand` is replicated in JS over the native
  source-mapped-text helpers. The Fuse/pinyin search (`matchRanges`,
  `filterCommandMatches`, `filterCommands`, plus the internal
  pinyin-unit/span-mapping machinery) is replicated in JS using the
  package dependencies `fuse.js` ^7.5.0 and `pinyin-pro` ^3.28.2 (both
  declared in app-core's package.json) resolved via `require` at load;
  when unresolvable, `filterCommandMatches` throws an explicit
  unavailable-runtime error instead of silently degrading.
- product `skill-menu` `sortSkillsForMenu`: native (source ranks,
  main-project-folder detection by longest matching prefix, folder/name
  locale ordering); the `toEntry` callback is pre-applied by the wrapper.
- `lib/worktreeDiskReminder.ts`: level/threshold arithmetic native
  (`worktreeDiskReminderLevel` null-return convention,
  `shouldRemindWorktreeDisk`, `nextWorktreeDiskRemindedLevel`) plus the
  two byte constants and `TASK_OUTPUT_STREAM_MAX_CHARS` as wrapper
  literals.
- `quickModelMenu.ts` / `nativeMenu.ts` verified type-only (interfaces
  and type aliases, no runtime exports) — accounted for, nothing to port.

Bindings: fifteenth hand-written block in `lib.rs`/`index.cjs` (grep
`normalizeSlashAlias` and `HistoryStateKey` to confirm survival after a
refresh). One typo fix landed in the appended binding block
(`formatSkillSourceLabel` napi attribute bracket).

Tests: `client.rs::ts_parity_tests_15` (4 tests) + a 16-check bun smoke:
table deep-equality vs TS, symbol descriptions, slash pure helpers,
matchSlashItem resolution order, buildSlashItems variants,
analyzeLeadingSlashCommand (mode commands, noArgs rejection, alias
canonicalization), matchRanges (literal/subsequence/pinyin),
filterCommands ranking incl. skill-vs-builtin ordering and pinyin desc
search, sortSkillsForMenu ordering, worktree disk levels.

Addendum (same batch, from the export audit): lib/purePreview.ts (isPurePreviewFile, isOfficeDocumentPath) is native in client.rs with bindings/wrappers and ts_parity_tests_15b; after this addendum the all-files runtime-export audit is clean (reachable missing: none; all-files missing: none). Note: a shell heredoc mishap briefly corrupted the heads of lib.rs/client.rs/index.cjs during this addendum; all three heads were reconstructed (panic_message helper, module/import block, native require + comment) and verified by full cargo check/test + bun load + replay.

## product session-rating + client-configs + consumer audit (part 16)

Consumer audit first: diffing every `@moonshot-ai/app-core` subpath
named import across `apps/` + `packages/` (492 import sites) against the
wrapper, then intersecting with TS *runtime* exports (most hits are
type-only `App*` names), shows zero consumer-used runtime gaps; the
all-files app-core runtime audit from part 15 also stays empty. The
remaining unported surface was the product package's session-rating and
client-configs subpackages.

Native cores (`client.rs`, part 19):

- Survey gates: `evaluateSurveyGate` / `evaluateLongContextArm` with the
  shared/model/warmup/pacing/sampled/global-cooldown cascade in TS order.
  The long-context mount roll is drawn lazily: the wrapper consults the
  internal `longContextRollReachable` pre-check (everything before the
  draw in TS order) and only then calls `drawMountRoll()`.
- `withDefaults` / `resolveSurveyPopupConfig` (override spread with
  `model_overrides` stripped). `resolveSurveyPopupConfig` reproduces the
  TS throw when a kfc model id is set but `model_overrides` is
  missing/null (engine's catch turns that into "no offer" — caught by
  the smoke scenario and matched exactly).
- `isSurveyTurnOrigin` (user/skill_activation/plugin_command/
  shell_command classification, undefined for unknown shapes),
  `buildSurveyEventProperties` (core + environment spread + config_*
  fields in TS key order).
- Upgrade policy semver subset: strict `valid()` parsing (optional
  leading `v`, no leading zeros, prerelease/build rules, normalized
  output form) and full `lt()` precedence including prerelease
  identifier comparison; `minimumVersion` and `isUpgradeRequired`.
- oauth dependencies pulled in by the above: `KIMI_REGION_PROFILES`
  table (both regions, all eight fields), `kimiRegionProfile`,
  `isManagedKimiCodeBaseUrl` (URL origin+pathname normalization subset:
  scheme/host lowercasing, trailing-slash trim; default-port/query/
  fragment normalization not reproduced — declared subset). `kfcModelIdOf`
  is a 3-line JS composition over it.

JS replicates (`index.cjs`, part 16): `surveyPopupConfigSchema` and
`clientUpgradePolicySchema` built with zod when resolvable (else `null`,
same convention as cacheHint); `surveyEventDefinitions` as
`{context:'none', meta}` literals matching `defineTelemetryEvent`'s
return shape; `SurveyTurnCounter` + the durable `mountSurveyTurnCounter`
(history state machine verbatim; agent-core-v2 event classes loaded
lazily, throwing at use when unavailable); `SessionRatingLedger`
(registration/report/detach/prune semantics); the rating engine
(`mountSessionRating` — observe/recover/evaluate/end with sticky
sampling, roll-consumed model tracking, ledger registration, cooldown
writes); `SurveyPopupConfigFeed` + cloud feed + get/peek/isFresh/reset;
`ratingCooldownFile` (zod-or-shim state schema); shared-node
`readJsonFile`/`writeJsonFile`/`writeJsonFileSync` (atomic temp-file
writes over caller-supplied zod schemas); `ClientConfigClient`
(memory+disk cache with TTL, fetch envelope validation); and
`SessionRatingHost` (verbatim session/agent wiring over dynamically
required agent-core-v2 service tokens; throws at construction when the
package is unresolvable). Constants (`RATING_REPORT_*`,
`RATING_COOLDOWN_FILE_NAME`, `CLIENT_CONFIGS_PATH`,
`RESOURCE_CONFIGS_PATH`, `CLIENT_UPGRADE_POLICY_CONFIG_NAME`,
`SESSION_RATING_PREVIEW_ENV`, `SURVEY_POPUP_CONFIG_REFRESH_INTERVAL_MS`,
`DEFAULT_KIMI_CODE_BASE_URL`, `GLOBAL_KIMI_CODE_BASE_URL`) are wrapper
literals. Declared divergences: agent-core-v2 is loaded dynamically
(bun/node workspace resolution), schemas degrade to `null`/shims
without zod, and the URL normalization is the subset described above.

Bindings: sixteenth hand-written block in `lib.rs`/`index.cjs` (grep
`evaluateSurveyGate` to confirm survival after a refresh).

Tests: `client.rs::ts_parity_tests_16` (4 tests: gate matrix, config
merge + throw case, turn origin + event properties, semver/region/
managed-url) + a 12-check bun smoke: gate verdicts across arms,
schema parses (field filtering, model_overrides pruning, upgrade
policy transform), semver lt matrix incl. prerelease ordering, region
profiles deep-equal vs oauth TS, managed-url/kfc cases, turn-origin
matrix + counter sequence/invalidate, event properties vs TS,
ledger lifecycle with fake clock, a full engine scenario (turn facts →
offer → respond events → cooldown writes), config feed cold-refresh
behavior, cooldown file roundtrip in a temp dir, ClientConfigClient
against stub fetch with disk cache, and json-file roundtrips.

## oauth leaf slices + runtime-shared (part 17)

Scope boundary: the full oauth package (device flow, managers, toolkit,
google/open-platform providers, custom registry — 191 remaining runtime
exports) is a separate auth subsystem and is explicitly out of this
port's boundary. This batch ports the leaf/pure slices that ported code
depends on or that are dependency-free, in oauth + runtime-shared.

Native cores (`client.rs`, part 20):

- `redactString` — sequential three-pattern scanner mirroring the TS
  regex passes (bearer header, key=value pairs, cookie line): JS `\b`
  word-boundary semantics (a boundary exists after `-`, so
  `x-authorization:` still matches), `\s*[:=]\s*` separators, value runs
  stopping at whitespace/quotes/backtick, cookie values running to EOL.
- Token state: `classifyToken` (missing/valid/revoked with conditional
  reasonCode), `revokedTombstone`, `tokenToWire`/`tokenFromWire`
  (snake_case wire mapping with `?? ''` / numeric-or-0 defaults and the
  non-empty revoked_reason_code gate).
- API error extraction: `extractApiErrorCode` (nested error.code →
  direct code → string error) and `extractApiErrorMessage` (direct keys
  → string error → nested keys → recursive `errors` array), with
  trim-and-nonempty string field semantics.
- `formatDuration` (d/h/m/s composition), `isManagedKimiCode`,
  `kimiCdnContentUrl` (leading-slash strip), `parseModelProtocol`.
- Region resolution: `resolveKimiRegionFromParts` (env host → configured
  host → default-slot key → marker → default; host normalization is
  trim + trailing-slash strip against the two profile oauthHosts),
  `detectKimiRegionFromLocalSignals` (CN/uninformative timezone sets,
  Etc/GMT-offset and signed/alpha-offset patterns, zh locale votes,
  confident matrix), `kimiCodeEnvOAuthHost`/`kimiCodeEnvBaseUrl`.
- `cacheBreakpointMarks` (internal): computes tail/stable breakpoint
  decisions (cacheable block types, keep-existing on stable) over
  JSON contents; the wrapper writes the shared `CACHE_CONTROL` object
  back onto the original blocks, preserving TS object identity.

JS replicates (`index.cjs`, part 17): runtime-shared constants
(endpoints, `CACHE_CONTROL`, `CACHEABLE_BLOCK_TYPES`) and
`errorMessage`; `applyCacheBreakpoints` composition;
`readResponseBodyWithLimit` (content-length preflight + incremental
stream read with byte cap); `readApiErrorDetails`/`readApiErrorMessage`
over the native extractors + redactor (401 revoked-membership message
substitution); the oauth error class hierarchy verbatim
(`OAuthError`…`OAuthWorkspaceSwitchError` with cause/status/token
fields, `BusinessMembershipRevokedError`, `describeManagedOAuthFailure`,
membership/workspace-disabled constants — the error code constant and
`isBusinessMembershipRevokedCode` were already exported from earlier
batches); flow/env helpers (`KIMI_CODE_FLOW_CONFIG` built from env at
load, `kimiCodeBaseUrl`, `kimiCodeUsageUrl`, managed-key constants);
region file helpers (`readKimiRegionMarker`, `resolveKimiRegionDetailed`/
`resolveKimiRegion` with default-home resolution, `kimiRegionLoginHosts`,
`resolveKimiRemoteControlAuth` with custom-slot host-pinning rules);
region cache read/write/clear (0600/0700 modes, corrupt-cache clearing);
`decideKimiRegion` and `createKimiRegionResolver` (stat-fingerprint
memoization over auth/marker/cache files); `kimiRegionSchema` via zod
when resolvable; key derivation (`resolveKimiCodeOAuthKey`/
`resolveKimiCodeOAuthRef` — digest via node:crypto SHA-256, identical to
Bun.CryptoHasher output); `identity.ts` verbatim (device-id file,
X-Msh-* headers with ASCII sanitization, custom-header env parsing,
host-identity assertion); `FileTokenStorage` verbatim (atomic
write-to-temp + fsync + rename, name validation).

Bindings: seventeenth hand-written block in `lib.rs`/`index.cjs` (grep
`redactString`). `is_record_value` was promoted to `pub` in client.rs
for the binding (single runtime-shared/oauth `isRecord` export).

Tests: `client.rs::ts_parity_tests_17` (5 tests: redact matrix, token
state/wire, api-error + duration, region-from-parts + signal detection,
cache-breakpoint marks) + a 17-check bun smoke: redact cases incl. the
`\b`-after-hyphen behavior, token/wire roundtrips, api-error extraction
matrix + details against fake responses, duration matrix, region
resolution matrix, remote-control auth + key derivation (digest
equality), signal detection matrix, decideKimiRegion matrix, marker/
cache fs roundtrips in temp dirs, resolver cold-start + cache write,
identity headers with host overrides + device-id persistence, custom
header parsing, FileTokenStorage save/load/list/remove + invalid-name
rejection, cache-breakpoint in-place mutation marks, error class
hierarchy + failure description, shared constants/guards, and
`readResponseBodyWithLimit` against fake streams (preflight and
mid-stream caps).

## oauth fetch helpers + payload parsers (part 18)

Completes the small-file oauth surface around the part-17 leaf slices:
managed endpoint fetching, usage/userinfo/workspaces payload parsing,
provider credential reconciliation, model-alias merging, feedback
submission/upload, and open-platform config application.

Native cores (`client.rs`, part 21):

- `declaredProviderCredential` / `reconcileProviderCredentialUpdate`
  (inline/env/oauth conflict matrix in TS order; untouched fields fall
  back to existing values, present-but-empty/undefined submitted values
  clear them — smoke caught an absent-vs-undefined branch bug, fixed)
  and `nonEmptyString` (trimmed).
- `mergeRefreshedModelAlias`: user extras (minus `overrides` and
  remote-owned fields) → remote spread → trimmed/deduped capability
  union (existing first) → cloned overrides; owned-field sets are
  wrapper `Set` literals passed as arrays.
- `parseManagedUsagePayload`: quota entries (`used_ratio` via JS
  Number semantics incl. numeric strings, optional `reset_time`), the
  empty-`{}` usages shape for non-record payloads (smoke-caught: no keys
  at all, unlike the all-undefined record shape), and the booster wallet
  parser (BOOSTER type gate, fixed-point cents with the sub-cent → 1
  clamp, int truncation of numeric strings, currency fallback chain
  monthlyLimit → monthlyUsed → USD).
- `parseManagedUserInfoPayload` (null without user_id; string/int field
  defaults; phone country/number both-empty → undefined) and
  `parseManagedWorkspacesPayload` (personal/business discrimination,
  duplicate business/personal rejection, >1 current rejection, roles
  filtering, STATUS_DISABLED handling, nickname fallbacks),
  `buildManagedAccountProfile` (personal rename from nickname,
  active-workspace naming precedence, status line and plan label
  gating), `activeBusinessWorkspaceName`.
- `parseSupportsThinkingType`, `parseThinkEfforts` (support-gated;
  supportEfforts/defaultEffort always-present keys), and
  `capabilitiesForModel` (three-state thinking declaration wins over the
  legacy boolean; tool_use defaults true).

JS replicates (`index.cjs`, part 18): `fetchManagedJson` (abort-timeout
wrapper, custom-header merge order, 401/404 fallbacks, AbortError vs
network error wording); managed-usage/userinfo zod schemas via zod when
resolvable (else `null`) with `fetchManagedUsage`/`fetchManagedUserInfo`
compositions; `fetchChatTitle` (external abort linking, Headers
construction); feedback flows (`postFeedbackJson` with timeout/any
signal composition, code!==0 rejection payloads, submit/update/upload
operations and their timeout constants, upload presign/complete URL
builders and part parsing); workspaces/profile fetch composition
(parallel userinfo+workspaces with error-code precedence);
`GOOGLE_GEMINI_DEFAULT_MODELS` table + provider/model id constants;
`OPEN_PLATFORMS` built over the region profiles, `OpenPlatformApiError`,
`fetchOpenPlatformModels` (google predefined shortcut, models listing
with per-item parsing and the positive-context_length throw),
`filterModelsByPrefix`, and the in-place `applyOpenPlatformConfig` /
`removeOpenPlatformConfig` config mutations over the native alias merge.

Bindings: eighteenth hand-written block in `lib.rs`/`index.cjs` (grep
`declaredProviderCredential`).

Tests: `client.rs::ts_parity_tests_18` (5 tests) + a 12-check bun smoke:
credential conflict matrix + reconciliation fallback/clear semantics,
alias merge (extras/owned/caps/overrides), usage payload matrix
(entries, booster variants incl. wrong-type and zero-amount gates,
fixed-point clamp), userinfo parsing matrix, workspaces parsing
(personal/business/disabled/duplicate/two-current), profile building
and active-name resolution, thinking-capability matrix, fetchManagedJson
family against stub fetchImpls (ok/401/404/network), usage+userinfo
fetch compositions, feedback submit/update/upload flows against stub
fetch (nested id, service rejection, HTTP error), chat-title fetch with
stubbed global fetch, open-platform config apply/remove mutations
(credential replacement preserving hand-written fields, stale model
pruning, default clearing), and models listing (google shortcut shape,
moonshot parsing incl. think_efforts, OpenPlatformApiError fields).

## managed-kimi-code remainder + DPoP + token transaction (part 19)

Closes managed-kimi-code.ts: model fetching/parsing, config
apply/logout/clear/provision, runtime/login auth resolution, plus the
google-ai-plan DPoP helpers and the OAuth token transaction coordinator.

Native cores (`client.rs`, part 22):

- `parseStringArray` (non-empty strings only; empty result → undefined —
  smoke caught the empty-array divergence in the shared helper, fixed
  for all callers incl. think-efforts and reasoning parsing).
- `parseModelReasoning` (internal): missing/non-record reasoning maps to
  the legacy `'no'` state; `none`→`no`, `only`/`both` pass through,
  unknown → undefined; effort list via parseStringArray with a default
  not in `valid` dropped.
- Managed `capabilitiesForModel` variant with `dynamically_loaded_tools`
  (the open-platform namesake from part 18 deliberately excludes it;
  the public `capabilitiesForModel` export keeps open-platform
  semantics, the managed variant is an internal binding used by
  `toManagedModelAlias`).
- `toManagedModelAlias`: upstream-owned alias shape with conditional
  displayName/efforts spreads, protocol passthrough, and the
  anthropic-only `betaApi`/`adaptiveThinking` flags gated on thinking
  capability presence.

JS replicates (`index.cjs`, part 19): `ManagedKimiCodeModelsAuthError`
(message templating by credential kind); `resolveKimiCodeRuntimeAuth` /
`resolveKimiCodeLoginAuth` over the part-17 key/ref helpers;
`fetchManagedKimiCodeModels` (15s timeout signal, 401/402/403 →
auth error class, other failures → plain Error, limited-body JSON parse,
per-item `toModelInfo` with the reasoning/modalities/tools parsing);
`applyManagedKimiCodeConfig` (provider record replacement preserving a
string displayName, stale managed-model pruning, alias merging, forced
thinking from the server three-state declaration, default-model
selection with preserve-existing rules, moonshot search/fetch services);
`applyManagedApiKeyProviderModels` (prefix-scoped catalog refresh);
`applyManagedKimiCodeLogoutConfig` and `clearManagedKimiCodeConfig`
(in-place cleanup with removed-model/service reporting);
`provisionManagedKimiCodeConfig(+AfterLogin)` over caller adapters;
DPoP (`createDpopKey`/`importDpopKey`/`dpopProof` over WebCrypto
ECDSA P-256, `dpopJtiForCode` SHA-256 base64url, `randomDpopJti`);
`OAuthTokenTransaction` verbatim (per-key exclusive lock, refresh-winner
short-circuit responses, save/invalidate effect memory consumed by
`save`/`invalidateFromSdk`, deep-equal current checks via node:util,
track hooks).

Bindings: nineteenth hand-written block in `lib.rs`/`index.cjs` (grep
`toManagedModelAlias`).

Tests: `client.rs::ts_parity_tests_19` (3 tests: string-array, reasoning
parsing incl. dropped defaults, managed capabilities + alias flags) + a
9-check bun smoke: string-array and runtime/login auth resolution
matrix (digest-stable scoped keys), model fetching against stub
fetchImpls (full reasoning/modalities/dynamic-tools parse, 403 apiKey
auth error fields, 500 plain error, malformed payload, bad
limit.context throw), alias construction for anthropic vs plain models,
apply-config scenario (provider/services/defaults/stale pruning),
preserve-default + forced-thinking (only/no), logout and clear outcomes,
api-key provider model merge scoping, provision flow with a fake
adapter, DPoP key creation + proof signature verification against the
public key + reimport equivalence + bad-key rejection, and a token
transaction scenario (refresh winner synthesis without network call,
successful refresh persist, save consumption, invalidate, clearIfCurrent
mismatch).

## oauth device flow (part 20)

`oauth.ts` ported as a pure JS replicate over platform fetch (no new
Rust code this batch, same convention as part 13): `postForm` (https-only
endpoint guard with loopback exemption, URLSearchParams form body,
combined timeout/external abort signals, JSON-parse-tolerant response
capture, connection failures wrapped as `OAuthConnectionError` with the
original cause preserved and fetch-failure message chains deduplicated
across `cause` links), `tokenFromResponse` validation order
(access_token → refresh_token → expires_in numeric gate → expiresAt from
`Date.now()`), `requestDeviceAuthorization` field validation,
`pollDeviceToken` outcome mapping (success only when a string
access_token is present on 200; 5xx throws; pending/slow_down/expired/
denied outcomes with redacted descriptions), and the shared
`postTokenGrantWithRetry` loop behind `refreshAccessToken` (401
business-revoked code → `BusinessMembershipRevokedError`; 401/403/
invalid_grant → `OAuthUnauthorizedError`; 429/5xx retryable with
exponential backoff and injected sleep; network errors retry then
surface the last connection error) and `switchWorkspaceToken`
(empty-businessId guard before any request, personal switches send
empty `business_id`, retryable statuses exhaust into
`OAuthWorkspaceSwitchError` carrying status/oauthError/committed).
`WORKSPACE_SWITCH_GRANT_TYPE` is a wrapper literal.

Bindings: none new (JS-only batch; grep `requestDeviceAuthorization` in
`index.cjs` to confirm survival after a refresh).

Tests: no new Rust tests (no new Rust code). Bun smoke: one deep
scenario (~20 sub-cases compared as a single normalized structure)
against stubbed global fetch with frozen `Date.now` — device
authorization success/missing-field/400-redaction, poll
success/pending/expired/denied/503/unknown, refresh
revoked-code/401/invalid_grant/400 classifications, 429 retry
exhaustion with sleep counting, network-fail-then-success recovery,
missing-refresh-token immediate throw, workspace-switch empty-id guard,
business switch form body capture, 503 exhaustion error fields,
non-HTTPS refusal without any fetch call, loopback http allowance, and
connection-error cause-chain message composition.

## OAuthManager (part 21)

`oauth-manager.ts` ported as a pure JS replicate over injected
deps (no new Rust code; same convention as parts 13/20):
`OAuthManager` with lazy threshold-based refresh (`defaultRefreshThreshold`
exported: max(300s, expiresIn × 0.5) for positive lifetimes), in-flight
refresh coalescing with force-aware piggybacking (a force caller queues
behind a non-force flight instead of accepting its cached result), a
180 s defensive race timeout that leaves the underlying operation
running, exclusive-operation serialization for logout/workspace-switch/
login persistence, post-lock storage re-reads (peer rotation
short-circuit, forced-refresh change detection, logout resurrection
guard), 401 recovery via peer-rotation detection with tombstone
persistence (`revokedTombstone` with business-revoked reason codes),
volatile-token fallback when switch persistence fails
(`OAuthWorkspaceSwitchError` committed=true carrying the switched
token), the device-code login loop (slow_down interval bump, expired
re-request, local deadline, abort-aware waits via `withAbort`),
cross-process file locking (win32 `.winlock` O_EXCL creation with
pid content, mtime staleness reclaim at the refresh-timeout horizon,
renewal touches, backoff retries; POSIX proper-lockfile loaded lazily;
test-only `KIMI_CODE_HOME` fallback when NODE_ENV=test; env kill
switch), and `newInstanceId` (randomUUID). All network/clock/sleep/
storage operations remain injectable exactly as in TS.

Bindings: none new (JS-only batch; grep `OAuthManager` in `index.cjs`).

Tests: no new Rust tests (no new Rust code). Bun smoke: threshold
matrix + instance-id shape, then a deep manager scenario against fake
storage/clock/impls on both TS and wrapper — missing/fresh/zero-expiry
token paths, refresh persist + observer outcomes, revoked tombstone
states (business vs plain), 401 tombstoning, network-error
classification, peer-rotation recovery, concurrent coalescing (single
refresh call), logout, workspace switch success and save-failure
volatile fallback, login pending→slow_down→success with recorded sleep
durations, denied, expired-retry, deadline timeout via clock jumps,
abort during sleep, and the win32 lock-file lifecycle in a temp dir
(sentinel/lock presence during the critical section and cleanup after).

## Google OAuth manager (part 22)

`google-oauth.ts` ported as a pure JS replicate over platform APIs
(no new Rust code): constants (`GOOGLE_AUTH_ENDPOINT`,
`GOOGLE_TOKEN_ENDPOINT`, env-overridable default client id/secret,
`GOOGLE_SCOPES`), the `GoogleOAuthManager` (token load/save/logout/
hasToken over injectable `TokenStorage` with a home-dir-derived
`FileTokenStorage` default; in-flight coalesced
`getValidAccessToken` with the 300 s refresh margin, expired-without-
refresh unauthorized error, refresh-failure fallback to a freshly
re-read Antigravity credential validated against the *current* clock
before persisting, and the final unauthorized error; `refreshToken`
form POST with empty-access_token and invalid-expires_in guards — the
present-but-unusable `expires_in` is rejected rather than coerced to a
NaN expiry); the loopback authorization-code login flow
(`startLoginFlow`: PKCE S256 via SHA-256 base64url — byte-identical to
Bun.CryptoHasher digest('base64url') — random hex state, state-mismatch
requests answered but never settling the flow, error/code exchange
branches with escaped HTML pages, missing-access_token 502 rejection,
token persistence before the success page, 15-minute deadline, abort
listener cleanup); Antigravity credential detection/import (active
account email, expiry_date conversion, stored refresh-token
preservation when the imported file lacks one, persist:false
validation mode, OAuthError wrapping with cause); and
`applyGoogleGeminiConfig` (google-genai provider record by auth type,
capabilities assembled in TS order with thinking appended, alias
writes, thinking defaults with effort fallback `'high'`).

Bindings: none new (JS-only batch; grep `GoogleOAuthManager` in
`index.cjs`).

Tests: no new Rust tests (no new Rust code). Bun smoke against the
real loopback HTTP server with frozen `Date.now` and stubbed token
endpoint — manager scenario (fresh serve, refresh-on-expiry with
request-body capture, expired-no-refresh error, refresh
missing-access-token/invalid-expires_in/HTTP-error throws, Antigravity
detection/import/refresh-preservation in a temp HOME, full login flow:
wrong-state 400 page keeps flow alive, correct-state code exchange
persists and resolves with the success page, auth URL parameters,
error-callback rejection, pre-aborted signal) and
`applyGoogleGeminiConfig` for oauth/api_key shapes plus constants.
Ephemeral loopback ports are normalized in comparisons.

## Google AI Plan (part 23)

`google-ai-plan.ts` ported as a pure JS replicate (no new Rust code):

- Constants (env-overridable client id/secret, endpoints, quota scope,
  scopes list, API base + interactions path) and the three-model
  `GOOGLE_AI_PLAN_MODELS` table; `applyGoogleAIPlanConfig`
  (google-ai-plan provider record with file-oauth ref, alias writes for
  all models with fixed capability list, thinking defaults).
- `FileGoogleAIPlanCredentialStorage`: JSON credential file with
  0700 dir / 0600 file atomic tmp+rename writes, record validation
  (non-empty access/refresh tokens and record-shaped DPoP JWK required;
  corrupt/missing files read as undefined).
- `GoogleAIPlanOAuthManager`: credential load/save/logout,
  `getValidAccessToken` with the 300 s refresh margin;
  `startLoginFlow` loopback server (PKCE S256, hex state, OIDC nonce,
  DPoP key generation up front, state-mismatch requests answered
  without settling, plain-text success page, 15-minute deadline,
  abort/listener cleanup, settled-guarded server close);
  `exchangeCode` (refresh-token presence, quota-scope grant check,
  id_token aud/nonce/expiry validation with 60 s leeway, email/sub
  extraction) followed by an immediate `refreshCredential` round-trip;
  `postToken` DPoP proof loop (per-attempt proofs, `use_dpop_nonce`
  retry adopting the server nonce, `invalid_dpop_proof` retry adopting
  the server Date as iat, invalid_grant/unauthorized_client →
  unauthorized, response token-shape validation, 3-attempt exhaustion).
  Faithfully preserved quirk: when the authenticated callback throws
  (e.g. identity validation), the flow rejects and closes the server
  without ending the HTTP response — under bun's fetch this deadlocks
  that request identically in TS and wrapper (found during smoke; the
  smoke exercises the success exchange path instead).
- `GoogleAIPlanInteractionsClient.stream`: wire request snake_case
  mapping (stream/store defaults, generation config fields), SSE
  line parsing (`data:` unwrapping, raw JSON lines, `[DONE]` skip,
  invalid JSON → Error with cause, non-record payloads dropped),
  `GoogleAIPlanApiError` on HTTP failure, unauthorized when no token.

Bindings: none new (JS-only batch; grep `GoogleAIPlanOAuthManager` in
`index.cjs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (frozen
`Date.now`): constants + apply-config shapes, credential storage
roundtrips incl. corrupt/partial records, manager flows (fresh serve,
DPoP nonce-retry refresh with proof payload capture
htu/htm/nonce/jti, invalid_grant error, no-credential, empty client
id), a full loopback login (wrong-state kept alive, correct-state
exchange + refresh round-trips with a dynamically minted id_token
matching the flow nonce, persisted credential fields, auth URL
parameters), and the interactions client (SSE event extraction across
data:/raw/[DONE] lines, wire body shape, HTTP error class fields,
missing-token unauthorized).

## KimiOAuthToolkit (part 24)

`toolkit.ts` ported as a pure JS replicate over the already-ported
wrapper surfaces (no new Rust code): the `KimiOAuthToolkit` facade —
manager caching keyed by storage-name + normalized oauth host,
per-provider dispatch (kimi-code default slot / google-gemini /
google-ai-plan lazy managers), `status`, the login orchestration
(device login when no token or on unauthorized ensureFresh; provision
retry ladder: revoked-code fast path to device login, forced refresh
then retry, final device-login fallback, all gated on hadToken/
usedDeviceLogin), logout with mutation-queue serialization and
adapter `remove` hook, `ensureFresh`/`getCachedAccessToken`/
`tokenProvider` (business-revoked codes marked non-recoverable),
managed reads (`listWorkspaces`, `getAccountProfile`, `getManagedUsage`,
`getManagedUserInfo`) through `withManagedAccessToken` error mapping via
`describeManagedOAuthFailure`, and `switchWorkspace` (mutation queue,
committed-token warning path, invalid_grant classification against the
live workspace list — missing business → revoked switch error with
`revokedScope: 'target'`, disabled business → workspace-disabled switch
error — provision write guarding against superseded tokens, profile
fetch with warning accumulation). `resolveKimiTokenStorageName` is
replicated verbatim (default slot, `oauth/` prefix strip, plain-name
passthrough, invalid-key throw).

Bindings: none new (JS-only batch; grep `KimiOAuthToolkit` in
`index.cjs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (frozen clock,
in-memory storage, stubbed fetchImpls): storage-name resolution matrix
incl. invalid keys; toolkit scenario (status for all three providers,
cached token, tokenProvider behaviors incl. google empty-token
fallback, managed usage/userinfo/workspaces payloads, login with
provision through a fake adapter, logout with adapter removal, business
workspace switch with provision + profile, manager cache identity) and
the invalid_grant classification (disabled business target →
workspace-disabled switch error fields).

## Custom registry (part 25)

`custom-registry.ts` ported as a pure JS replicate over the
already-ported surfaces (no new Rust code): source-blob parsing
(`readCustomRegistrySource` — apiJson kind + non-empty url + string
apiKey), registry document fetching/validation
(`fetchCustomRegistry`: conditional Authorization/User-Agent headers,
15 s timeout signal composition, `CustomRegistryApiError` with the
redacted API error message, limited-body JSON parse, per-entry skip
with warning instead of aborting, per-model field sanitization incl.
limit flooring and string arrays, and `upgrade` validation — non-object
upgrade, empty target model, non-string migration_markdown (TypeError),
and RFC3339-or-null retirement_at), capability derivation
(`capabilitiesFromCustomEntry` with rich-hint detection and the
`tool_use`-only default), reserved-id guards and messages,
`applyCustomRegistryProvider` (provider record rebuild preserving a
string displayName; `apiKeyEnv` retention only for same-registry records
whose endpoints are unchanged — endpoint moves and oauth-managed
records throw before mutation; stale alias pruning; upgrade target
resolution to `${provider}/${key}` with `{model_from}`/`{model_to}`
substitution and self-target suppression; alias merge via the native
`mergeRefreshedModelAlias`), `removeCustomRegistryProvider`,
`declaredUpgradeTarget`, `credentialEnvHints`,
`removeCustomRegistryEntries` (pre-removal snapshot, same-registry and
surviving-id removal, oauth/reserved protection),
`customRegistryReplacementKeys`, and `applyCustomRegistryEntries`
(pre-flight retained-env validation over the snapshot, rebuild, then
default/defaultProvider restoration with upgrade-target fallback and
thinking clearing when the default dangles).

Bindings: none new (JS-only batch; grep `applyCustomRegistryEntries`
in `index.cjs`).

Tests: no new Rust tests (no new Rust code). Bun smoke: fetch parsing
(valid doc with skipped invalid entries/models and upgrade retained,
503 error class fields, non-record payload throw, warning count),
upgrade validation matrix (four throw shapes), source/reserved/
capabilities/hints/upgrade-target pure matrix, provider apply
(provider record with source blob, displayName preservation, stale
pruning, hand-written alias extras kept, upgrade substitution),
reserved-id and oauth-managed guards, apiKeyEnv retention vs
endpoint-change rejection vs foreign-registry bypass, re-import
semantics (vanished provider removed, previous default restored
through its declared upgrade target, replacement keys), and removal
with default/thinking clearing.

## refreshProviderModels (part 26)

`refreshProviderModels.ts` ported as a pure JS replicate (no new Rust
code): the four-branch refresh orchestrator over an injected host
interface — (1) managed Kimi Code OAuth (declared credential conflict
check, runtime-auth resolution, token via host, `/models` fetch,
selection rebase from a fresh `getConfig`, alias merge + user-alias
preservation + default restoration with always-thinking forcing,
snapshot equality via deep key-sorted JSON with sorted capabilities,
remove+set persistence only on change); (2) open platforms (registry-
source exclusion, declared-credential key resolution incl. env-table
`KIMI_API_KEY` fallback and its oauth conflict, per-fetch deadline
signal composition, prefix filtering, default selection by surviving
alias, credential shape preserved as env-vs-inline on rewrite);
(2.5) managed-endpoint API-key providers (strict managed baseUrl
match, provider conflicts reported except the oauth-carrying managed
slot, models-only merge with `defaultProvider` written back because
the host removal RPC clears it); (3) custom registries grouped by
source URL with credential-candidate fallback ordering, batch-cloned
application, reserved/oauth-collision rejections, vanished-provider
removal, unchanged vs unreported-config-change outcomes, retired
default following its declared `upgrade` target, and dangling-default
clamping with thinking cleanup. `scope: 'oauth'` short-circuits after
branch 1; `providerId` scopes every branch. `OPEN_PLATFORM_FETCH_TIMEOUT_MS`
is a wrapper literal.

Bindings: none new (JS-only batch; grep `refreshProviderModels` in
`index.cjs`).

Tests: no new Rust tests (no new Rust code). Bun smoke with a fake
host (in-memory config store, remove/set call tracking) and stubbed
global fetch: managed changed + unchanged (second run writes nothing),
open-platform changed with prefix filtering and default reselection,
api-key managed branch (env-resolved key refreshes models only,
provider record untouched; conflict and missing-env failures reported
per provider), custom-registry retired-default following (default
moves to the upgrade target, thinking preserved), and oauth-scope
short-circuit.

## Closure audit: app-core + product + oauth + runtime-shared (part 27)

Final export-surface closure for the ported packages. Added the last
two agent-core-v2 telemetry runtime exports consumed by ported code
(`defineAgentTelemetryEvent` → `{context:'agent', meta}`,
`agentTelemetryContextProperties`) alongside the earlier
`defineTelemetryEvent` shape replication, then re-ran the static
runtime-export audit (declaration + named-export extraction, type-only
excluded) over all four packages against the wrapper's export list:

- app-core: 669 runtime exports, 0 missing
- product: 53 runtime exports, 0 missing
- oauth: 199 runtime exports, 0 missing
- runtime-shared: 10 runtime exports, 0 missing

931 runtime exports total, zero gaps. The earlier consumer-side audit
(app-core subpath imports across apps/ + packages/, 492 import sites)
also remains at zero consumer-used runtime gaps.

Declared boundary (unchanged): `agent-core-v2` itself is the engine,
not part of this port surface. Ported code touches it in exactly six
import statements: `defineTelemetryEvent` (now exported with the exact
`{context, meta}` return shape), the survey-turns durable-participant
event classes and session-rating-host service tokens (loaded via lazy
dynamic require in the wrappers, throwing at use when the package is
unresolvable), plus type-only imports. Everything else in
agent-core-v2 (including the rs/ workspace crates' conversation engine
covered by the 1245-case replay) is outside this wrapper's scope.

Bindings: none new (JS-only batch; grep `defineAgentTelemetryEvent`).

Tests: no new Rust tests (no new Rust code). Bun smoke compares both
define* functions and the context-properties constant against the real
agent-core-v2 telemetry module, and cross-checks the part-16 survey
event definitions against `defineTelemetryEvent` output.

## app-ui logic surface (part 28)

Ports the app-ui logic modules (406 lines across 11 files). The 36
`.vue` SFC components exported from `app-ui/src/index.ts` are template
code with no JS-callable logic surface in this CJS wrapper and are
declared out of scope here (their TS-side behavior lives in Vue
templates, not functions); every logic module is covered:

Native cores (`client.rs`, part 23):

- `menuNavigationIndex` (arrow/home/end/tab wrap-around index math,
  empty-count → -1, non-navigation keys → null).
- `computeSelectMenuLayout` (below/above room computation, flip-up
  decision, width clamping against viewport − 2·margin and minWidth,
  left clamping, rounded px strings, conditional maxHeight,
  top/bottom anchoring).

JS replicates (`index.cjs`, part 28):

- `icons.ts`: `IconResolverKey` Symbol('IconResolver') +
  `SIZE_PX` literal.
- `dialogStack.ts`: `{value}` ref shims for open-dialog count,
  plus a getter-backed `topDialogId` computed shim; push/remove match
  TS array-replacement semantics (lastIndexOf removal, count floor 0).
- `menuStack.ts`: count ref shim, `anyMenuOpen` getter, surface
  registry with idempotent release; `trackMenuSurface` uses real vue
  `watch` (flush post + immediate) when given genuine refs
  (`__v_isRef` detection) and falls back to a one-shot sync plus a
  returned handle for `{value}` shims — declared shim divergence,
  same convention as part 14. Note the desktop conversation.rs crate
  consumes `openMenuCount`/`anyMenuOpen` shapes only through TS.
- `useToastTimer`: verbatim pause/resume/dispose timer logic with the
  touch-device +5000 ms extension; `onUnmounted` registered via vue
  when resolvable.
- `useImeComposition`: verbatim composition state machine with the
  100 ms post-end guard, 229 keyCode, window focus listeners.
- `viewportDismiss.subscribeViewportChange` (not in the app-ui index
  exports; included for completeness) and lib `selectMenu`
  `shouldBlockBehindScroll`; `focusMenuContainerItem` replicates over
  the native index math.
- `pointerMovement` continues to be the app-core re-export
  (`ensurePointerTracking`/`isSyntheticPointerMove` from part 7).

Bindings: twenty-eighth hand-written block in `lib.rs`/`index.cjs`
(grep `menuNavigationIndex`).

Tests: `client.rs::ts_parity_tests_28` (2 tests) + an 8-check bun
smoke: navigation index matrix, select-layout cases (fit/flip/
minWidth/maxHeight), scroll-block + focus-container behavior with fake
DOM objects, dialog stack push/remove/count/top, menu-stack scenario
with real vue refs (register/release idempotence, external surfaces,
trackMenuSurface open/close via nextTick), toast timer real-time
expire/pause/resume/zero-duration, IME composition guard matrix,
icon constants/symbol, viewport subscription lifecycle without window.

## telemetry package (part 29)

Ports `packages/telemetry` (1544 lines): privacy redaction, client
queue/scoping, sink enrichment, async transport with disk retry,
system-metrics sampling, bootstrap wiring, and crash handlers.

Native cores (`client.rs`, part 24):

- `isTelemetryPrimitive` (null/undefined/boolean/string/finite-number
  within MAX_SAFE_INTEGER magnitude).
- `normalizeRemote` (git remote → host[/port]/path normalization:
  scp-like `user@host:path` parsing, URL subset parsing with lowercase
  host, default-port elision for http/https/ws/wss/ftp, invalid ports
  (>65535 or non-numeric) failing the whole URL parse into the
  `stripGitSuffix` fallback, leading/trailing slash trim and `.git`
  suffix removal). URL normalization is a declared subset (no
  percent-decoding/idna beyond lowercase).

JS replicates (`index.cjs`, part 29):

- `privacy.ts` verbatim with the real RegExp engine (labeled patterns
  for email/URL/JWT/GitHub/Slack/API-key secrets, Windows path
  redaction, POSIX path redaction preserving the `node_modules/`
  suffix tail) — JS RegExp is byte-identical to the TS patterns, so no
  hand-scanner fidelity risk.
- `TelemetryClient` + `ScopedTelemetryClient` + default-client module
  functions verbatim (sanitization with dropped-key reporting to the
  unexpected-error handler, queue cap 1000 with head truncation, sink
  attach replay with context fill-in respecting per-event overrides,
  scoped context merging, shutdown timeout racing to `flushSync`,
  teardown/reset semantics).
- `EventSink` (context build from env with runtime/platform/arch/os
  probes, region refresh per accept, empty-string primitive skipping,
  threshold-triggered flush, failure requeue unless the transport
  persisted the batch).
- `AsyncTransport` (endpoint resolution, payload build failure →
  silent drop, retry loop over transient errors with abortable
  backoff sleeps, 401 retry without Authorization, abort paths
  persisting to disk and throwing `TelemetryPersistedError`, disk
  save with size cap and mtime-ordered pruning to file/byte budgets,
  `retryDiskEvents` with 7-day expiry, corrupt-file cleanup via
  Bun.file JSONL reads — the TS Bun runtime dependency is mirrored).
- `SystemMetricsCollector` (warmup + interval sampling over injectable
  timers, cpu/memory/loadavg properties, stop-on-sample-error).
- `bootstrap.ts` (`isTelemetryDisabledByEnv` truthy-value set,
  `shouldEnableTelemetry`, `initializeTelemetry` wiring incl. disk
  retry loop capped at 24 runs on injectable timers) and consts.
- `crash.ts` (phase state, rejection ledger with WeakSet + capped
  primitive ring, abort-error filtering, sole-listener rethrow on
  unhandledRejection, monitor-based uncaught tracking).
- `index.ts` facade (`track`, context/model/enabled setters, scoped
  contexts, flush/shutdown with swallowed errors).

Bindings: twenty-ninth hand-written block in `lib.rs`/`index.cjs`
(grep `normalizeRemote`).

Tests: `client.rs::ts_parity_tests_29` (2 tests) + a 9-check bun
smoke: privacy pattern matrix (email/URL/JWT/GitHub PAT/Slack/API key,
Windows + POSIX + node_modules paths), primitive bounds, remote
normalization matrix (scp/URL/ports/git-suffix/invalid ports), client
queue→sink replay with dropped-property reporting, scoped contexts,
disable drops, queue-cap truncation, sink enrichment + region refresh
+ threshold flush + requeue-on-failure, transport flows (wire payload
capture, 401 auth-less retry, 429 backoff exhaustion to disk,
pre-aborted persisted error, 400 disk save, disk retry draining),
system-metrics timer wiring with fake timers, bootstrap env gates,
crash-handler tracking via `uncaughtExceptionMonitor` emits, index
facade end-to-end (model propagation, disable/enable, scoped track),
and payload flattening/server-prefix rules.

## remote-control lock + device client + manager (part 30)

Ports three of the four remote-control files (the 1584-line
`remote-control.ts` core follows in part 31):

- `agent-core-v2/_base/utils/processLiveness.ts` verbatim JS replicate
  (`currentProcessLiveness` win32 named-pipe server with invalidation
  on error/close and self-probe verification; `processStampAlive`
  hostname/safe-integer/finiteness/signalability gates, win32 pipe
  probe, boot-time tolerance, POSIX ps-based zombie/start-time probe).
  This module is the liveness dependency of the lock file below.
- `lock.ts` verbatim: rc.json lock file with nonce-guarded release,
  wx-exclusive creation, stale-holder takeover bounded by
  MAX_ACQUIRE_ATTEMPTS, encoded/decoded snake_case disk shape with
  liveness passthrough, exit-time sync release of held locks,
  pid-scoped forced release, and the already-running error with its
  three-line formatted message.
- `device-client.ts` verbatim: relay session-cookie exchange
  (204 + getSetCookie parsing), cookie/exchange coalescing maps keyed
  by generation+origin+key+refreshToken, 401 cookie-refresh retry,
  device list parsing with strict field validation, rename/deactivate/
  delete requests with URI-encoded ids, cloud error message extraction
  (whitespace-collapsed, 300-char cap), and clear() generation bump +
  abort reset. Relay origin resolution delegates to
  `resolveRemoteControlRelayOrigin` from part 31's module.
- `manager.ts` verbatim XState machine over a dynamically required
  `@moonshot-ai/agent-core-v2/human/xstate2` (off/starting/on/stopping
  with start/stop promise actors, tunnel.exited handling, start
  tracking for disable-during-start races, leaked-lock cleanup on
  disable). `startRemoteControl` is referenced through
  `module.exports` (lands in part 31; throws at use until then) —
  declared interim state. One deliberate deviation: tunnel-close
  subscription is attached once per distinct handle (WeakSet guard)
  instead of per start callback; duplicate `tunnel.exited` sends are
  no-ops in the machine.

Bindings: none new (JS-only batch; grep `acquireRemoteControlLock`).

Tests: no new Rust tests (no new Rust code). Bun smoke: lock lifecycle
in temp dirs (acquire/inspect fields incl. win32 liveness name shape,
second-acquire already-running error with holder pid, wrong-pid
release refusal, release, dead-pid stale takeover, corrupt-file
inspect), liveness stamp matrix (own/dead/invalid pid, pre-boot
timestamp, NaN, foreign hostname), device client against a stubbed
fetchImpl with a real FileTokenStorage seed (exchange cookie capture
and reuse across list/rename/deactivate/delete with wire-call capture,
single exchange for sequential calls, no-login error), and manager
basic lifecycle (initial off status, disable idempotence, close).

## remote-control core (part 31)

`remote-control.ts` (1584 lines) ported as JS replicates over platform
APIs (no new Rust code), completing the remote-control package:

- Pure helpers verbatim: relay-origin resolution (env override with
  trim), device URL building, raw HTTP request parsing (header-block
  cap, request-line grammar, `node:http` header validation, chunk
  slicing), forward-header filtering (blocked set + Connection-token
  expansion + terminal Authorization injection), response rewriting
  (origin-fix script injection after `<head>`, src/href prefixing for
  HTML, asset/session path prefixing for JS/CSS), content-type and
  gzip-acceptability predicates (q-value handling), weak ETag
  generation (SHA-256 hex; Bun.CryptoHasher path preserved) and
  If-None-Match matching, response-header filtering with optional
  cache-validator blocking, and header-line joining.
- `HttpTunnel` verbatim: per-request transfer state, base64 chunk
  validation (alphabet/padding rules), request/retained byte budgets
  with MiB-formatted SyntaxErrors, frame-count cap, abort frames,
  response framing (single-frame vs chunked by size), FIFO pump with
  send-failure termination, and the 400/502/503 error-response mapping
  (budget errors → 503, syntax → 400, other forward failures → 502).
- `requestLocalHttpFetch` verbatim: forwarded-header assembly with
  Host/Accept-Encoding identity overrides, abort/timeout signal
  composition, streaming body read with size cap and retain budget,
  transformable-response rewriting with ETag/304 revalidation,
  Vary negotiation and gzip compression (>=1024B compressible types
  when accepted), and exact response-head reconstruction.
- `RemoteControlClient` + `startRemoteControl` verbatim (credential
  load + lock acquisition with post-lock token-change guard, relay
  websocket connect with protocol-token vs Authorization-header
  fallback, register ack/nak handling, early-frame replay into the
  tunnel, ping/silence watchdog timers, reconnect backoff ladder,
  management open_ws/close_ws/disconnect handling with stream limits,
  socket bridging with close-code sanitization, proxy agent creation
  via the replicated no-proxy matcher + `HttpsProxyAgent` lazy load,
  and i18n messages via lazy `@moonshot-ai/kimi-i18n` require with a
  key-passthrough fallback). The replicated no-proxy matcher and
  proxy-URL resolvers are byte-identical logic to
  agent-core-v2 `_base/utils/proxy.ts`/`proxyEnv.ts` subsets used here;
  full undici/socks agent factories remain in the engine (declared).

Bindings: none new (JS-only batch; grep `startRemoteControl`).

Tests: no new Rust tests (no new Rust code). Bun smoke: pure-helper
matrices (relay origin, URL building, header filtering incl.
Connection-token blocking, rewrite predicates, gzip acceptance
q-values, ETag matching, response-header filtering), rewrite/ETag
outputs, raw-request parsing matrix (valid, target-form, header
validation, malformed lines), HttpTunnel framing against a fake
socket (chunk reassembly, response chunking under small limits,
abort discard, invalid-base64 400), `requestLocalHttpFetch` over a
real loopback HTTP server (HTML rewrite + script injection seen by
the client, 304 revalidation, POST echo with injected Authorization
and dropped Cookie, gzip negotiation round-trip, oversize and retain
-budget errors), and `startRemoteControl` abort-before-ready against
a dead relay port. Ephemeral ports are normalized in comparisons.

## session-import core (part 32)

Ports session-import except the two source readers
(`claude-code.ts` / `rollout.ts`, part 33): `jsonl.ts`, `zstd.ts`,
`archive.ts`, `discover.ts`, `convert.ts`, `render.ts`, `images.ts` —
all as verbatim JS replicates over Bun.file/node fs (no new Rust code).

- `readJsonLines` (CRLF-tolerant streaming line splitter with .zst
  decompression branch) and `zstdDecompressionStream`.
- `isRequestLogLine` (api-request* type gate via prefix scan + JSON
  parse) — the leaf archive's source-copy filter needs before the full
  claude reader lands.
- `saveEffectiveHistory` (content-hash filename over the JSONL lines;
  SHA-256 via node:crypto, byte-identical to Bun.CryptoHasher) and
  `saveSourceCopy` (line-filtered main file, recursive folder copy with
  .jsonl filtering, subagent rollouts, .zst suffix stripping).
- `findSessions` discovery (claude projects head-scan with prompt
  detection excluding control/sidechain/sdk rows, codex rollout walk
  with parent-thread spawned mapping and cycle-safe subagent path
  collection, newest state sqlite selection, mtime-descending sort).
- `render.ts` verbatim: token estimation (ASCII/4 ceiling + non-ASCII
  count), message estimation, image-reference-aware clipping and
  suffix-within-budget binary search, tool call/result/user-event
  rendering, unit grouping (summary + leading unattached merge),
  frame/head/tail construction with scope-dependent turn accounting,
  and the budget selection loop (reserve framing, reverse inclusion,
  single-unit shortening, insufficient-budget errors).
- `convert.ts` verbatim orchestration (validation gates with coded
  errors, source stat sandwich detecting mid-import mutation, fallback
  title via grapheme segmentation clamped at 120, `sourceIssues`
  stat-field mapping, unreliable-result error mapping with IMAGE stage
  promotion). The two source readers are referenced through
  `module.exports` and land in part 33.
- `images.ts` verbatim: strict base64 validation (alphabet, padding,
  canonical-bits round-trip), data-URL parsing with MIME agreement,
  magic-byte format detection (PNG/JPEG/GIF/WebP), attachment writing
  (per-path write serialization, 0700 dir, O_EXCL temp file, hard-link
  publish with copy fallback, existing-file verification with nlink
  migration wait, content-hash reuse), recursive image-node rewriting
  (embedded/path/url/file: classification, metadata vs content
  locations, user_message images/local_images normalization, tool
  arguments passthrough, reference text with U+2028/2029 escaping),
  counters and manifest saving.

Bindings: none new (JS-only batch; grep `findSessions` / `renderHistory`).

Tests: no new Rust tests (no new Rust code). Bun smoke (temp-dir
fixtures): discovery (claude kept, sidechain/control/sdk filtered,
codex parent/child with subagent paths and newest state db), JSONL
reading (CRLF + unterminated tail), render matrix (estimates, full
fit, summary frame with limitations, truncation under small budget,
insufficient-budget and empty-history coded throws), sourceIssues
mapping, archive determinism (same content → same hash filename;
claude source copy strips api-request lines in main file and folder
file), image store (embedded PNG decode+save with counters, URL and
relative-path references, metadata file-node rewrite, second-save
reuse, manifest naming), and convertSession validation-stage failures
(bad source/context/attachment/token-budget codes, missing source file).
Temp paths and the manifest content hash are normalized in comparisons
(manifest bytes embed the temp paths).

## session-import source readers (part 33)

Completes session-import with the two source readers, both verbatim JS
replicates over the part-32 surfaces (no new Rust code):

- `claude-code.ts`: record indexing (lean index rows with block-shape
  summaries), chain selection (leaf walk with cycle detection,
  unresolved-parent accounting, later-parent order interpolation),
  compact-boundary preservation (embedded segment hydration, head/tail
  segment walks, explicit-id preservation, pre-boundary pruning with
  post-summary reinsertion ordering), off-branch tool-result
  supplementation (call-owner ancestry checks, sourceToolAssistantUUID
  pinning), record/step metadata shaping (tool-result payload
  deduplication and binary-payload omission accounting), turn assembly
  (command/interruption classification, queued-command user events,
  pending context turn), title resolution (custom > ai > agent > title
  from globals), and the unchanged-file guards (stat sandwich; the
  reader now satisfies `convertSession`'s claude branch end-to-end,
  verified by the smoke's convert case). `isRequestLogLine` was already
  landed in part 32 for archive's copy filter.
- `rollout.ts`: strict record-shape decoding per context
  (row/metadata/turn_context/compacted/response/event/projection/
  opaque, with INVALID_RECORD_SHAPE failures), two-pass scan with
  SHA-256 fingerprint + bigint stat sandwich (SOURCE_CHANGED),
  session-meta canonicalization (history_base rejection,
  subagent-history ordinal inheritance cutoff), event/response
  mirroring (user-hash matching both directions, queued users,
  duplicate response-id aliasing), rollback handling (boundary
  truncation with turn-owner walk, cross-compaction and inter-agent
  guards), compaction replacement-history selection, sanitize
  (encrypted/binary payload omission accounting), image-key
  fingerprinting for mirror attachment dedup, reasoning
  summary/content/opaque step materialization with event-projection
  fallbacks, retained-event/projection classification, thread-name
  lookup via node:sqlite when a state database path is supplied, and
  the final metadata rewrite + stats assembly.

Bindings: none new (JS-only batch; grep `readClaudeSession` /
`readRolloutSession`).

Tests: no new Rust tests (no new Rust code). Bun smokes: claude reader
(summary shape + full EffectiveHistory deep equality on a chained
fixture with thinking/tool_use/tool_result/api-request skip/invalid
line, plus convertSession end-to-end incl. history file bytes and
source copy), rollout reader (summary + full equality on a
meta/turn_context/message/reasoning/function-call fixture with event
mirroring and token_count omission, convertSession codex end-to-end,
rollback truncation, missing-metadata coded failure).

## app-markdown pure modules (part 34)

Ports the app-markdown logic modules except the DOM-interaction set
(codeScrollbars/codeTooltip/codeWrap/filePathLinks/linkTooltip/
tableSelection/tableWide — part 35) and the `.vue` components
(declared out of scope as in part 28).

Native cores (`client.rs`, part 25):

- `codeFences` (eager array; the wrapper re-yields it as a generator —
  same sequence, materialized up front), `splitDiffFences`
  (diff-fence segmentation with md-tail rules), `splitFrontmatter`
  (opening/closing fence grammar with CRLF handling and empty-frontmatter
  rejection), `markdownRenderPlan` (heavy-text/code thresholds),
  `registeredDomain` (second-level suffix rules, IPv4/IPv6 passthrough),
  `linkUrlParts` (http(s) URL subset parser: userinfo split, lowercase
  host, default-port elision with leading-zero normalization, trailing
  dot handling, leading/domain/trailing partitioning), and
  `listMarkerWidth`.

JS replicates (`index.cjs`, part 34): `inlineMath.ts` fully verbatim
(currency/prose disambiguation automaton: code-span pairing, URL and
raw-HTML range scanning, bracket/paren link-target heuristics,
template-literal shielding, poison/valid-closer flag prefixes, and
the markdown-it rule with its per-state matcher cache);
`frontmatterMetadata` via dynamic `yaml` require (core schema,
scalar-key enforcement, alias limits, display formatting); image-size
registry + pending-source encoding; history-image cache (LRU byte/
count budgets and text-identity invalidation);
`localHtmlFileUrl`/`localFilePreviewPath` over the app-core
`fileUrlPath`; task-list spacing ruler registration;
`copyCodeBlockFallback` (the clipboard write itself reuses the part-17
app-core clipboard, whose desktop-bridge step is a superset of this
package's navigator-only path — declared); code-theme definition
literal with best-effort `stream-diffs/pierre` registration.

`markdownFenceSources`/`markdownTableSources`: markstream-vue is
ESM-only (`import` export condition), so the CJS wrapper cannot
synchronously require it. When resolvable (future ESM contexts) the
wrapper delegates to `getMarkdown(...).parse` exactly as TS; otherwise
it falls back to closed-fence extraction via the native `codeFences`
(fences only — unclosed fences are not extracted, unlike markdown-it)
and line-block table detection (header + delimiter rows with matching
cell counts). Declared divergence.

`streamingLinkAction` replicates the branch logic but calls the
app-composer model helpers (`classifyMentionHref` et al.) through
`module.exports`, which land with the app-composer batch; until then
non-`#` hrefs throw an explicit unavailable error instead of silently
misclassifying. The `#` passthrough branch works today.

Bindings: twenty-fifth hand-written block in `lib.rs`/`index.cjs`
(grep `splitDiffFences`).

Tests: `client.rs::ts_parity_tests_34` (4 tests) + an 11-check bun
smoke: fence/diff-segment/render-plan matrix, frontmatter split +
metadata (yaml) cases, domain/link parts matrix, list marker widths,
local HTML link classification, task-list ruler registration against a
fake markdown-it, inline-math position sweep over ten tricky samples
(currency, code spans, templates, URLs, escapes, CJK amounts), the
markdown-it rule + configureMarkdownIt against a fake state, history
image cache + image-size registry, code-header predicate, and
fence/table source extraction.

## app-markdown DOM modules (part 35)

Completes app-markdown with its seven DOM-interaction modules, all as
verbatim JS replicates (they manipulate live DOM and cannot be lowered
to value-level Rust without changing identity semantics):

- `filePathLinks.ts`: the regex-driven path-link finder verbatim
  (spaced-path scan with lookahead limits, prose-connector splitting
  for "x and y.md" forms, alias resolution, line-suffix parsing),
  including the TS import of app-core's `isAbsoluteLocalPath` resolved
  through this wrapper's existing export.
- `codeWrap.ts`: toggle button lifecycle (Nums before Wrap insertion
  order, WeakMap-cached toggle state/labels, click handling),
  shadow-DOM `applyCodeBlockState` (data-overflow/data-md-nums sync,
  gutter width from line count), copy-tooltip attr, and the pure key
  helpers (`toggleWrapIndex`, `diffWrapKeys`, `pruneWrapKeys`).
  `iconSvg` is referenced through `module.exports` (app-client icons
  land in a later batch; empty-string fallback until then — declared).
- `codeTooltip.ts`: singleton bubble with delayed show, token-px
  caching, menu-open suppression via the part-28 `anyMenuOpen` shim
  (real vue watch when given real refs), pointer/focus handlers.
- `codeScrollbars.ts`: overlay scrollbar tracks with drag/wheel
  handling, ResizeObserver/MutationObserver loops, table fade
  CSS variables, idle-delay parsing, nums-gutter inset — over the
  native `overlayScrollbarThumb` math (part 26) replicating
  app-client's pure thumb computation.
- `tableWide.ts`: wide/restore toggle with actions bar, copy-with-
  feedback (inline SVG icons verbatim; `iconSvg` copy/check glyphs via
  the same exports fallback), layout-event dispatch, clipping-ancestor
  positioning with resize tracking, prune/destroy lifecycle.
- `tableSelection.ts`: cell/column/all pointer selection with drag
  threshold and text-selection escape, keyboard navigation and
  select-all, copy serialization (tsv/csv/markdown/json), structure
  sync annotating header cells, outside-click clearing, prune/destroy.
- `linkTooltip.ts`: anchor resolution (mdLinkHandled/svg/md-container/
  https gates), delayed reveal with domain-emphasized content,
  action buttons (external/sidebar via host callbacks), hover-region
  grace timers (lastPointerPosition + hover-region helpers via
  module.exports, degrading to no-grace when the app-composer/app-core
  helpers are absent — declared), IME-aware Tab trap, focus/escape
  handling, dialog/sheet suppression watches.

Bindings: twenty-sixth hand-written block in `lib.rs`/`index.cjs`
(grep `overlayScrollbarThumb`).

Tests: `client.rs::ts_parity_tests_35` (1 test: thumb math incl.
null cases) + a 6-check bun smoke: overlay thumb matrix and
filePathLinks matrix against the live TS modules; codeWrap pure
helpers + consts + UNSAFE_CSS byte-equality against the TS source
text; table serialization formats against hand-derived expectations
from the TS algorithm (the TS module graph cannot load under plain bun
— vite virtual icon modules and .vue SFCs in its import chain); and
no-document no-op surfaces (tooltip ensures, scrollbars over an empty
fake root, table-wide constants and transition fallback).

## app-composer model layer (part 36)

Ports `packages/app-composer/src/model/*` (12 files) as verbatim JS
replicates over lazy-loaded ProseMirror/micromark (all resolvable
under bun CJS require in this repo; no new Rust code):

- `linkCodec.ts`: wire-component encoding (non-ASCII passthrough,
  reserved chars percent-encoded), link-dest escaping with Windows
  drive preservation and leading-`//` guard, link-text escape/unescape
  pairs (including the rendered-text variant without backslash
  handling), and `decodeURIComponentOrRaw`.
- `wireCodec.ts`: session-link decoding (legacy + current prefixes),
  mention-href classification (skill/session/file/folder with URI
  scheme and Windows-drive exceptions), action path/line/suffix
  extraction, skill mention encode/decode, and serializers for
  mention/attachment/browser-reference/quote/pasted-text including the
  pasted-text wire LRU cache (8 entries), grapheme pill labels, and
  the long-paste thresholds.
- `graphemes.ts`: Intl.Segmenter-backed splitting/truncation.
- `schema.ts`: the ProseMirror schema built lazily on first access
  (getter `composerSchema`; `prosemirror-model` failure throws
  "prosemirror-model unavailable for composer schema" at use, instead
  of at load). DOM specs and leafText serializers match TS byte-for-byte
  in structure.
- `documentCodec.ts` / `commandText.ts`: text↔doc conversion with
  optional mention revival (rawDest preservation when the action path
  differs), WeakMap-cached doc text and normalized text,
  `mayStartWithSlashCommand`.
- `inlineLinks.ts`: micromark-driven link candidates (disabled-syntax
  extension set verbatim), candidate classification into
  mention/attachment/quote/pasted-text/browser-reference, the
  escaped-block-link scanner (quote/pasted-text Int32 close-table),
  bare session URL linking, segment splitting, attachment submit
  rewriting (folder resolution, file/media reindexing), index
  offsetting, strip/degrade/removal, and `submitNormalizedText`.
  This also completes batch 34's `streamingLinkAction`: its
  app-composer helpers now resolve through `module.exports`
  (verified: passthrough/open-external/open-file/swallow matrix
  matches TS).
- `positionMapping.ts`: text-offset ↔ PM-position mapping over
  serialized lengths (WeakMap-cached per node), inline-run offsets,
  skill-mention collection, `extendToTextblock`.
- `quoteBlocks.ts`: blockquote chunk parsing with `from:` source
  headers, comment folding (only when the following chunk is plain,
  via the inline-link parsers), suffix padding, link revival, and the
  `SELECTION_QUOTE_ENABLED` test toggle (module-level via exports).
- `snapshot.ts`: snapshot validation (inline-node shape matrix,
  session-path normalization, node/attachment/char budgets) and
  create/without/merge operations with attachment/reference/capture
  id remapping. Attachment-entry parsing/serialization helpers
  (`parseDraftAttachmentEntry`, `serializableAttachmentEntry`) come
  from features/attachment (part 37); until then `parseComposerSnapshot`
  rejects snapshots carrying attachments and `createComposerSnapshot`
  throws at use — declared interim state.
- `clipboard.ts` / `transactions.ts`: clipboard slice parse/serialize
  (quote degradation with pending-break handling) and insertion
  transaction builders (mention/attachment/quote/text-range) over
  lazy prosemirror-state/history.

Bindings: none new (JS-only batch; grep `serializeMention`).

Tests: no new Rust tests (no new Rust code). Bun smoke (10 checks,
live TS-vs-RS): linkCodec matrix, wireCodec serialize/classify
matrix, grapheme splitting boundaries, inlineLinks parse matrix over
a mixed doc (mention/skill/attachment/quote/file links, submit
rewrite, offsetting, strip/degrade/remove, bare session linking),
quoteBlocks, documentCodec+commandText round-trips with real
ProseMirror docs built per-side, positionMapping full offset/position
sweeps on a mention-bearing doc, clipboard slice round-trip,
transaction builders against a real EditorState, and snapshot
validation cases with empty attachments.

## app-composer features (part 37)

Ports `packages/app-composer/src/features/*` except transcript
(mentionTooltip, part 38) and the shared icons module is covered here
so the package is complete at the logic level:

- `attachment/entry.ts`: draft/clipboard entry parsers (clipboard id
  pattern, thumbnail-url gate, remote-source validation, interrupted
  upload error synthesis), random attId minting, path normalization
  (drive/UNC/root prefix handling with `..` clamping), entry keys,
  serializable projection, recoverability, and the full media-ordinal
  family (next/ensure/reassign/normalize/rebase, browser-screenshot
  exclusion).
- `attachment/target.ts`: attId→attachment resolution (resource
  records first, then file/media ordinal families) and data-attr
  projection.
- `attachment/pill.ts` / `tooltipResolver.ts` / `adopt.ts`: pill DOM
  builders (verbatim; icons via the exports `iconSvg`), the resolver
  registry with token-guarded unset, and editor adoption flow.
- `attachment/inventory.ts`: ordered/active/refcount inventory with
  immer-backed pure operations, the `AttachmentInventoryStep` PM step
  (jsonID registration with duplicate-guard, invert()), plugin
  lifecycle (init/apply/appendTransaction deactivation sweep), and
  the activate/deactivate/reorder/insert transaction builders.
- `attachment/registry.ts`: entry registry plugin with reconcile
  (count-driven refCount sync, inactive-drop with preview callback)
  and upsert/patch commands.
- `attachment/clipboard.ts`: pasted-entry merge (key/attId collision,
  version-differs adoption, media reassign), clipboard payload
  parse/build with slice remapping, browser capture/reference
  re-minting on paste, flavor vault (50-entry LRU with v2 envelopes),
  link-id reminting, and message-copy flavor construction.
- `browser-reference/*`: target naming (role/tag classification with
  accessible-name and visible-text fallbacks), capture time formatting,
  pill + tooltip DOM builders, and the inventory plugin with
  reference/capture step classes (frozen clones, fromJSON validation
  with RangeError shapes), append-transaction pruning, and
  insert/update transactions.
- `mention/*`: icon selection, href decoding, match-span splitting,
  name truncation (extension-preserving), pill builder, selection
  sync, and the skill-activation binding/edit/bubble algorithms.
- `pasted-text/*`, `quote/pill.ts`: pill builders and the ProseMirror
  pasted-text pill update.
- `shared/icons.ts`: the 16-name `iconSvg` transform replicated with
  RAW payloads generated from the on-disk kimi SVGs
  (`packages/app-client/src/icons/kimi/*.svg`) and @iconify-json/ri
  bodies by `.tmp/gen_icons37.py` (generated data, like the emoji
  table). Unknown names return '' (guarded; declared). This also
  resolves batch 35's empty-string icon fallback for overlapping
  names.

Batch 36's interim snapshot restriction is lifted: with
`parseDraftAttachmentEntry`/`serializableAttachmentEntry` now present,
`parseComposerSnapshot`/`createComposerSnapshot` handle attachment
carrying snapshots identically (verified live, including merge
remapping).

Bindings: none new (JS-only batch; grep `parseDraftAttachmentEntry`).

Tests: no new Rust tests (no new Rust code). Bun smoke (10 checks,
live TS-vs-RS): entry parse matrix across both boundaries, path
normalization, ordinal family, target resolution, adopt flow against
a fake editor, immer inventory operations, real PM plugin state
transitions (inventory + registry init counts, activate step,
deactivate step, step JSON), clipboard merge/vault/payload-parse
validation, browser target naming + time, browser step
toJSON/fromJSON incl. RangeError cases, mention match spans and
name truncation, and the skill-activation matrix (pill detection,
edit text, missing pills, bubble text, multi-activation edit).

## app-composer runtime (part 38)

Ports `packages/app-composer/src/runtime/*` (contracts.ts and
textField.ts are type-only modules — nothing to port, declared):

- `editorStateCache.ts` verbatim: 50-entry LRU stash with
  drop listeners (eviction and clear-all notification).
- `editorRegistry.ts` verbatim: view-by-DOM WeakMap, live-editor
  registry with token-guarded unregister, attachment-entry and
  selection watcher sets, menu undo/redo dispatch, node-selection
  dismissal, pasted-text pill updates.
- `composerPlaceholder.ts`: anchor/layout geometry verbatim
  (inline/block lanes, command-argument caret offset), empty-doc
  predicate, overlay builders over app-core's `placeholderHtml`.
- `workModePill.ts`: pill layout math (lane reserves, box) verbatim
  and the pill DOM builder via the exports `iconSvg`.
- `plugins.ts` verbatim: clipboard file detection, trailing-pill
  caret anchor plugin, attachment error decorations (registry and
  lookup variants), leading-slash-command decorations, the clipboard
  DOMSerializer with quote/pasted-text node specs, `writeComposerClipboard`
  (plain/html/flavor writes), and `composerPlugins` assembly
  (history/keymaps/decorations/inventory/browser-reference).
  Module-level plugin/serializer singletons are lazy getters in the
  wrapper (built on first access, same instances thereafter).
- `createEditor.ts` (899 lines) transcribed verbatim: node views
  (browser-reference/mention/attachment/pasted-text/quote), editor
  construction with dispatch transaction bookkeeping (bookmark
  remapping, chrome placeholder/work-mode pill positioning, clipboard
  paste/drop handling incl. session-link pasting and long-paste
  pillification), snapshot/resource-entry management, and the full
  ComposerEditorApi surface. The dev-only `window.__composerEditors`
  registry (`import.meta.env.DEV`) is omitted in this CJS wrapper —
  declared deviation. Editor construction itself is DOM-bound
  (prosemirror-view needs a document), so it is load-verified only;
  no bun-side construction smoke is possible for either implementation.

Bindings: none new (JS-only batch; grep `createComposerEditor`).

Tests: no new Rust tests (no new Rust code). Bun smoke (7 checks):
state-cache LRU eviction/listener semantics live against TS,
placeholder geometry + empty-doc matrix, work-mode layout (hand-derived
expectations — the TS module chain pulls vite `~icons` virtual modules
unavailable under bun), clipboardHasFiles matrix,
`composerPlugins()` construction (plugin counts with/without slash
decorations, live TS-vs-RS), editor-registry watchers and live-editor
token semantics with fake views, and createComposerEditor presence.

## app-composer transcript (part 39)

Ports `packages/app-composer/src/transcript/*`, completing the
app-composer package (ComposerText.vue is a template component,
declared out of scope as in parts 28/34):

- `clipboardBridge.ts` verbatim: 60 s flavor stash (plain-text keyed,
  consumed on take) and clipboard write with legacy textarea fallback.
- `snapshotBlocks.ts` verbatim: snapshot → render-block projection
  (sep/inline/quote blocks, mention/attachment/browser/pasted
  segments, single-attachment-comment annotation flag).
- `selectionClipboard.ts` verbatim: rendered-DOM → PM Slice
  reconstruction (pill class recognition for browser-reference,
  pasted-text, quote, mention, attachment; q-sep folding when no
  snapshot), snapshot slice copying with entry lookup/messageCopy
  fallback, and selection-range pill expansion.
- `mentionTooltipUtils.ts` verbatim: hover-region geometry, bubble
  internal-scroll check, size/progress formatting, pill dataset
  readers (mention/attachment), tooltip pill identity (composer
  owner ids / message turn+file identity), same-pill comparison, and
  selected-media Escape consumption.
- `mentionTooltip.ts` (1248 lines) transcribed verbatim: tip card
  builders (path text with separator breaks, copy buttons with
  feedback timers, attachment/media popovers with preview/upload
  state machines, quote/pasted-text/skill cards) and the
  `startMentionTooltip` runtime (probe cache with TTL/LRU bounds and
  scope invalidation, skill-pill degrade/restore, media popover
  minting lifecycle, selected-media pinning, pointer/focus/keyboard
  handling, entry/selection watchers). DOM-bound paths are
  load-verified only (no document under bun for either implementation).

Bindings: none new (JS-only batch; grep `startMentionTooltip`).

Tests: no new Rust tests (no new Rust code). Bun smoke (5 checks):
mentionTooltipUtils against fake pills (hover geometry, size/progress
formatting, pill readers, identity incl. composer/message owners,
Escape consumption), snapshotRenderBlocks projection matrix live
against TS, clipboardBridge flavor stash with a stubbed
navigator.clipboard, copyComposerSlice over a real PM slice built
from a mixed mention/attachment doc, and builder presence.

## app-client icons registry (part 40)

Ports `packages/app-client/src/icons/icons.ts` (1022 lines): the
244-name icon registry generated from the TS import table by
`.tmp/gen_icons40.py` (generated data, like the emoji table — rerun
the script, never hand-edit):

- RAW svg payloads per icon name: kimi set from the on-disk
  `packages/app-client/src/icons/kimi/*.svg` files; tabler/ri/
  material-icon-theme sets from `@iconify-json` bodies wrapped in a
  reconstructed `<svg xmlns width=24 height=24 viewBox>` shell
  (attribute reconstruction may differ from unplugin-icons' wrapper
  attributes beyond viewBox — declared; bodies are exact).
- `getIcon(name)` returns `{ component: undefined, svg }` — the Vue
  `Component` half comes from unplugin-icons virtual modules and has
  no CJS-wrapper equivalent (declared); `svg` strings are exact.
  Unknown names return undefined, matching TS record indexing.
- `iconSvg(name, size)` replicates the app-client transform
  (strip width/height, inject kw-icon class + size + aria-hidden);
  unknown names return ''.
- `composerIconSvg(name, size)` replicates the app-composer
  shared/icons transform (same sizing plus `>\s+<` collapse) over its
  own 16-name RAW map generated from the same sources. The flat
  wrapper holds one `iconSvg` (app-client semantics); the shared
  `mdIconSvg` helper used by pill builders now resolves
  app-client-first with composer fallback, which matches each
  caller's namespace (e.g. composer's `video` glyph resolves via the
  composer map, app-client's `text-wrap` via its own).

Bindings: none new (generated JS data batch; grep `APP_ICON_RAW`).

Tests: no new Rust tests (no new Rust code). Bun smoke (12 checks):
iconSvg output for kimi/ri/tabler/material-icon-theme samples against
independently computed transforms of the source files/iconify JSON,
default-size behavior, unknown-name handling, getIcon raw payload
equality, composerIconSvg collapsed-transform equality, SIZE_PX, and
pill icon resolution through the fallback chain. (The TS module itself
cannot load under bun — vite `~icons` virtual modules — so
expectations are derived from the source assets directly.)

## app-components logic layer (part 41)

Ports `packages/app-components/src` logic modules (73 files, ~6.4k
lines): the `.vue` components themselves are declared out of scope as
in parts 28/34/39, and `resolveToolRenderer` returns component-name
strings (the TS returns Vue SFC objects, unloadable in this CJS
wrapper — declared divergence; the resolution table is exact).

- `lib/*`: activity summary wrappers over app-core bases with the
  browser clause provider, display-path absolutization, file
  staleness markers/counts, open-in-target storage helpers
  (vue ref singleton), resize steps, tool meta (labels/summary/chip
  over app-core bases + glyph map).
- `admin/*`: time formatting, pagination items; session-admin batch
  runs through the exports `planAdminBatchToast` forwarder (app-client
  batch dependency, declared).
- `settings/*`: default-tools catalog (grouping/labels), font preview
  chrome, plugin error message, webbridge links, terminal preview
  screen painter, font chip origins (useFontFamilyLabel resolves
  app-client `useFontMetadata` through exports, throws at use until
  then).
- `chat/*` pure: toolArgs (partial-arg record, fallback text, path/
  host helpers), ask-user parsing, goal output trimming, select-tools
  parsing, cron contexts, browser pages/tracker, receipts cache,
  retries folding (intent stability, bridges, snapshot failures),
  activity digest + clause provider (done/doing/tail/detail),
  browser tool presentation (args/result parsing incl. TOON decode
  via lazy require, contexts with page tracking, glyphs, approval
  presentation), browser tool view (Fields rest-tracking sections:
  error/request/receipt/shot/candidates/elements/text/tables/page/
  tabs), turn file-path resolution, retry presentation,
  steer-continuation session sets, file context menu state.
- `chatTurnRendering.ts`: turn blocks, streaming tail/parked indices,
  continuation chains, settled daemon ids, fold split/flatten with
  WeakMap caches, markdown export, TOC titles, path-key normalization.
- `composer/*` pure: compact phase, model-menu draft application,
  flyout layout math, search highlighting, capability text, media
  drag primitives, browser-reference anchors/bookmarks.
- `worktree/*`: create presentation (step labels, block views,
  decision/invalid card views), block-run memory LRU, session
  directory display + PR state helpers, delete-list row constant.
- `sidebar/groupScopedProps.ts`: session-scoped record projection
  with structural sharing.
- Composables verbatim over real vue (lazy require): useTurnFileStats
  (generation/queue drain with failure caps), useVideoRailPreview,
  useWideTableToc, useFileStaleness, useHostFailureText,
  useFileTreePosition, useSessionDrag (+pinned/workspace drop
  targets), useAnchoredMenu, useDialogFocus, useComposerMenuScroll,
  useModelMenuScrollbar, useBrowserReferenceDetails,
  useSessionAdminBatch, usePluginCapabilityGuides,
  useSettingsSubpage, useSessionHoverCard, useWorkspaceHoverCard,
  useWorkspaceRename, useHistoryState. app-client composable deps
  resolve through `module.exports` at call time and throw explicitly
  until the app-client batch (declared).

Bindings: none new (JS-only batch; grep `browserToolView`).

Tests: no new Rust tests (no new Rust code). Bun smokes: 13 checks
(live TS-vs-RS for displayPath/openInTarget, admin, catalog, settings
pure, retry presentation, toolArgs/ask/goal/select-tools, browser
pages+tracker, composer helpers, draft flow, worktree presentation,
sidebar scoping; hand-derived expectations for fileStaleness +
chatTurnRendering since their TS chain pulls vite icon virtual
modules via the mention barrel under bun; useTurnFileStats live with
a fake fetcher incl. failure path) plus a browser-domain deep compare
(contexts, views, presentations, glyphs, retry folding, activity
digest + clause provider done/doing/detail) over a four-tool fixture.

## app-client lib + client smalls (part 42)

Ports `packages/app-client/src/lib/*` (35 files) and the small
`client/*` modules plus `contracts.ts`, verbatim JS over lazy
prosemirror/vue and exports-resolved stores (the stores themselves
land in part 43; usage-time resolution keeps load side-effect free):

- lib groups: chat gate verdicts + daemon auth error mapping,
  viewport vars writer, command prompt snapshots, dock metrics/
  pills, draft restore, IME latch (same 100 ms guard semantics as
  app-ui), model capabilities/search/quick-switch, workflow command
  resolution, wrap reorder layout, panel tab drag math, perf busy
  windows + session-open timing, oauth auto-open drivers (web tab
  and desktop bridge), session references rendering, trace module
  (ring buffers with byte budgets, sanitize/redact, rest/ws/client
  traces, HTTP exchange reconstruction, export trace, console
  capture, JSONL export), undo choices, video thumbnails (DOM-bound,
  transcribed), worktree manage rows/progress, browser-reference
  submission payloads, screenshot recovery over the attachment store,
  composer attachments planning + submit payload assembly, the
  attachment store (scoped assets, upload generations, inactive
  resource release), draft lifecycle persistence, message snapshot
  merge/rebind, composer submit decision engine (slash/skill/mode/
  plugin routing), media preview (PhotoSwipe lazy-loaded; CSS imports
  dropped — declared), quote selection geometry and link rewriting,
  open-file attachment preview mime gating.
- client smalls: deps cell (globalThis-keyed deps with lazy API
  proxy, host-routing device API, session/workspace destroy
  notifications), contracts (product tracker, injection keys,
  composer keymap resolver, session intent/plugins-shelf/openers),
  admin batch toast planning, attachments↔content conversion, draft
  promotion, prompt ids, network-retry submit, observation scopes,
  send-failure notifier, session occupancy confirm/retry flows,
  session routing/selection/actions, toast host, task clock, task
  output stream, side-chat drafts, workspace boot orchestration.

Bindings: none new (JS-only batch; grep `createWorkspaceBoot`).

Tests: no new Rust tests (no new Rust code). Bun smoke (12 checks):
live TS-vs-RS for chatGate, dockPills, helloWorld, IME initial state,
model capabilities/search/quick-switch, workflow, wrap reorder,
panel drag, quote-selection pure helpers, worktree manage rows,
attachments↔content, admin toast, draft promotion, promptId shape,
session references, command prompt, trace sanitize/format, submit
retry success/non-network paths; hand-derived expectations for
composerAttachments planning (TS chain pulls vite icon virtual
modules via the attachment barrel under bun) with the refill hash
verified by independent recomputation.

## app-client stores group A + panel (part 43)

Ports `packages/app-client/src/stores/pinia.ts` plus ten stores and
the whole `panel/` directory (7 files), verbatim JS over lazy
pinia/vue with shared conventions recorded in part 42:

- `pinia.ts`: the `clientPinia` singleton as a lazily created
  `createPinia()` behind a defineProperty getter (configurable, so
  the dockHeightPx redefinition class of bug cannot recur).
- Stores replicated via `storeDefine(id, setup)` =
  `require('pinia').defineStore(id, setup)`; each `*Store()` helper
  resolves through the shared clientPinia. Cross-store calls go
  through `module.exports.*Store()`:
  - `effortSwitch`: client-config fetch/parse with failure reset.
  - `pinnedOrder`: order commits with sublist sync to workspaces/
    sessions stores, place/remove/reorder over the reconciled base.
  - `sessionRuntime`: per-session runtime entries, model-pending
    tokens, turn-reason counters, fork-in-flight tracking.
  - `sessions`: recency-sorted session list, active id, pin/unpin
    with pinned-order mirror updates.
  - `agentStates`: per-session/agent state/usage/todos records with
    surgical forget operations.
  - `connection`: connection lifecycle refs, event counts, session
    work-baseline runs with exponential-backoff retry scheduling.
  - `tasks`: per-session task lists, running replacement, shallow-
    equal upserts, cancel/detach commands via the event connection
    with hooks-based failure reporting.
  - `approvals`: approval/question queues with record diffs,
    already-resolved (40902) tolerance, pending action guards,
    answered tracking.
  - `notifications`: preference refs persisted via storage keys,
    Notification permission flow, completion/question/approval
    notification firing with click tracking.
  - `uiPreferences`: server snapshot load with legacy import,
    buffered server events during load, queued-op flush/settle/
    requeue with not-found fallback to local.
- `panel/*`: `panelApiKey` symbol, close-target slicing, side-chat
  close guard with pending lock, the 11-type tab registry
  (singleton/keyed/always policies, title/icon/i18n/restorable),
  and snapshot persistence (per-type payload validators, inline
  content budgets with section stripping, global byte/count
  eviction oldest-first, btw/context/workspace destroy cascades
  with listener sets).

Bindings: none new (JS-only batch; grep `useSessionsStore`).

Tests: no new Rust tests (no new Rust code). Bun smoke (4 checks,
fresh pinia per side): sessions/runtime/agentStates/connection/
tasks/approvals/effortSwitch/pinnedOrder behavior live against TS
stores under real pinia, panel registry titles/icons/keyOf and
close-target slicing, snapshot persistence round-trip over in-memory
storage (validation drops, inline content retention, btw removal
with active-index repair, workspace context lookup), and the
side-chat close guard (confirm-once pending semantics).

## app-client stores group B (part 44)

Ports the remaining 19 files of `packages/app-client/src/stores/*`
verbatim over the part-43 pinia pattern (`storeDefine` +
`*Store()` helpers through the shared `clientPinia`):

- `auth`: managed provider status/user info/membership/workspaces,
  check-auth flight joining with dirty re-run, membership probing
  with silent workspace refresh races, workspace switching with
  epoch guards and warning aggregation, business-membership
  revocation cleanup, connect-issue classification.
- `config`: config load/write queues with generation commits,
  server-meta refresh with legacy local experimental migration
  (restart-feature assembly tracking, beta detach semantics),
  experimental flag/beta toggles, prompt-optimizer/advisor config.
- `files`: file diff loading with preserve/abort sequencing,
  git-status batch + PR hydration with stale-state retention,
  file-tree state per session, workspace path probing, image URL
  resolution, workspace file search with 404 fallback.
- `goal` + `goalQueue`: goal frames/versioning, objective creation
  with plan/goal mode side effects, control/edit paths, creation
  flow across draft/active/backlogged sessions; queue promotion
  state machine (ready checks, confirm gating, cancel/rollback on
  readiness loss).
- `hosts`: snapshot diffs (becameReady/becameDisabled/removed),
  connect flight dedup, provider copy, per-host account loading
  with generation guards, login lifecycle, display-state helpers.
- `mode`: thinking/plan/swarm/tower/goal/spec/hello-world per-session
  maps with storage persistence, cross-mode exclusivity on enable,
  draft-mode mirrors, permission-confirmed swarm toggling.
- `models`: catalog providers (preset filter), per-host model
  catalogs, recent-model history (20-cap, storage-backed), skills
  fetch dedup with invalidation.
- `modelSwitchConfirm`: pending-confirm promise replacement,
  compaction-settle waits with timeout.
- `newSessionEnvironment`: host-bound worktree availability,
  branch fetching with sequence guards, source selection records.
- `permissions`: explicit/sticky/daemon-default resolution layers,
  write stamps reconciliation, session teardown generations with
  capped eviction respecting in-flight submit preparation.
- `prompt`: per-session queues (compact entries, move/remove/
  restore), flush-failure bookkeeping, compaction start grace
  timers, steer chains, optimistic messages, held first prompts.
- `sessionInfo`: folder git-state observations with signature
  resets, batched status + pull-request loading preserving prior
  PR facts, worktree-missing sync, context-summary observation.
- `sessionList`: tombstone sets (archive/delete/restored-recent
  with 500 caps), grouped pagination mapping and draining, flat +
  done session paging with frontier tracking, archive/delete/
  restore flows with workspace backfill, live-usage preserving
  merges, host session removal.
- `sessionRating`: evaluation delay/timeout scheduling, display
  displacement on busy/turn change, shown/select/undo phases with
  report callbacks.
- `sessionViews`: unread maps, session time clock with visibility
  pause/resume, memoized view rows/groups (flat/pinned/desktop/
  mobile), attention aggregation, pinned-entry reconciliation.
- `warnings`: notice normalization/dedup/limit, operation-failure
  notices with network/api/plain-error detail ladders, config
  warning reconciliation, session warning refresh with shown-keys.
- `workspaces`: root-keyed identity, merged views with recency/
  order sorting, pin/hide/order persistence, trust state with
  deduped error notifications, host-removal cascades, session
  group pagination commits, workspace create/save/delete with
  idempotency attempts and 404 name-override fallback, worktree
  project resolution.
- `worktrees`: inventory loading with size backfill, disk-usage
  reminder levels, sequential removal pump, session-removal
  failure recording.

Bindings: none new (JS-only batch; grep `useWorkspacesStore`).

Tests: no new Rust tests (no new Rust code). Bun smoke (1 deep
check, fresh pinia per side): auth guards, goal frames + error
message mapping, hosts snapshot diffs/display state, mode draft
exclusivity, models recent/send-model resolution and host removal,
model-switch confirm replacement + compaction timeout,
newSessionEnvironment detached-host view, permissions draft/default
resolution, prompt queue operations, sessionInfo folder states,
sessionList tombstones + live-usage preserving merge, warnings
dedup/limit/details, worktree removal recording, workspace
selection/root mapping — all live TS-vs-RS under real pinia.

## app-client composables + client large files (part 45)

Ports every remaining file of `packages/app-client/src/composables/*`
(40 files: chatMcpAuthorization, useActivityRunFolding,
useBrowserTabTitle, useCacheHintPreference, useCanaryChannel,
useComposerAutoFocus, useDocumentTitle, useEscInterrupt,
useExternalSessionSync, useFontMetadata, useInlineSlashTrigger,
useIsMobile, useLayoutTransition, useNewSessionEnvironment,
useNotification, usePasteImageAutoMention, useRunningSendMode,
useTerminalFonts, useTurnFolding, useViewportWidth,
useWorkspaceFolderPicker, worktreeProjectPrompt, useConfirmDialog,
useComposerDraft, useInputHistory, useOverlayScrollbar,
useSidebarLayout, useConversations, usePageTitle, usePanelScroll,
usePointerDragSession, useResizable, useSelectionQuoteBubble,
useWorkspaceTrust, useWrapReorderDrag, useWorktrees,
usePanelTabDrag, useAppDialogs, useAttachmentUpload,
useOAuthLoginFlow, useUpdateStatus, useSessionInfo, useSlashMenu,
useTranscriptScroll, useFilePreview, useWorktreeManageDialogs,
useMcpAuthorization, usePlugins, usePanelTabs, useMentionMenu) and
the five large client files (useModelProviderState, useSideChat,
usePromptPipeline, useSessionAdmin, useKimiWebClient), verbatim over
real vue/pinia through `module.exports.*` cross-references.
Two dependency gaps found and closed in this batch:
`client/promptPrediction.ts` (createPromptPrediction) and the
i18n-shared `detect.ts` chain (`detectLocaleNode/Web`, exposed as
`kimiDetectLocale` = app-i18n `detect()`).

Structural adaptations, all declared:

- `useKimiWebClient.ts` module-level body (rawState reactive with
  store-delegating getters/setters, conversation pools, watchers,
  window/document listeners, hook wiring) is built once inside a
  lazy factory (`ensureKimiWebModule`); `useKimiWebClient` and
  `connectEventsIfNeeded` delegate to it. TS Module-load side
  effects therefore happen at first use instead of at require.
  The Vite `import.meta.hot.dispose` hook is represented by an
  undefined-guarded block (HMR-only; `import.meta` is not
  expressible in the CJS bundle).
- Module-level reactive state in useMcpAuthorization/usePlugins
  and the storage-backed singleton refs are lazy singletons
  (`ensure*State`), same pattern as parts 43/44.
- `useTerminalFonts` calls `module.exports.useFontPrefs` when
  present (app-core batch landed) and throws the documented
  unavailable-error otherwise.
- `client/types.ts` is type-only and `composables/index.ts` /
  `client/index.ts` are pure re-export lists; nothing to port.

Bindings: none new (JS-only batch; grep `useKimiWebClient` in
`rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (14 checks):
pure-function matrices live TS-vs-RS (formatDocumentTitle,
workspaceRootBasename, overlayScrollbarThumb, resolveSlashMenuToken,
sessionAdmin query builders/day bounds, notification copies,
plugin row predicates, detectLocale chain in one env), fake-bridge
tracker flows (canary, update incl. skip-version visibility),
confirm dialog settle/checkbox/action/reject flow, esc-interrupt
arming on a fake clock, storage-singleton composable defaults and
toggles, and useKimiWebClient structural construction. 13/14 pass;
the TS side of the structural check cannot load under bun because
its import chain reaches the vite `~icons` virtual module
(`app-composer/src/shared/icons.ts`), a known bun limitation from
part 37 — the RS side constructs cleanly standalone (365 returned
keys; connection=disconnected, activity=idle, chatGateVerdict=
login, onboarded=false, mainView=chat verified by probe).

## migration-legacy + agent-core-v2 config slice (part 46)

Ports all 33 files of `packages/migration-legacy/src/*` (detect,
run-migration orchestration, marker suppression, session index,
source config via smol-toml, stub detection, error log/report,
prompt scope resolution, imported-session writer; sessions/
classify, content-part normalization, translator, turn-structure,
tool-call-display extraction, close-tool-calls, wire/state writers,
subagent migration with task-record synthesis, source listing with
state/metadata merge, migrate-one with debris archival, and the
sessions step with bucket resolution; steps/config with provider/
model/hook gating and sibling-on-conflict writes, steps/mcp,
steps/plans, steps/skills, steps/user-history), verbatim over
node:fs/promises, zod and smol-toml through `module.exports.*`.

The config step's agent-core-v2 dependency closure is ported as a
slice of that package in this batch: `app/config/configPure`
(isPlainObject/deepEqual/deepMerge/describeUnknownError),
`_base/utils/env` (parseBooleanEnv/parseNumberEnv),
`app/config/toml` (snake/camel transforms, plainObjectToToml,
transformTomlData, applySectionToToml, clone/setDefined, TOML error
describers), `app/config/configSectionContributions` (the plain
registry array + register/get/clear; the `collection()` DI token
export itself is engine-DI machinery deferred to the
agent-core-v2 batch), `app/config/configOverlayContributions`,
the `envBindings`/`stripEnvBoundFields` subset of
`app/config/config.ts`, `_base/utils/workdir-slug` (encodeWorkDirKey
via node:crypto sha256, workspaceRootKey, dir helpers, with
pathe-normalize replaced by node:path normalize where the source
used pathe), `SESSION_META_VERSION = 2`, llm-adapter
ProtocolSchema + modelUpgradeSchema, `app/kosongConfig/configSection`
(providers/models schemas and TOML transforms, registered in TS
import order), externalHooks configSection (+ HOOK_EVENT_TYPES),
mcpCore/config-schema, and the side-effect section modules the
config step pulls in (permissionMode, loop, task, mcp, auth with
its credential-env overlay, skill catalog, persistence), plus
`features/todo/todoItem` (readTodoItems/computeTodoProgress/
renderTodoList). `Bun.CryptoHasher('md5')` in workdir-bucket is
node:crypto md5 (identical digests, verified in smoke). The
`packages/product` runtime surface was audited in this batch and
found already fully ported (only type-only names absent).

Bindings: none new (JS-only batch; grep `runMigration` in
`rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (17 checks):
pure matrices live TS-vs-RS (resolveMigrationScope, content-part
normalization incl. expired-media, context analysis/translation,
usage extraction, dangling tool-call closure, turn splitting and
wire records, display extraction with duplicate-id invalidation,
subagent task-record insertion at all four positions, safe-id
rules, md5/workdir-bucket keys, todo parsing/progress/rendering),
plus an end-to-end migration over identical legacy fixtures on
both sides (kimi.json/config.toml/mcp.json/skills/user-history/
plans/one session with tool display): detectMigration plans,
runMigration reports, output trees and every written file's
contents (config.toml, tui.toml, mcp.json, report, state.json,
wire.jsonl, session index) deep-equal after timestamp/root
normalization.

## acp-server leaf subset (part 47)

Ports the runtime-leaf subset of `packages/acp-server/src/*`
verbatim: `version.ts` (protocol negotiation),
`log.ts` (stderr JSON logger), `marker.ts` (HideOutputMarker),
`live-output.ts` (LiveToolOutput rate-limited tool-card output with
offset continuity and truncation marking), `modes.ts` (ACP_MODES,
acpModeToToggles), `auth-methods.ts` (terminal-auth advertisement
with legacy `_meta` fallback), `model-catalog.ts` (thinking
capability/effort derivation and catalog projection),
`config-options.ts` (model/thinking/mode select options),
`builtin-commands.ts` (the six ACP-owned slash commands and their
local executors over injected klient handles), `slash.ts`
(parse/intent detection/skill command building, over the ported
`isUserActivatableSkillType` slice from agent-core-v2
features/skill/catalog/types), and `question.ts` (permission-option
and elicitation mappings). `types.ts` is type-only.

Deferred with cause: `acp-client.ts`, `acp-fs/*`,
`acp-terminal/*`, `approval.ts`, `convert.ts`, `events-map.ts`,
`interaction-bridge.ts`, `replay.ts`, `server.ts`, `session.ts`,
`start.ts` and the `index.ts` barrel. These are bound to the
unported agent-core-v2 engine runtime (session/toolExecutor/
contract event types, image-compression subsystem behind
`convert.ts`, klient session handles) and are scheduled with the
agent-core-v2 batch sequence; their protocol-shaped pure helpers
that could run standalone were taken in this batch where the
dependency was type-only or a small pure slice.

Bindings: none new (JS-only batch; grep `negotiateVersion` in
`rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (13 checks):
live TS-vs-RS matrices for version negotiation, marker identity/
freeze, mode toggles (+throw message), model-catalog derivation
and projection, config-option building (incl. always-thinking
off-filtering and unknown-level injection), terminal-auth shapes,
builtin slash executors over fake klient handles (help/status/
usage/tasks/mcp/compact texts), slash intent parsing and skill
command building, question↔permission/elicitation mappings both
directions, and LiveToolOutput offset/rate-limit/truncation
behavior over real timers.

## klient + agent-core-v2 errors/DI slice (part 48)

Ports all 52 files of `packages/klient/src/*` verbatim: the full
zod contract surface (`contract/helpers`, `contract/mcp`, all
`contract/global/*` service contracts, `contract/session/*`,
`contract/agent/{schemas,services,events}`, the `globalContract`
41-service aggregation, `isStreamingContract`), core
(`RPCError`, `KlientValidationError` + parseInput/Output/Chunk/
Event, `EventHub` with shared ref-counted subscriptions and
idle/revive tracking, `createKlientFromChannel` validating
factory with lazy per-scope hubs, and the global/session/agent
facades over `ScopedCaller`), and transports (`args`
trimTrailingUndefined, ipc codec with frame cap, ipc client
channel with per-call deadlines and stream back-pressure queue,
ipc host with token auth and throttled writes, memory
serviceRegistry, the in-process dispatcher with scope resolution,
main-agent materialization, interaction/approval/question/
skill/loop service views and Error2→RPCError wire-code mapping,
memory channel). Entry points are exported as
`createMemoryKlient`/`createIpcKlient` (the TS package splits them
across subpath entry points; the flat bundle namespace cannot
carry two `createKlient` bindings) plus `serveKlientIpc`.

Klient's engine dependency closure is ported as slices of
agent-core-v2 in this batch: `_base/di/instantiation` decorator
core (`createDecorator` registry, `isServiceIdentifier`, `ref`,
ScopeActivation, IInstantiationService token; the DI container
classes themselves remain with the engine batch),
`_base/errors` runtime (codes registry, Error2 family,
serialize/toErrorPayload, errorMessage, unexpectedError handler),
core `llmErrorName`/`llmStatusErrorMessage`, isoDateTimeSchema,
all 38 error-domain tables (`ErrorCodes` 195 codes, generated
mechanically from the sources by a script since recycled; the
provider-catalog code consts they reference are emitted as real
consts), FileError/HostFsError/HostProcessError/StorageError/
WireError classes and mappers, `human/interaction` (tag consts,
isInteractionCancellation, facade over a direct Map-transition
actor shim — the RS xstate2 port throws on actor construction by
the standing decision, so `machine.ts`'s guards/emissions are
reproduced as plain transitions with identical observable
semantics), `agentSpace` (AgentSpaceImpl + agentSpaceOf),
`scopeContext` (IAgentScopeContext, makeAgentScopeContext,
agentContextOf), `MAIN_AGENT_ID` with ensureMainAgent/
getOrRestoreAgent, and `getLiveSessionById` from sessionLookup
(its remaining exports deferred with the engine batch). DI tokens
in the registry are created with their true decorator names
(verified against the engine sources; e.g. IModelCatalog =
'modelResolver', ITelemetryService = 'agentTelemetryService').
Flat-namespace collisions are suffixed and declared here:
klient contract `fileMetaSchema` → `klientFileMetaSchema` and
`mcpServerConfigSchema` (+ stdio/http/sse variants, timeout
schema) → `klient*` names, because the agent-core-v2 originals
already occupy those exports with different shapes.

Bindings: none new (JS-only batch; grep `createKlientFromChannel`
in `rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (8 checks):
contract shape parity (41 services), trimTrailingUndefined,
NDJSON codec split-frame decode + frame-cap throw, klient factory
over a fake channel live TS-vs-RS (env fan-out, validated calls,
input validation error phase, hub counting through
subscribe/dispose/close), interaction facade semantics
(enqueue/respond/findAll/wait/purge) live TS-vs-RS, memory
dispatcher over a fake token-keyed scope (session resolution,
NOT_FOUND/REQUEST_INVALID wire codes, interaction views end to
end), and a real IPC loopback on this machine (serveKlientIpc +
createIpcKlient round trip).

## agent-core-v2 _base/di foundation part 1 (part 49)

Ports the first slice of `packages/agent-core-v2/src/_base/di/`
plus its `_base/lifecycle` and `_base/event` foundations,
verbatim over the batch-48 slices (unexpectedError handler,
DI decorator core):

- `_base/lifecycle/disposer.ts` (isPromiseLike/isSyncIterable/
  isAsyncIterable) and `errors.ts` (LedgerDisposedError).
- `_base/lifecycle/ledger.ts` — the Ledger: register/
  registerFinalizer (front-insert)/effect (function, promise,
  sync-iterable and async-iterable bodies with reverse rollback
  on throw)/createChild/teardown/clear with reverse-order drain,
  sync/async interleaving, guarded error tagging
  (`[ledger:<label>]`), entries() tree, Ledger.captureStacks.
- `_base/di/lifecycle.ts` — DisposableTracker + module tracker
  plumbing, `dispose()` (single/iterable/AggregateError),
  disposeIfDisposable, toDisposable/combinedDisposable,
  DisposableStore (Ledger-backed, self-registration guards,
  add-after-dispose immediate dispose, delete/deleteAndLeak/
  clear), Disposable base + `Disposable.None`,
  MutableDisposable/MandatoryMutableDisposable,
  RefCountedDisposable, ReferenceCollection/
  AsyncReferenceCollection/ImmortalReference, DisposableMap,
  DisposableSet, disposeOnReturn, thenIfNotDisposed,
  thenRegisterOrDispose.
- `_base/di/descriptors.ts` (SyncDescriptor), `di/errors.ts`
  (CyclicDependencyError with Graph cycle rendering,
  CascadeConflictError), `di/graph.ts` (Graph/Node),
  `di/util/linkedList.ts`, `di/dependencyGraph.ts` (PairIndex,
  DependencyGraph affectedSet/topoOrder/findCycle).
- `_base/event.ts` — EventSubscription, Emitter (lazy listener
  set, Disposable.None after dispose, store/array disposal
  registration), AsyncEmitter (fireAsync watermark sequencing,
  fireAsyncConcurrent, waitUntil freeze semantics),
  handleVetos, Event.None/once/map/filter/any.
- `_base/di/collection.ts` — collection()/definition() tokens
  (name-keyed singleton registry, validators), CollectionStore
  (related-provider visibility via parent chain, delta firing),
  CollectionViewImpl (definition current/previous on remove).
- `_base/di/serviceCollection.ts` — uid-versioned entries with
  materialize/unmaterialize recipe retention and AvailabilityChange
  firing.
- `_base/errors/errorCode.generated.ts` — ERROR_CODE_UNION data
  table (195 codes) generated mechanically from the source
  (script since recycled; count cross-checked against the
  batch-48 ErrorCodes aggregation).

Deferred to batch 50 with the container core they are bound to:
`di/service.ts` and `di/scopeUnits.ts` (fiber internals:
currentConstruction/PendingFiberHandle/FiberRuntime/ScopeUnits
token), together with `fiber.ts`, `scope.ts`, `cascadeEngine.ts`
and `instantiationService.ts`; `di/test.ts` /
`testInstantiationService.ts` are test scaffolding for that
batch. `instantiation.ts` runtime was already fully covered by
the batch-48 slice (remaining content is interfaces).

Bindings: none new (JS-only batch; grep `DisposableStore` in
`rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (8 checks),
all live TS-vs-RS: Ledger register/finalizer-front/async/child
teardown order + entries + disposed error + all four effect
kinds; DisposableStore family (reverse dispose, delete,
self-register throw, dispose() AggregateError, MutableDisposable
swap/leak, DisposableMap overwrite disposal); Emitter/AsyncEmitter
(store-attached subscriptions, throwing-listener routing to the
unexpected-error handler, once/map/filter/any combinators,
sequential fireAsync with waitUntil vs concurrent); Graph
roots/cycle/toString; LinkedList push/remove/shift/iterate;
DependencyGraph affectedSet (collection edges excluded)/topo/
cycle; CollectionStore token identity/validators/delta events/
definition current-previous; ServiceCollection uid sequence/
materialize round-trip.

## agent-core-v2 _base/di containers (part 50)

Ports the DI container core of `packages/agent-core-v2/src/_base/di/`,
completing the decorator slice from part 48 (`_util` completed with
getServiceDependencies/getInstanceDependencies over the same
service-id registry; storeCustomDependency exported):

- `di/fiber.ts` — FiberState, FiberProtocolError/
  ServiceRecipeError, the construction-frame stack
  (push/pop/currentConstruction), SERVICE_MARK + isServiceRecipe/
  isClassRecipe, the FiberHost event resolver slot,
  bindServiceUnit (buffered-op flush with dispose-on-throw),
  validateConfig (Standard Schema sync validation),
  mapUnitState, FiberRuntime (token provide [class recipe/
  instance], anonymous class/function/object recipes with config
  validation and re-construction on update, collection-record
  provide, effect/on with ledger-backed handles, declared-only
  get with edge recording, liveRef delegation),
  BasicFiberHandle (thenable settled view), PendingFiberHandle
  (construction-protocol buffering), ScopeUnits token factory.
- `di/cascadeEngine.ts` — CascadeTree (engine set, in-flight
  PairIndex, scope sequencing/drop, settle waiters) and
  CascadeEngine: batched transaction pump with per-token change
  merging, onWillCascade abort-wait racing (timeout vs settle,
  unexpected-error routing), reverse-topo teardown with
  park-as-pending, eager/ondemand unit states
  (Pending/Activating/Active/Unloading/Failed) with fixpoint
  recheck across the tree in depth order, history ring
  (capacity 200, seq labels with orchestrator-relative naming),
  resolveWhenAvailable with timeout, suspend/resume activation.
- `di/service.ts` — the Service base class: construction-frame
  detection (exact-ctor match), buffered provide/effect/on
  during construction flushing through PendingFiberHandle,
  get/ref protocol errors after construction, unitBook ledger,
  SERVICE_MARK on the prototype.
- `di/scopeUnits.ts` — watchScopeUnits: fold-ledger anchored
  reconciliation of ScopeUnits collection records into
  materialized class/function units with retraction on provider
  book teardown or record removal.
- `di/instantiationService.ts` — Trace (creation/invocation
  tracing with branch accounting), InstantiationServiceDisposedError,
  and the container itself: parent-chained ServiceCollections,
  cascade host wiring (provide/provideInstance/unprovide through
  the cascade with uid tracking via availability changes),
  invokeFunction accessor scoping, topo-ordered bulk creation
  with cycle detection (1000-step guard + Graph), owner-routed
  materialization with dependency-graph edge recording (instance
  and collection kinds), live refs, collection views, child
  containers with ledger-anchored disposal, disposeAsync
  fan-out to children/leaves.
- `di/scope.ts` — LifecycleScope, one-shot setScopeTopology,
  the scoped-service registry (register/override/get/clear with
  duplicate and missing-registration BugIndicatingErrors),
  createScopedChildHandle, and the Scope class (app creation,
  topology-ordered children, ledger-anchored instantiation
  disposal, dispose idempotence).

Remaining in `_base/di` for later batches: `test.ts` and
`testInstantiationService.ts` (test scaffolding, with the testkit
batch). `instantiation.ts` interfaces have no runtime beyond the
part-48 slice.

Bindings: none new (JS-only batch; grep `InstantiationService` in
`rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (4 checks),
all live TS-vs-RS with identical setup code: container basic
(instance provide, descriptor lazy-create with identity caching
and constructor injection via manually applied decorator
registration, unknown-service handling, child inheritance,
snapshot/findIdentifier, disposed-container error); Service unit
through the container (buffered provide+effect during
construction, inner token resolvable afterwards, manual `new`
rejected with FiberProtocolError, effect cleanup on container
dispose); Scope lifecycle (scoped registration + duplicate
rejection, app scope resolution, child creation/disposal,
post-dispose child rejection, registry clear); Fiber primitives
(state enum values, isClassRecipe, SERVICE_MARK symbol,
PendingFiberHandle pre-attach semantics).

## agent-core-v2 _base lifecycle/log/text/utils (part 51)

Ports the remaining `_base` foundation files (excluding
`execEnv/`, batch 52) verbatim, verifying against the slices
already landed in batches 46/48/49/50:

- `_base/lifecycle/keyedResource.ts` — KeyedResourceLeasePool
  (per-key entry with lease counting, drain-on-disposeKey with
  optional abort-on-drain, withdraw-all, creation-failure entry
  cleanup, withdrawn-generation rejection).
- `_base/lifecycle/lifecycleMachine.ts` — LifecycleMachine
  (switch/transaction with defer/rollback/afterCommit action
  stacks run in reverse, commit/rollback state selection,
  AggregateError wrapping, LifecycleTransitionError with all six
  reasons and formatted messages).
- `_base/contribution/registry.ts` — ContributionRegistry
  (sourceId-keyed registrations, priority field, dispose-handle
  identity-checked removal, onDidChange firing).
- `_base/state/stateRegistry.ts` — StateRegistry (contribute/
  get/set with BugIndicatingError guards, replayable-key
  rejection at this layer, per-key + any emitters, snapshot()
  exclusions, inspect() parent chain, toJsonSafe conversion:
  cycles, Map/Set/Date/bigint/function/class-instance handling).
- `_base/text/*` — code-points (surrogate-boundary slicing),
  encoding (BOM sniffing, UTF-16 zero-pattern heuristics,
  truncated-UTF8 tail trimming, non-printable fraction binary
  classification), frontmatter (js-yaml via lazy require — the
  TS module imports it eagerly; bun resolves it identically),
  line-endings (style detection, model view materialization,
  terminator-keeping splits).
- `_base/log/*` — log.ts (ILogService token, levelEnabled),
  logConfig.ts (env parsing, pathe-join path resolution —
  reproduced with a forward-slash patheJoin helper because
  node:path on win32 emits backslashes where pathe does not;
  caught by smoke), formatter.ts (secret redaction by normalized
  key + raw-string secret patterns, cycle/depth redaction,
  message/value truncation, ANSI levels, byte-clipped stacks),
  fileLog.ts (RotatingFileWriter serial queue, pending cap with
  dropped-entry notices, size-based rotation, flushSync,
  directory sync skipped on win32 as in source; FileLogWriter,
  MemoryLogWriter, ConsoleLogWriter), logService.ts (BoundLogger
  level filtering/payload extraction/child contexts,
  AppLogService with scoped registration at module load;
  constructor injection recorded via direct token(
  AppLogService, undefined, 0) call, the manual equivalent of
  the @ILogOptions parameter decorator).
- `_base/utils/*` remainder — abort (abortable/linkAbortSignal/
  deadline signals; abortedToolOutput re-exported lazily from
  @moonshot-ai/core/utils/abort), canonical-args (sorted-key
  JSON), timer (clamped timeout, IntervalTimer/TimeoutTimer),
  promise (timeoutOutcome), render-prompt, xml-escape, retry
  (backoff with jitter bounds, Retry-After reading, cause-chain
  error fields), paths (Windows-shape-aware resolve/canonical,
  findUpwardRoot, subtreeWatchFilter pruning — pathe
  isAbsolute/normalize/resolve mapped to node:path equivalents
  with forward-slash results, matching the paths smoke matrix),
  fileMeta (binary detection delegating to classifyTextSample,
  line counting, etag, MIME/language guessing),
  hero-slug (HERO_NAMES 233 entries generated mechanically from
  the source; generateHeroSlug collision fallback),
  proxyEnv (HTTP/SOCKS proxy resolution from env),
  undici-npm (undici re-exports exposed as Undici* getters to
  avoid flat-namespace collisions with existing exports),
  proxy (NO_PROXY resolution/matching, EnvHttpProxyAgent and
  SOCKS dispatcher factories with usage marking, PAC dispatcher
  with candidate fallback/preference TTL/TLS terminal-error
  classification, global dispatcher installation, child-env
  proxy reconciliation, fetchWithDispatcher native-fetch
  identity check).
- `_base/version.ts` — getCoreVersion() = '0.0.0'.

Already-ported overlaps verified and not duplicated:
`utils/env.ts` (batch 46), `utils/isoDateTime.ts` (batch 48),
`utils/workdir-slug.ts` (batch 46), `utils/errorMessage.ts`
(identical 3-line body landed earlier as `errorMessage`),
`utils/guards.ts` isRecord (earlier batch),
`utils/processLiveness.ts` (complete processStampAlive/
currentProcessLiveness landed in an earlier batch, verified
live). `utils/fetchLike.ts`, `utils/typeEquality.ts`,
`utils/types.ts` are type-only.

Bindings: none new (JS-only batch; grep `LifecycleMachine` in
`rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (21 checks),
all live TS-vs-RS: LifecycleMachine switch/transaction
commit+rollback ordering and error aggregation;
KeyedResourceLeasePool lease/disposeKey/withdraw/failure flows;
ContributionRegistry; StateRegistry incl. JSON-safe snapshot of
cyclic/Map values and guard errors; surrogate boundary slicing;
text classification matrix (BOMs, zero patterns, truncated
UTF-8); line endings; frontmatter incl. YAML error shape;
log formatter redaction/truncation/ANSI/stack handling;
log config env parsing (pathe paths); BoundLogger filtering and
payload extraction; abort/deadline signals; retry fields and
backoff bounds; timeoutOutcome; paths (Windows shapes, upward
root search, watch filter pruning); fileMeta matrices; proxyEnv
resolution matrix; proxy NO_PROXY matching + dispatcher factory
selection over injected factories + child-env reconciliation;
hero slug shape and name-table identity.

## agent-core-v2 _base/execEnv (part 52)

Ports all 7 files of `packages/agent-core-v2/src/_base/execEnv/`
verbatim, completing the `_base` foundation layer:

- `bufferedReadable.ts` — BufferedReadable (8MB resume-liveness
  cap, consumer-arrival tracking, destroy detaches all source
  listeners; the TS arrow-function fields become bound instance
  properties assigned in the constructor, same semantics).
- `decodeText.ts` — readUtf8Lines (chunk-boundary line assembly
  with BOM-aware strict decoding offsets), decodeUtf8Ignore /
  decodeUtf16LeIgnore hand-rolled replacement decoders with
  overlong/surrogate/range validation, decodeTextWithErrors
  (strict/replace/ignore modes, non-web encodings fall back to
  Buffer.toString).
- `environmentProbe.ts` — probeHostEnvironment (posix bash
  candidates with /bin/sh fallback; win32 Git Bash location via
  KIMI_SHELL_PATH override, provisioned payload pin, git.exe
  inference from cmd/bin dirs and mingw exec-path, standard
  install locations, ProbeShellNotFoundError with the full
  checked list), JS runtime probing (bun/node on PATH with
  version parsing), probeHostEnvironmentFromNode caching, and
  execFileText over Bun.spawn verbatim (under node the missing
  Bun global rejects into the same catch → undefined, matching
  TS-under-node behavior).
- `loginShellPath.ts` — login-shell PATH probing/merging/
  application with the win32 short-circuit and once-only
  applyLoginShellPathFromNode.
- `shellPathBridge.ts` — translateShellDrivePath (/c:/,
  /cygdrive/, /c/ forms), cygpath-backed root-segment resolution
  with caching, virtual-FS passthrough, toMsysPath drive/UNC
  conversion, REMOTE_SHELL_PATH_BRIDGE (throws on unresolvable
  remote paths), getShellPathBridge cache keyed by env triple.
- `shellPayload.ts` — the two-entry payload manifest (PortableGit
  bash, PowerShell zip) as data, pin lookup, KIMI_CODE_HOME
  resolution, sha256 hashing via node:crypto (Bun.file read
  verbatim), status read/write with corrupt-status errors,
  verifyShellPayload reasons.
- `shellProvision.ts` — download mirror application, archive
  download with per-candidate transport/integrity failure
  aggregation (integrity-only failure rethrows the typed error),
  end-to-end provisioning (existing-install short-circuit,
  staging dir, install lock with abandoned-lock detection via
  pid liveness/mtime, atomic dir swap with backup restore,
  status write), Windows curl/tar default deps.

Bindings: none new (JS-only batch; grep `probeHostEnvironment` in
`rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (10 checks),
all live TS-vs-RS: decodeTextWithErrors matrix (strict fatal,
replace, hand-rolled ignore incl. overlong/surrogate/out-of-range
sequences, utf16le ignore, BOM flag), readUtf8Lines across chunk
boundaries incl. split multi-byte characters, BufferedReadable
passthrough, probeHostEnvironment over fake deps (posix bash,
win32 override, win32 git-exe inference, not-found checked list,
JS runtime versions), execFileText against the real bun binary
and a nonexistent binary, login-shell probing/merging with fake
deps, shell path bridge (drive translation matrix, cygpath-stubbed
segment resolution with call-count caching, remote bridge throw),
shell payload status round-trip/verify reasons over real temp
dirs, and provisioning end-to-end with fake download/extract
deps (mirror fallback, integrity error taxonomy, install +
idempotent second run, on-disk status).

## agent-core-v2 os/ (interfaces + host/remote backends) (part 53)

Ports `packages/agent-core-v2/src/os/` (17 files) plus its
immediate slices outside the subtree:

- `os/interface/*` — IHostClock/IHostEnvironment/IHostTimers/
  IHostFileSystem DI tokens by their true decorator names;
  hostFsErrors/hostProcess domain tables and error classes were
  already landed in batch 48 and are reused as-is.
- `app/scopes.ts` — LifecycleScope re-export (values from the
  batch-50 port) + SCOPE_TOPOLOGY with the load-time
  setScopeTopology call.
- `environment/environment.ts` runtime slice (LOCAL_ENVIRONMENT_ID,
  environmentBindingId, realpathExistingPrefix — the rest is
  interfaces) and `environment/shareBinRg.ts`
  (isRemoteEnvironment, getShareBinRgPath, shareBinRgPath).
- `remote/protocol/` runtime slice needed by the backends:
  messages (ProtocolViolationError, classifyMessage, type
  guards), errors (RpcErrorCode/RpcError/toRpcError/
  ConnectionClosedError/RequestTimeoutError), codec
  (encodeFrame with the 64MB cap, base64 helpers,
  LineFrameDecoder with UTF-8 fatal decoding and violation
  errors), methods constants (fs/process method names, limits,
  MIN_EXECUTOR_VERSION, compareVersions). The channel
  (`ExecChannel`) and remaining protocol files are types only.
- `os/backends/remote/rpcDomainError.ts` — domain-code extraction
  from RpcError data payloads.
- `os/backends/host/hostClockService.ts` — env-pinned clock file
  (KIMI_CODE_CLOCK_FILE) with strict ISO parse errors.
- `os/backends/host/hostTimersService.ts` — unref-wrapped timers
  over batch-51 setClampedTimeout + scoped registration.
- `os/backends/host/hostEnvironmentService.ts` — lazy probe
  state machine (ready promise joining probe + login-shell PATH
  application, ProbeShellNotFoundError → HostProcessError
  translation, pre-ready field access BugIndicatingError).
- `os/backends/host/hostServices.ts` — the four app-scope
  registrations executed at load (hostClock/hostEnvironment/
  hostFs/hostProcess), mirroring the TS side-effect imports.
- `os/backends/host/hostFsService.ts` — HostFileSystem over
  node:fs (Bun.file reads as in source) with HostFsError mapping
  on every op, createExclusive, readLines streaming vs whole-file
  non-UTF8 paths, and walkDirectoryTree (ignore-package matcher
  or custom matcher, directory-too-large passthrough, deadline
  and max-depth truncation, symlink non-descent).
- `os/backends/host/hostProcessService.ts` — HostProcess over
  Bun.spawn (stdin Writable bridging with flush/end semantics,
  web-stream→node-Readable pump with backpressure pause,
  BufferedReadable wrapping, merged stderr, exit promise),
  Windows kill via taskkill with timer race, posix process-group
  kill with ESRCH/EPERM handling, isProcessGroupAlive, dispose;
  HostProcessService spawn (cwd validation, win32 script/shell
  resolution with cmd.exe quoting and PATHEXT probing, typed
  SpawnFailed errors).
- `os/backends/host/tools/rgLocator.ts` — ensureRgPath local +
  remote flows (remote resolution memoization with
  generation eviction and a 32-entry cap, share-bin cached/
  downloaded sources, chmod-on-posix install), findExistingRg,
  pinned archive table + checksum verification, zip extraction
  via yauzl and tar.gz via tar (both verified require-able),
  CDN download with abort timeout, rgUnavailableMessage texts.
  Region resolution goes through the already-ported oauth
  package exports when present.
- `os/backends/host/tools/runRg.ts` — runRgOnce with output
  capping, SIGTERM→SIGKILL escalation through the host timers,
  abort/timeout handling with premature-close suppression,
  shouldRetryRipgrepEagain.
- `os/backends/remote/remoteFileSystem.ts` — RPC-backed
  IHostFileSystem (chunked read/write with base64, exclusive
  create mapping, directory-too-large on truncation, walk with
  deadline budgeting, toRemoteFsError domain mapping with
  NotFound fallback).
- `os/backends/remote/remoteProcess.ts` — RemoteProcess
  (PushReadable stall→flow-control notifications, serialized
  stdin writes with EOF finalization, exit/close/connection-close
  settlement) and RemoteProcessService (notification routing,
  spawn argv construction incl. shell joining, timeout/close
  error translation).

Bindings: none new (JS-only batch; grep `HostFileSystem` in
`rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (12 checks),
all live TS-vs-RS: HostFileSystem over real temp dirs (text
read modes incl. strict-vs-replace on invalid UTF-8, lines,
stat/head shapes, ignore-pattern walk, exclusive create,
readdir, ranged reads, HostFsError codes);
HostProcessService spawning the real bun binary (stdout/stderr
capture, exit codes, typed spawn/cwd failures);
HostClockService env-pinned clock; LineFrameDecoder framing and
violation errors; classifyMessage matrix; rgLocator remote
resolution over fake probes (system/cached/error paths),
checksum verify and zip-open failure; runRgOnce over fake
process handles (result/aborted/empty-args, EAGAIN retry matrix);
RemoteFileSystem over a scripted fake ExecChannel (chunked
reads, stat/readdir/realpath mapping, write call structure,
domain-error translation); RemoteProcessService over a fake
channel (spawn pid attach, output routing, signal mapping,
exit settlement); shareBinRg helpers; environmentBindingId.

## agent-core-v2 wire/ (part 54)

Ports all 20 files of `packages/agent-core-v2/src/wire/` plus
their immediate slices:

- `wire/record.ts` — record/metadata guards, metadata envelope
  creation, legacy plan-revision key extraction.
- `wire/migration/*` — the 1.0→1.5 migration chain (tool-call
  flattening, session-approval pattern restoration with
  unrestorable actions, goal record reshaping into goal.update,
  wallClockResumedAt stamping), version comparison, reader-version
  assertion (WireError WIRE_VERSION_TOO_LOW), migration
  resolution with missing-migration errors.
- `wire/turnInput.ts` — turn-input/append matching (id/content/
  kind buckets, visibility rules per origin kind, cancelled-turn
  skipping, clock-only marking via Symbol).
- `wire/human.ts` — record-type sets, human record predicates,
  and the legacy turn-steer normalization (segment renumbering,
  synthetic prompt/ended synthesis, loop-event step remapping,
  steer-before-append reordering).
- `wire/tree/tree.ts` — switch-edge parsing with diagnostics
  (malformed lines, duplicate branches), segments, branchForLine,
  activeChain window walking with cycle/unknown-branch errors.
- `wire/tree/fork.ts` — computeForkLine (turn-undo projection
  path + legacy unpaired-undo fold with compaction boundary),
  restorableChain (undone/paired-undo filtering, orphaned
  injection re-inclusion, clock-only prompt marking),
  flattenChain, buildUndoSwitchRecords.
- `wire/forkTurnSlice.ts` — main-record slicing for forks:
  pending-work exclusion, latest/at-turn/at-legacy-turn slicing
  with file-history filtering, retained-input computation,
  cutoff/lastPrompt/lastTurnReason derivation, running-fork
  cancelled-turn synthesis; prompt metadata extraction across
  skill_activation/plugin_command/bundled-skill origins.
- Slices: `agent/contextMemory/conversationTime.ts` pure helpers
  (undo-anchor origins, prompt-owned injections, latest user
  prompt text; the load-time registerUndoableProtocol call is
  deferred to the state batch — its event classes land with
  contextMemory), `agent/undo/turnUndo.ts` projection/cut core
  (the event-class fold wrappers withLegacyUndoCheckpoints/
  UNDO_PROTOCOL_EVENTS deferred likewise), `human/agent/origin.ts`
  (skill activation parts, bundled annotation, steer merging,
  display-text extraction), `human/llm/media/pathTag.ts` and
  `imageCompressionCaption.ts`, `human/agent/hookParts.ts`,
  `agent/prompt/promptMetadataText.ts` (secret redaction
  patterns), `features/skill/prompt.ts` rendering helpers,
  FILE_HISTORY_RECORD_PREFIX const.
- `wire/dehydrate.ts` (loop-journal part transformation with
  identity shortcuts), `wire/repair.ts` (backup-once + rewrite +
  warn/track2 reporting), `wire/turnClock.ts` (turn id
  allocation with steer expansion and cancelled-turn skipping),
  `wire/journal.ts`/`wire/wire.ts` (IWireService token; journal
  is interfaces only).
- Core store slices from `packages/core/src/store/`: projection
  (replay/createView), replica (createReplica with view fan-out),
  storage runtime slice (CoreStorageError/coreIsStorageError/
  coreToStorageIoError — renamed to avoid the batch-48
  agent-core StorageError export collision; identical errno
  mapping), append-log (CoreAppendLogStore: batched append with
  pending cap, flight coalescing, stuck-flush watcher,
  storage-failure latching with retry timers, read with
  truncation reporting, rewrite cutover epochs, recovery offset
  verification, externallyModified, write guards, retirement
  draining), core log (coreLog/setCoreLog, segregated from the
  batch-47 acp log export).
- `persistence/interface/appendLogStore.ts` (token +
  AppendLogCorruptedError over the agent-core StorageError) and
  `persistence/backends/node-fs/appendLogStore.ts` (class extends
  core store with logger/error factories + scoped registration).
- `persistence/interface/sessionLock.ts` runtime (token,
  sessionOccupiedError, SessionLockHolds abstract base),
  `session/sessionContext/sessionContext.ts` (token, snapshot,
  seed, makeSessionContext), `agent/blob/agentBlobService.ts`
  (BLOBREF_PROTOCOL/MISSING_MEDIA_PLACEHOLDER consts + token;
  the implementing service lands with its own batch).
- `wire/wireService.ts` — the full journal service: seal/open
  scan with migration + plan-revision normalization + rewrite
  scheduling, append with dehydrator/blob staging, write-drain
  queue with latching errors, replica-backed chains
  (journal/restorable/human/loop/task-restore), switchBranch
  undo with triple-append verification, tree diagnostics
  reporting, repair-on-truncation path. Constructor injection
  is recorded via direct token(ctor, undefined, index) calls,
  the manual equivalent of the parameter decorators.

Bindings: none new (JS-only batch; grep `WireService` in
`rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (14 checks),
all live TS-vs-RS: migration matrices (1.0 tool-call flattening,
1.1 approval patterns incl. unrestorable, 1.3 goal reshaping,
1.4 stamping, missing-migration and too-low errors); record
helpers; dehydrate identity/replacement; WireTurnClock sequences;
tree parsing/diagnostics/activeChain; legacy fork-line computation;
legacy steer normalization; turn-input matching; fork slicing
incl. metadata redaction in lastPrompt; conversationTime helpers;
turnUndo projection/cut; origin display-text and bundled-skill
annotation; prompt-metadata secret redaction; and WireService
end-to-end over an in-memory storage fake both sides (seal,
append, flush, journal/restorable chain reads, undo
switchBranch with triple verification).

## persistence/ remainder + database section erratum (part 55)

Ports the remaining `packages/agent-core-v2/src/persistence/`
files (interfaces, memory/node-fs/sqlite backends) plus their
core slices:

- `persistence/interface/atomicDocumentStore.ts` /
  `blobStore.ts` / `queryStore.ts` — DI tokens by true decorator
  names (`atomicDocumentStore`, `atomicTomlDocumentStore`,
  `blobStore`, `queryStore`), QueryStoreRebuiltError /
  QueryStoreVersionMismatchError classes.
- `persistence/backends/memory/inMemoryStorageService.ts` over
  `core/store/backend/memory.ts` (exported as
  `CoreInMemoryStorageService`, agent wrapper keeps the TS class
  name) and `memory/sessionLockService.ts`
  (InMemorySessionLockService over the batch-54 SessionLockHolds).
- `core/utils/fs.ts` — syncDir/syncDirSync, Windows transient
  rename retry (100 attempts / 10ms, EPERM/EACCES/EBUSY),
  forceReplaceFile, writeFileAtomicDurable, atomicWrite /
  atomicWriteStream (tmp file + fsync + force-replace, abort
  signal plumbing).
- `core/store/backend/node.ts` as `CoreFileStorageService`
  (torn-read retries, atomic writes, durable append, synced-dir
  memoization) and the agent `FileStorageService` subclass
  (recursive list via collectFileKeys, agent-core
  toStorageIoError mapper).
- `persistence/backends/node-fs/atomicDocumentStore.ts` —
  json/toml codecs over smol-toml, AtomicDocumentStoreBase
  (decode failures → STORAGE_DECODE_FAILED), Json/Toml stores
  with getText/setText/getWithText, both app-scoped registrations.
- `persistence/backends/node-fs/blobStoreService.ts` — thin
  storage delegation + scoped registration.
- `persistence/backends/node-fs/sessionLockService.ts` —
  file-lock publish via tmp+link claim, reclaim handshake,
  holder read/validation (UNREADABLE_HOLDER sentinel), liveness
  via processStampAlive/currentProcessLiveness (batch-51
  processLiveness), disabled-env mode, exit-watch releaseAll,
  SESSION_LOCK_ENV, scoped registration.
- `persistence/backends/node-fs/projectLocalConfigService.ts` —
  FileProjectLocalConfigService (additional-dir resolution with
  `~` expansion and dedupe, permission rules with per-path
  enqueue tail, symlink refusal via assertNoSymlinks, atomic
  rename writes, session sandbox assertion), tokens for
  IBootstrapService/IBootstrapOptions/IProjectLocalConfigService
  (the first was missing from the batch-48 token set; decorator
  names verified in source), constructor injection recorded via
  direct token(Ctor, undefined, index) calls.
- `persistence/backends/sqlite/sqliteQueryStore.ts` (1465 lines) —
  SqliteQueryStore + SqliteQuery: dual-table model (typed
  session_summary with scalar columns/JSON extra split vs generic
  query_documents + numeric columns), filter compilation to SQL
  with residual fallback (incl. $visibleTo mask pushdown and
  parent-index hint), pageByColumn, unique value-index
  validation, compound indexes, text-index rejection,
  checkpoint/epoch optimistic writes (QueryStoreRebuiltError),
  WAL/delete journal selection with network-FS detection,
  busy-retry backoff, corruption confirmation via worker-thread
  quick_check with quarantine-and-reopen. node:sqlite is loaded
  lazily exactly as in source (`import('node:sqlite')`, verified
  require-able under both bun and node); SQL input values pass
  through verbatim.
- `app/clientKind/clientKind.ts` (visibility kinds/masks/parse)
  and `app/sessionIndex/sessionIndexModel.ts` constants
  (SESSION_COLLECTION etc.) as the query store's dependencies.

### Erratum: batch-46 database section (corrected in this batch)

The batch-46 transcription of
`packages/agent-core-v2/src/persistence/configSection.ts` did not
match the source: it registered a `database` schema with
`globalSearch`/`search`/`searchSyncSessionCap`/
`searchSyncDebounceMs` fields, four env bindings, and helper
exports (`databaseGlobalSearchEnabled`, `databaseSearchEnabled`,
`databaseSearchSyncTuning`) that do not exist in the current
source. The `.tmp/fix_database55.py` repair replaced that block
in place with the true current-source form: schema `{base}` only,
single env binding (KIMI_CODE_PERSISTENCE_MINIDB_READMODEL),
`collectDiagnostics` warning on the four removed global-search
keys/envs, `databaseBaseEnabled` retained, fabricated helpers
deleted. Smoke verifies the RS registration shape and diagnostic
messages against the live TS registry
(`app/config/configSectionContributions.ts`). The section must
not be registered a second time.

Bindings: none new (JS-only batch; grep `SqliteQueryStore` in
`rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (10 checks),
all live TS-vs-RS: database registration shape + removed-key
diagnostics vs the real TS registry; clientKind matrix;
InMemoryStorageService (range reads, abort signal);
InMemorySessionLockService (hold/lease/inspect); FileStorageService
over real temp dirs (recursive list, append, ranged stream);
atomic json/toml document stores (round-trip, decode-failure
code, text snapshot); BlobStoreService (putStream/getStream
range); SessionLockService over a real lock dir (second-instance
occupied error + tryHold false, disabled-env no-file publish);
FileProjectLocalConfigService over real temp dirs (additional-dir
append/dedupe, permission-rule appends, missing-dir error, toml
contents); SqliteQueryStore over real temp dirs (document puts
with numeric columns, filtered/ordered/cursored queries,
pageByColumn bounds, session-collection scalar+extra round-trip
with visibility mask, count/listKeys, value index + text-index
rejection, checkpoint epoch mismatch, delete/drop).

## state/ + Event2 core (part 56)

Ports all 7 files of `packages/agent-core-v2/src/state/` plus
their immediate slices:

- `app/event/event2.ts` — Event2/AgentEvent2 base classes
  (payload assign + time stamping, serialize key order),
  EVENT2_REGISTRY, registerEvent2Class (durable-without-schema →
  EVENT_SCHEMA_MISSING, duplicate type → DuplicateEventError,
  same-class idempotent), event2FromRecord (schema safeParse
  gate), isObservableDurableRecordType. `app/event/errors.ts`
  EventError class (table already landed in batch 48) and
  `state/errors.ts` StateError class likewise.
- `state/state.ts` — defineState builders,
  ReplayableStateKeyImpl (frozen initial, duplicate-fold and
  durability-mismatch StateErrors, undoable guards),
  registerUndoableProtocol (single-registration
  BugIndicatingError), and the three expansion wrappers
  (expandedStateFolds / expandedModelAppliers /
  expandedRuntimeFolds with checkpoint/clear/undo protocol
  injection). immer's enableMapSet() is applied at load as in
  source.
- `state/agentModel.ts` — AgentModel base (windowed draft state,
  replace-inside-applier guard, sealed applier table, emit
  routing through the fold window vs bridge),
  defineAgentModel/agentModelDefinitions registry (durable-only
  events, duplicate-id rejection, frozen definitions),
  AgentModelContribution/SessionModelContribution collection
  tokens with duplicate-id validators.
- `agent/contextMemory/contextEvents.ts` — the six context event
  classes with zod schemas and load-time registration
  (ContextAppendMessage/ContextAppendLoopEvent carry the
  dehydrate transforms from batch 54).
- `agent/loop/turnOps.ts` — ToolsSettled/TurnPrompt/TurnSteer/
  TurnCancel/TurnEnded event classes (TurnEnded custom
  serialize omitting undefined fields) and the `turn` replayable
  state key (clock advance, anchor tracking, cancel skipping,
  undo slicing, compaction/clear resets).
- Batch-54 deferrals closed: `turnUndo.withLegacyUndoCheckpoints`
  + UNDO_PROTOCOL_EVENTS now ported verbatim, and the
  conversationTime load-time `registerUndoableProtocol(...)`
  call now executes (appendMessage/applyCompaction/clear/undo
  classes from contextEvents). The previously pure-only
  conversationTime helpers from batch 54 are unchanged.
- `state/stateContribution.ts` — EventStateContribution
  collection token + collectEventClasses (registers
  UNDO_PROTOCOL_EVENTS, merges EVENT2_REGISTRY, duplicate
  contributed types routed to onUnexpectedError).
- `state/agentEffect.ts` — defineAgentEffect (frozen definition)
  + AgentEffectContribution/SessionEffectContribution tokens.
- `agent/state/agentState.ts` / `app/event/eventBus.ts` /
  `state/eventDispatcher.ts` — IAgentStateService / IEventBus /
  ISessionEventBus / IEventDispatcher tokens by true decorator
  names.
- `agent/agentContext/agentSpace.ts` — AgentSpaceImpl (model
  ensure/seal/coverage validation, lease-tracked use() with
  promise-aware release, retire/kill disposal) and agentSpaceOf.
- `agent/scopeContext/scopeContext.ts` — IAgentScopeContext
  token, makeAgentScopeContext (frozen AgentContext + bound
  space), agentContextOfScope/agentContextOf/tryAgentContextOf.
- `state/eventDispatcherService.ts` (1095 lines) —
  EventDispatcherService + CycleError + FoldContextImpl +
  ReplayBatch: immer silent-replay drafts with checkpoint
  snapshots and undo-to-checkpoint truncation,
  participant/model/state attachment registries, dispatch queue
  with per-type/total drain cycle limits, pre-restore projection
  tracking, restore phases with participant snapshot rollback,
  afterRestore barrier, commit/observable publication. The TS
  `dispatchedEvents` buffer is never populated in source
  (notifyDidDispatch is a no-op) — ported faithfully.
  App/agent-scoped registration executed at load; constructor
  injection recorded via direct token(Ctor, undefined, index)
  calls.

Bindings: none new (JS-only batch; grep `EventDispatcherService`
in `rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (8 checks),
all live TS-vs-RS: Event2 registry semantics (schema gate,
duplicate/idempotent registration, fromRecord parse gate, statics
inheritance); defineState guards (duplicate fold, durability
mismatch, double undoable, second protocol registration);
context/turn event classes (schema parse round-trips, TurnEnded
serialize shape); turnKey fold sequence (anchor assign, non-anchor
prompt, ended, undo slicing, cancel skipping); AgentModel window
semantics + defineAgentModel guards; scopeContext/agentSpace
basics (no-host error, scope composition, agentSpaceOf);
collectEventClasses duplicate routing to the unexpected-error
handler; EventDispatcherService end-to-end over fakes (restore
phase transitions, undoable state contribution catching up,
live dispatch + commit listeners + wire append order, undo event
folding, wrong-agent rejection, participant attach/replay
notification/detach).

## session/ foundation (part 57)

Ports `packages/agent-core-v2/src/session/` minus the subagent
engine files (deferred to batch 58) and AgentLifecycleService
(deferred to the agent batch — it directly constructs
AgentBlobServiceImpl and drives agent-scope services):

- Tokens/interfaces by true decorator names:
  ISessionProjectInfo (+seed, wire name `sessionWorkspaceInfo`),
  ISessionWorkdir, ISessionStateService,
  ISessionInstructionsProvider (+seed), ISessionActivityView,
  ISessionRunGate, ISessionOutcomeMirror, ISessionTitleService
  (token already landed), IAgentTitlePromptSource,
  ISessionPermissionModeCoordinator, ISessionProcessRunner,
  ISessionRequestAttributionService, ISessionToolPolicy,
  ISessionToolPolicyGate (+seed), ISessionUsageService,
  ISessionTokenCountingService, ISessionAgentProfileCatalog
  (+seed token/seed), ISessionWorkspaceContext,
  IAgentLifecycleService, ISessionMcpSources/
  ISessionDisabledMcpSources (+seeds), ISessionEphemeralMcpServers
  (+seed), ISessionMcpHandle (+seed),
  ISessionSubagentScopeCacheService, MAIN_AGENT_ID,
  SESSION_META_VERSION, ISessionAdmission, IProviderService,
  IOAuthService, IHostRequestHeaders, IAgentProfileRegistry,
  IBuiltinAgentProfileLoader, ISessionIndexMirror,
  IConfigService (batch-46 config slice omitted this export;
  injected in this batch at its first use site).
- Event-class slices (verbatim declarations) consumed by session
  services: SessionMetaUpdated, WorkspaceFilesChanged, Forked,
  TurnStarted, ContextUndone, the full compactionOps set
  (FullCompactionBegin/Cancel/Complete, CompactionStarted/
  Blocked/Cancelled/Completed + fullCompactionKey +
  fullCompactionWireRangesKey) and the full taskOps set
  (TaskStarted/Terminated/TerminatedNotice/Notified/Output/
  WaitDelivered + taskKey). Helper functions in turnEvents.ts
  (turnPromptText/attachments etc.) defer to the agent batch.
- Services: SessionStateService (StateRegistry subclass,
  inspectScope 'session'), SessionLogService (session-scoped
  BoundLogger with state-seeded root level, sessionId omitted
  from formatted context), SessionMetadata (queued updates,
  refresh-before-write under session lock, legacy meta
  normalization incl. title-source migration, read-model mirror,
  agent register/unregister with equality dedupe),
  SessionToolPolicyService (deduped sets, AsyncEmitter change
  events, persisted state), NoopSessionToolPolicyGate,
  SessionPermissionModeCoordinator (pin predicates),
  SessionProcessRunner (cwd/env merge over host process),
  SessionRequestAttributionService (user/active/subagent/model
  tracking with step dedupe), SessionWorkspaceContextService +
  AgentWorkspaceContextService (state-synced roots, live-ref
  environment semantics), SessionActivityView (per-agent folds
  from bus events + interaction pending state),
  SessionOutcomeMirror (lastTurnReason persistence with
  restore reconciliation), SessionRunGateService (admission +
  lock hold + stale detection + idle release scheduling),
  SessionAgentProfileCatalogService (builtin/file candidate
  merging with override-required suppression and inspections),
  SessionTitleService (shared in-flight generation, hosted
  OAuth title path with 401 retry, local operation-request
  fallback), AgentTitlePromptSourceService (first prompts /
  first-turn / digest excerpts with dedupe by message id),
  SessionUsageService + UsageAgentModel, SessionTokenCountingService
  + TokenCountingAgentModel (anchor arithmetic, context-match
  verification incl. tool-result rendering equivalence).
- MCP session surface minus the manager-bound service:
  arbitrateMcpSources (priority winners + enabled=false veto
  watermark), MCP_SOURCE_PRIORITY (incl. managed 150/200),
  MergedMcpConnectionView (layered projection, signature-gated
  publishing, disabled/removed/pending synthesis, resolved
  tool filtering). SessionMcpService itself defers to the
  mcpCore batch (connection-manager/pool/oauth subsystems);
  MANAGED_*_SOURCE_ID consts and isMcpServerConfig ported here.
- agentProfileCatalog dependency slice: behaviorContract
  (5 clauses, projection/delivery computation),
  agentProfileCatalog (normalizeAgentProfile),
  contribution (registerAgentProfile list),
  profile-shared (systemPromptVars composition with windows/
  runtime notes, renderSystemPromptResult with dropped-var and
  delivery accounting, subagent allowlist helpers) — the five
  raw `.md` prompt sections and the explore overlay are embedded
  as mechanically generated string constants (scripts since
  recycled; contents byte-identical to source files).
- Builtin profiles (agent/coder/explore registrations with tool
  lists; GitHub tool name lists generated from the TS runtime
  values — 26 readonly + 12 mutating) and gitContext
  (collectGitContext with timeout/kill handling, remote URL
  sanitization against the allowed-hosts list).
- Pure helpers: workspacePaths (resolve/isWithin/assertAllowed),
  workspaceRoots (resolveEffectiveWorkspaceRoots,
  normalizeSessionDirs), promptMetadata (isUntitled,
  applyPromptMetadataUpdate), subagentMetadata (labels/depth/
  profile derivation), subagentScopeCache env resolvers,
  ManagedAgent, getOrRestoreAgent, ensureMainAgent,
  createAgentAwaitingClose (ALREADY_EXISTS poll-until-deadline).
- Dependency slices: human/llm/usage (usage arithmetic),
  human/llm/tokens estimation family (imageTokensFor scaling,
  WeakMap message cache; estimateTokens itself already exported
  from an earlier batch with the identical char-count formula),
  agent/usage usageOps/usageEvents/usage (UsageRecord,
  AgentStatusUpdated, UsageError), tokenCountingOps events +
  anchorsEqual/normalizeAnchorLength, tokenCounting config
  section registration (strategy enum + env binding),
  llm-adapter contract/message conversions (fromLlmMessage/
  toLlmMessage/create*Message; extractText/getTextContent as
  lazy getters over @moonshot-ai/core/llm/message),
  toolResultRender (status rendering + wall-time header) with
  the isMcpToolName slice (`mcp__` prefix), contextMemoryKey
  definition slice (folds land with the contextMemory batch),
  operationRequest (lazy requires of core llm/response,
  contract/errors, loop/requestObservation — all verified
  bun-loadable), sessionIndexSource (buildSessionSummary,
  scan cache, summary readers, mapBounded), sessionIndex consts
  (PARENT_SESSION_ID_KEY etc., SESSION_INDEX_DIRTY_DIR),
  loopUserAttributes slice.

Deferred (declared): AgentLifecycleService (agent batch),
SessionMcpService (mcpCore batch), SessionSubagentScopeCacheService
+ subagent/* (batch 58), sessionIndexService/MirrorService
(app batch), sessionTitleService's provider-definition vendor
check via lazy require of the TS module.

Bindings: none new (JS-only batch; grep `SessionMetadata` in
`rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (33 checks),
all live TS-vs-RS: session state/log/metadata (incl. legacy
normalization matrix)/tool-policy/gate/coordinator/process
runner/attribution/workspace roots+paths/activity aggregation/
outcome mirroring/run-gate locking/catalog merging/title
local generation + prompt sources/usage model/token-counting
model/mcp arbitration + merged view/subagent metadata/scope
cache resolvers/git context/builtin profiles/behavior contract/
profile-shared rendering/sessionIndexSource/human usage+token
estimation/tool-result rendering/message conversions/
operationRequest/lifecycle helpers. Two sections (metadata,
tool-policy) were additionally re-verified with standalone
scripts after bun printed stray rejection traces from tracked
write promises in the big smoke run; standalone outputs are
byte-identical.

## session/subagent + AgentLifecycleService (part 58)

Ports all 19 files of `packages/agent-core-v2/src/session/subagent/`
plus `agentLifecycleService.ts` (699 lines) and their dependency
slices:

- Tokens/config: ISessionSubagentService,
  ISessionSubagentModelsValidationService, ISubagentBackendService,
  IEnvironmentService, IAgentLoopSeed,
  IAgentEnvironmentBindingSeed, IAgentToolActivationService,
  IAgentIdentity, IAgentUserToolService, IKosongConfigService
  (the last never exported by earlier slices — injected at its
  first use site, decorator name verified in source).
- `hooks.ts` — OrderedHookSlot (before/after insertion,
  entry-identity disposables, onion run with terminal fallback)
  and createHooks.
- `app/flag/flagRegistry.ts` slice (contributed-flags registry)
  and the `subagent_backends` flag registration verbatim.
- `workspace/sandbox/sandbox.ts` — sandbox config section
  registration, resolveSandboxPolicy, writeGuard/toolVeto
  matrices (i18n messages via the established translator channel).
- `llm-adapter/model/thinking.ts` — effort normalization,
  capability/effort support predicates, default/declared effort
  resolution, resolveThinkingEffortForModel; trait-registry
  functions kept duck-typed over their registry argument, and
  drivesThinkingThroughTraits resolves provider definitions via
  lazy require of the TS module (verified bun-loadable).
  resolveThinkingKeep slice from human/llm/thinking (off-values
  verified against source).
- Event classes: turnEvents slice (TurnStepStarted/Completed/
  Interrupted/Retrying, AssistantDelta, ThinkingDelta,
  TurnStepStreamReset, ToolCallDelta — declarations only;
  turnEvents helper functions defer to the agent batch),
  toolSelectOps (ToolSelectInitialized/ToolsChanged + toolSelectKey
  folds; signature helpers via lazy toolContract require),
  mirrorAgentRun events (SubagentSpawned/Started/Completed/
  Failed/Cancelled with registration), SubagentSuspended slice,
  InteractionRequest/Resolved events, EnvironmentSetBinding.
- `session/subagent/configSection.ts` — subagent timeout section
  (env binding + default), secondaryModel section with
  removed-key diagnostics, model-pool resolution/validation,
  default-effort validation, binding resolution, model-error
  wrapping, timeout description formatting.
- `session/subagent/backend/configSection.ts` — backend config
  schemas + section registration, stripSubagentBackendParameter,
  backend descriptions.
- `backendCompat.ts` — backend/resume/type/model/background
  incompatibility messages in priority order.
- Backends: CodexWire (JSON-RPC over stdio lines, pending
  request map, close rejection), CodexBackend (scripted
  initialize/startThread/runTurn flow, approval auto-cancel,
  abort/transport-gone settlement), AcpBackend (lazy
  @agentclientprotocol/sdk ClientSideConnection, permission
  auto-cancel, acpStopReason mapping), ClaudeCodeBackend (lazy
  @anthropic-ai/claude-agent-sdk query stream), and
  SubagentBackendService (sandbox-mode gate before start).
  SDK imports are lazy requires resolved at start() time,
  matching the dynamic-import pattern; construction and config
  capture happen eagerly as in source.
- `mirrorAgentRun.ts` — spawn event emission + telemetry,
  started/completed/failed/cancelled mirroring with hook gate,
  rate-limit failure suppression, child context-token lookup.
- `runAgentTurn.ts` — turn submission via loopUserEntry
  (userEntry slice ported verbatim), partial-output collection
  from bus deltas (step retry discard, 32k char window with
  code-point-safe truncation marker), quiescence awaiting with
  child-task stopping, result classification (max-tokens,
  provider rate-limit via lazy contract/errors require,
  max-steps, no-final-message).
- `subagentService.ts` — SessionSubagentService (hooks,
  planSpawn allowlist/profile/model resolution with wrapped
  catalog errors, spawn with depth assertion, permission-mode
  and user-tool inheritance, prompt-prefix application via
  EnvironmentWorkspaceView) and
  SessionSubagentModelsValidationService.
- `subagentScopeCacheService.ts` — retirement tracking with
  capacity eviction (busy deferral, flush failure, closing
  skip, 3-attempt abandonment, remove timeout race).
- `agentBlobServiceImpl.ts` + ByteLruCache — data-URI offload
  threshold, sha256 blob refs, pending-write dedupe, LRU-backed
  reads with abortable load, missing-media placeholder.
- `interactionWiring.ts` (attach/detach/cancel-for-turn over the
  batch-48 interactions facade), `openToolExchange.ts`
  (trailing open tool-call closure with inherited-output
  placeholder), `agent/loop/history.ts` conversion slice
  (context→history with tool-note preservation),
  `bindTelemetryScope` slice.
- `agentLifecycleService.ts` — full lifecycle: create with
  in-flight dedupe and generation-scoped agent contexts,
  buildAgentScope (seal→open wire, scoped child handle with
  kernel-anchored telemetry/wire/bus finalizers, metadata
  registration, environment binding dispatch, dispatcher
  restore, tool-select seeding, permission startup default,
  tool activation, conditional loop start), rollback on
  failure with stage-tagged telemetry, fork with history
  inheritance (tool-note-preserving, open-exchange closure),
  adopt/roster management, and the quiescence-polling remove
  path (queue cancel, compaction abort, guard acquisition,
  task stop, killSpace, ordered disposal). Constructor
  injection recorded via direct token(Ctor, undefined, index)
  calls for all 14 parameters.

Deferred (declared): SessionMcpService (mcpCore batch —
connection-manager/pool/oauth subsystems), human/llm/message
full conversion family (llm batch; only the contract/message
slice from batch 57 is used), turnEvents helper functions and
the remaining turnOps/loop internals (agent batch).

Bindings: none new (JS-only batch; grep `AgentLifecycleService`
in `rust/port-conversation/src/lib.rs`).

Tests: no new Rust tests (no new Rust code). Bun smoke (18 checks),
all live TS-vs-RS: hook ordering/guards; thinking effort matrix;
sandbox policy vetoes; subagent config pool/binding/effort
validation; backend compat matrix; flag registration; backend
config helpers; CodexWire request/response/notification/close;
CodexBackend scripted app-server flow to completion; ACP
stop-reason mapping + missing-config error; backend service
registry + sandbox gate; mirrorAgentRun success/failure/abort
event sequences; runAgentTurn completion with partial-output
collection and pre-aborted signal; SessionSubagentService
planSpawn (allowlist, unknown caller/profile); scope-cache
eviction at capacity 1; blob offload/load round-trip with
missing placeholder; history preservation + open-exchange
closure; AgentLifecycleService adopt/list/remove/removeById
over a fake agent handle.


## 第五十九批：app/ 基础层（bootstrap/config/flag/telemetry/event/sessionIndex/environment 等）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-59 wrappers` gen+a–h 段）：

- `app/bootstrap/`（home.ts、bootstrap.ts、bootstrapService.ts）：`resolveKimiHome`/`resolveConfigPath`/`ensureKimiHome`、`resolveExperimentalSurface`/`resolveExperimentalProfile`/`resolveHostArgs`/`resolveBootstrapOptions`/`bootstrapSeed`/`bootstrap()`、`BootstrapService`（scope 表、configKey、getEnv）。pathe join 用本地 `acv2PatheJoin59`（正斜杠归一）。
- `app/config/` 余部：`ConfigScope`/`ConfigTarget` 枚举、`configSectionContributions.ts`（collection 令牌 + register/get/clear）、`configEvents.ts`（ConfigWarning/ConfigChanged 类）、`deprecations.ts`（collectKeyDeprecations）、`sectionDiff.ts`（diffRecords）、`tomlWriteback.ts`（planConfigWriteback 全量规划器）、`configService.ts`（ConfigRegistry + ConfigService 全量：env 绑定解析 applySectionEnv、内存/用户双层、乐观并发 expectedValues、watch 重载、tomlWriteback 落盘回退全文件序列化、diagnostics 去重与事件序）。`app/watch/configSection.ts`（watch 节）、`app/hostsConfig/configSection.ts`（hosts 节 + toml 字段映射）。
- `app/flag/`：`flag.ts`（experimental 节 fromToml/toToml 广播规则）、`flagRegistryService.ts`、`flagService.ts`（beta master 三源、ga/beta/experimental 优先级、canonicalFlagId、无效 env 值告警）。
- `app/telemetry/`：`telemetry.ts` 运行时切片（nullTelemetryAppender/noopTelemetryService）、`privacy.ts`（cleanTelemetryString/Properties）、`coreVersion.ts`（resolveCoreVersion）、`consoleAppender.ts`、`telemetryService.ts`（TelemetryService/Bound/Snapshot/composeTelemetryProperties；bindTelemetryScope 已在第58f段）。
- `app/event/`：`eventBusService.ts`（EventBusService + AgentEventBusView）、`eventService.ts`、`fiberEventResolver.ts` 副作用注册。
- `app/sessionIndex/` 全套：`flag.ts`（两 flag 注册）、`sessionIndexDirtyJournal.ts`、`sessionIndexProjector.ts`、`sessionIndexMirrorService.ts`、`sessionIndexService.ts`（FileSessionIndex 全量：prepare/projection 锁退避/reconcile/mirror 合并读/cursor 分页/legacy 回退）。`app/project/projectAlias.ts` 切片（SESSION_INDEX_SCOPE/KEY、compaction、parse/read entries、collectAliasIds、dedupeByRoot、bucket 判定）。
- `app/sessionAdmission/sessionAdmissionService.ts`、`app/environment/`（IEnvironmentService 令牌 + EnvironmentService）、`environment/environmentRegistry.ts`（EnvironmentRegistry/EnvironmentError/environmentIsReady）、`environment/localEnvironment.ts`、`environment/environmentProvider.ts`（纯类型文件，无运行时值）。
- `remote/declaration/remoteEnvironmentDeclaration.ts`（三 entry schema、environmentIdProblem、EnvironmentsSectionSchema superRefine、sectionEntries、environmentEntryInfo）、`remote/declaration/configSection.ts`（environments 节 + resolveWorkspaceEnvironmentDeclarations）、`app/environmentDeclaration/`（令牌 + EnvironmentDeclarationService）。
- `app/agentIdentity/`（snapshot 构建、identity 节 env 绑定、AgentIdentityService）、`app/region/`（IRegionService 令牌 + kimiRegionEnv + RegionService）、`app/state/`（IAppStateService 令牌 + AppStateService）。
- `app/agentProfileCatalog/` 余部：`agentProfileContribution.ts`（collection('agent-profile') + 优先级表）、`agentProfileRegistryService.ts`、`builtinAgentProfileLoaderService.ts`（含 ContributionUnit 的 provide 注册）、`modelAdaptations.ts`（含两个 curated .md 的生成嵌入常量）。
- `human/llm/modelFamily.ts`（MODEL_FAMILIES 两族数据 + resolveModelFamily/familyAdaptationPrefixes 及 pricing/thinking getter 族）。

适配声明（等价范围）：

- `human/utils/watch.ts`（885 行，xstate machine + chokidar）本体延期至 human 批次；ConfigService 与 watch 节通过懒 require 委托 TS 模块（`setWatchEnabled`/`watchCandidates`/`WATCH_ENV`），require 失败时 WATCH_ENV 回退常量 `'KIMI_CODE_WATCH'`、setWatchEnabled 回退空函数。冒烟在 bun 下直接加载 TS watch 模块对拍。
- `bootstrap()` 的 skillSeed 用懒 require `features/skill/catalog/*`，失败（node 运行时无 TS 源）回退空种子数组；TS-under-bun 时与原实现一致。
- `coreVersion.ts` 的 `import.meta.dirname` 在 CJS 机械复刻中用 `__filename` 的 dirname 等价（同目录语义）。
- `modelAdaptations` 的 `Bun.file(...).text()` 逐字保留（bun 正常、node 下被 catch 吞为 undefined，与 TS-under-node 行为一致）。
- `IManagedPolicyService` 令牌（`'managedPolicyService'`）于本批注入以满足 ConfigService 构造注入记录；managedPolicy 服务本体未做（ConfigService 对其仅用可选链读取，undefined 时行为与 TS 一致）。
- `IProjectPersistence` 令牌（`'workspacePersistence'`，名已核对源码）本批定义。
- pathe `join`/`normalize` 语义：join 用自写正斜杠归一助手（`acv2PatheJoin59`）；ConfigService 的路径比较用本地 normalize（node:path normalize + 反斜杠转正斜杠）等价 pathe normalize。

验证：新增冒烟 `.tmp/smoke_app59.mjs`（已入回收站），TS 原实现与 Rust 包装双侧同输入对拍 **325/325 PASS**（exit 0）。覆盖：bootstrap 纯函数矩阵、applySectionEnv、ConfigRegistry 全 API、ConfigService 双层读写落盘与事件、planConfigWriteback 六场景、flag 三源优先级、telemetry compose/binding/privacy、event bus 类型/代理域、sessionAdmission 引用计数、environment registry/local/service、declaration、agentIdentity、region env、profile catalog 折叠、modelFamily、modelAdaptations、projectAlias、sessionIndex mirror/projector/FileSessionIndex 空库路径。冒烟中 7 处失败经核为冒烟期望错误（两边实际结果一致），已修正期望复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第六十批：app/auth/ 全量（auth 服务 + feedback + webSearch 引擎族）

范围（56 文件 7629 行逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-60 wrappers` a–g 段）：

- 核心：`errors.ts`（AuthErrors 错误域；与第48批生成表一致，60a 段改为守卫式定义避免重复注册冲突）、`auth.ts`（IOAuthToolkit/IAuthSummaryService 令牌 + 四个错误类；IOAuthService 令牌第48批已有）、`oauthProtocol.ts`（全部 zod schema）、`configSection.ts`（services 节 + env 隔离 overlay + fromToml/toToml/stripServicesEnv）。
- `authService.ts`：OAuthService（device flow 生命周期、fast-path、logout 遥测刷盘、managed workspaces 协议映射、模型目录刷新全链路含 alias 保留/默认模型恢复/悬空钳制）、AuthSummaryService（summarize/ensureReady）、OAuthToolkitService（继承 oauth 包 KimiOAuthToolkit）。
- feedback：`feedback.ts` 令牌、`feedback/archive.ts`（stale 清理/mkdtemp 路径）、`feedback/upload.ts`（分片布局校验/并发 worker/重试退避/超时与 ETag 错误类）、`feedback/codebase/`（filter 敏感路径规则、scanner git ls-files 与 walk 双路、packager yazl 打包与指纹）、`feedbackService.ts`（custom/managed 双目标、附件上传编排、URL 脱敏日志轮转、archiveFromExportedSession）。
- webSearch：`webSearch.ts` 令牌、`webSearchService.ts`（候选链构建 + failover）、`providers/`（fusion RRF 融合与标题相似度、moonshot-web-search、local-web-search 并发/序贯/quorum 宽限）、`engines/`（engine-html linkedom 适配、engine-http undici+H3 双路、http3 origin 状态机、verticals 八垂直引擎、baidu/brave/bing/csdn/duckduckgo/exa/juejin/linuxdo/sogou/startpage/zhihu 十一引擎及四篇 parser 与四篇 article fetcher）。

适配声明（等价范围）：

- `llm-adapter/model/model-auth.ts` 的 `resolveModelForReady`/`resolveModelAuthMaterial`/`resolveActiveModelProvider`/`effectiveModelConfig`/`nonEmpty`/`providerNameFromFlatModel` 与 `provider-definition.ts` 的 `isOAuthCatalogVendor`：AuthSummaryService/FeedbackService/WebSearchProviderService 经懒 require 委托 TS 模块（`acv2ModelAuth()`）；`isOAuthCatalogVendor` require 失败回退 false（与第57批 SessionTitleService 同法）。llm-adapter 本体归后续批次。
- `ModelCatalogChanged` 事件类于本批在 authService 段内直接定义（type `event.model_catalog.changed`，discovery.ts 其余内容归 kosongConfig 批次）；`IModelService` 令牌（`'modelService'`，名待 llm-adapter 批次核对其 wire 名）本批注入以满足构造注入记录。
- `ISessionExportService` 令牌（`'sessionExportService'`，名已核对源码）本批注入；sessionExport 服务本体未做，FeedbackService 仅可选引用。
- linkedom/yazl 经懒 require（bun 可解析；TS 为顶层 import，bun 下等价，node 下 require 失败时 loadHtml/packageCodebase 抛错，与 TS-under-node 的模块加载失败语义相近）。
- engine-http 的 undici fetch 用既有切片 `UndiciFetch`/`UndiciProxyAgent` 别名（第54批导出规约）。

验证：新增冒烟 `.tmp/smoke_app60.mjs`（已入回收站），TS 原实现与 Rust 包装双侧同输入对拍 **292/292 PASS**（exit 0）。覆盖：四错误类、oauthProtocol 全部 schema、services 节三变换与 overlay 隔离、fusion 归一化/相似度/RRF、moonshot provider 请求形状与错误码、八垂直引擎（含 arxiv XML/github/wiki CJK/pypi）、http3 状态机、engine-html 查询面、baidu/brave/bing/ddg/sogou 四 parser 与 exa/csdn/juejin 引擎（fake fetchImpl 注入，无真实网络）、四 article fetcher、startpage token 流、local provider 引擎解析矩阵与全失败错误、OAuthService device/fast-path/401、AuthSummaryService provisioning、FeedbackService needs-login、upload 校验与错误类、codebase scan/package 与 archive 工具。冒烟中 10 处失败经核为冒烟期望错误（两边实际结果一致：stripServicesEnv 实际语义、csdn 分页去重、linkedom body 文本、14 字节 fixture），已修正期望复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第六十一批：app/plugin/ 全量（17 文件 5184 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-61 wrappers` a–h 段）：

- 基础：`types.ts` 运行时切片（PLUGIN_NAME_REGEX/normalizePluginId）、`errors.ts`（PluginErrors 错误域，守卫式定义避免与第48批生成表重复注册）、`plugin.ts`（IPluginService 令牌）、`pluginEvents.ts`（PluginChanged 类）、`nodeFallback.ts` 常量、`commands.ts`（frontmatter 命令解析/$ARGUMENTS 展开）、`source.ts`（zip-url/github/local-path 来源解析）、`store.ts`（installed.json 原子读写）。
- `manifest.ts` 全量：PluginManifestFileSchema、parseManifest（双 manifest 路径与 shadow、name 校验、skills/agents 目录列表解析与根目录 containment、SKILL.md 与 agents/ 自动探测、systemPrompt 内联+文件双路与 32KB 上限、未知字段 Levenshtein 建议、unsupported runtime 字段 info、mcpServers 规范化、hooks/commands/interface locales 读取）。
- `archive.ts`：downloadZip（content-length 与流式双限）、extractZip（yauzl 流式、条目数/单文件/总量三限、path traversal 拦截、权限位恢复、插件根探测）；`packageCache.ts`（sha256 寻址缓存、并发 load 合并、原子落盘、LRU 淘汰）；`github-resolver.ts`（atom feed 解析 commit sha、latest release 跳转、codeload URL 编码）。
- `marketplace.ts`：信任 URL 集、client/platform 可见性谓词、computeUpdateStatus（semver gt/valid）、location 解析（remote/file:///~）、parsePluginMarketplace 全字段映射（distribution→tier/classification 联动、platforms 归一、sha256sum 校验、github 版本派生）、withBuiltInEntries/withLatestVersions。
- `availability.ts`：PluginAvailabilityStore（源键 sha256 化、文件锁+陈旧锁接管、代际计数、entryFor 溯源匹配、matchByArtifact）。
- `marketplaceService.ts`：PluginMarketplaceService（kimi-webbridge legacy 拒绝、catalog changed 乐观校验、managed 上下文令牌注入、redirect 手动跟随与跨源敏感头剥离、401/403 单次重试）。
- `manager.ts` 全量：PluginManager（install 的 zip/github/local 三路、managed 根拷贝与 watchlist.json 等 persistentFiles 保留、失败回滚含 AggregateError、installAndReload 健康检查、setEnabled/setMcpServerEnabled/remove、checkUpdates、reload 差异摘要、enabled* 消费面、inspect 缓存、recordFrom/summary/info 投影、MCP runtime 命名与 node runner 注入、locale 覆盖解析）。
- `pluginService.ts`：PluginService（mutation 串行队列、reload 通知双通道 AsyncEmitter+Emitter、快照状态机、MCP suspension 引用计数、managed env 注入、installResolvedMarketplacePlugin 助手）。

本批切片（归属他批的本体仅移植本批所需部分，台账声明）：

- `managedPolicy.ts` 的 `blockedErrorMessage`/`isPluginAllowedByPolicy`（含 matchesPattern/matchesAny）直接移植（约 20 行纯函数）；ManagedPolicyErrors 错误域第48批已有。managedPolicy 服务本体未做。
- `ISkillDiscovery` 令牌（`'skillDiscovery'`，名已核对）注入；PluginManager 默认 discoverSkills 经懒 require 委托 TS `fileSkillDiscovery.ts`，失败回退空结果函数。features/ 本体归后续批次。
- semver（marketplace 的 gt/valid）、yauzl（archive 解压）经懒 require（bun 可解析；TS 为顶层 import，bun 下等价）。

验证：新增冒烟 `.tmp/smoke_app61.mjs`（已入回收站），TS 原实现与 Rust 包装双侧同输入对拍 **218/218 PASS**（exit 0）。覆盖：命令解析、来源解析矩阵、store 往返与损坏、manifest 十一场景（含 containment/oversize/locale/mcp 规范化）、zip 下载双限流与解压三限流及穿越条目（手写 stored-zip 构造，yazl 不接受 `../` 元数据名）、packageCache 命中/未命中/sha 不匹配、github resolver（全局 fetch stub）、marketplace 解析与信任谓词、availability 锁与代际、marketplaceService 本地文件 catalog 全流程、PluginManager 安装/启停/MCP 开关/hooks/commands 消费面与卸载、PluginService 集成（install→info→toggle 遥测→remove→reload 事件计数）。冒烟中 11 处失败经核为冒烟期望/fixture 错误（两边实际结果一致：hook 形状须扁平、SKILL.md 需 description、installAndReload 的 added 语义、yauzl 条目名校验先于 traversal 检查、OAuthUnauthorizedError 须用同侧类构造），已修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第六十二批：app/kosongConfig/ 全量（14 文件 2363 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-62 wrappers` a–e 段）：

- `configSection.ts` 全量：providers/models/modelOverrides/thinking/modelCatalog 五节注册、providersEnvBindings（`__kimi_env__` 虚拟 provider 的 KIMI_MODEL_* 绑定）、stripProvidersEnv、providers/models 的 fromToml/toToml snake↔camel 变换（oauth/env/customHeaders 特例、credential 字段删除、capabilities 去重修剪、upgrade 键存在性语义）、models malformed entry 诊断收集（含 dotted alias 后缀递归）、thinking env 绑定与 strip。
- `envOverlay.ts`：kimiModelEnvOverlay（KIMI_MODEL_* 全变量解析：float/int/bool/capabilities、`KIMI_MODEL_MAX_TOKENS` 回退、env 模型 alias 注入与 defaultModel 改写、provider type/baseUrl 补丁、strip 三域语义）。
- `modelsDev.ts` 全量：wire 类型推断（显式/声明/npm 猜测与 bedrock·cohere 排除）、resolveModelsDevImport 四终态、baseUrl 适配（anthropic 去 /v1）、modelsDevModelToCapability（embedding/deprecated/模态过滤、thinking efforts/offEffort/alwaysThinking 推导、interleaved reasoningKey）、provider override（anthropic 协议改写、bedrock 丢弃）、wireHasProtocolThinkingDisable 过滤。
- `modelsDevUpstream.ts`：目录缓存（10 分钟 TTL、in-flight 合并）、失败回退内置目录的 memo、测试注入钩子（set/reset）、toModelsDevProviderItem 三态投影、modelsDevModelToRecord（含 always_thinking 映射）。
- `modelsDevImport.ts` 令牌与 PROVIDER_ID_PATTERN；`modelsDevImportService.ts` 全量：写串行链、prov1 导入全流程（resolution 四拒、oauth-managed 拦截、alias 占用检查、credential reconcile、默认模型种子）、custom registry 导入（fetch 失败 phase 标记、replacementKeys 精确键、expectedValues 乐观并发、setDefaultWhenUnset）。
- `kosongConfigService.ts`：KosongConfigService 桥（config↔provider/model 双向同步、deepEqual 防回环、persist 串行链 + retryBackoffDelays 重试、默认指针回退同步、providerCatalog 可选转发）。
- `discoveryService.ts`：ProviderDiscoveryService（refreshChain 串行、static provider 排除集计算、refresh host 适配、retired model 链式重映射与事件、mapRefreshResult 协议映射）。
- `hostRequestHeadersAdapter.ts`、`oauthTokenAdapter.ts`（BusinessMembershipRevokedError → provider.auth_error 401 映射）；`discovery.ts` schema 组；`errors.ts` 错误域（守卫式，与生成表一致）；`builtInModelsDev.ts`（bundler 全局 `__KIMI_CODE_BUILT_IN_CATALOG__`，CJS 下经 globalThis 等价读取）。

适配声明（等价范围）：

- `ModelCatalogChanged` 类已在第60b段定义，本批未重复；discovery.ts 仅补 schema 组。
- `resolveProviderEndpoint`（envOverlay）与 `getProviderDefinition`（discoveryService）、`effectiveModelConfig`/`nonEmpty`（model-auth）经懒 require 委托 TS 模块（`acv2ModelAuth()`/`acv2ResolveProviderEndpoint`/`acv2GetProviderDefinition`，失败回退 {} / undefined / false 语义）；llm-adapter 本体归后续批次。
- `IProviderCatalogService`（`'providerCatalogService'`）、`IModelOAuthTokens`（`'modelOAuthTokens'`）令牌名已核对源码后注入；provider-catalog 与 llm-adapter 本体未做。
- OAuthRefSchema/ProviderConfigSchema 等 schema 与既有切片同名同形，本批以本文件定义覆盖（值一致）。

验证：新增冒烟 `.tmp/smoke_app62.mjs`（已入回收站），双侧对拍 **140/140 PASS**（exit 0）。覆盖：五节常量与 toml 往返、env 绑定、malformed 诊断、overlay 十场景（含三类解析抛错与 strip 三域）、modelsDev 解析矩阵与 capability 推导、upstream 缓存/回退/三态投影（setModelsDevUpstreamForTest 注入）、适配器（headers/oauth 含 revoked 401 映射）、KosongConfigService 桥（初始 loadAll、section change、deepEqual 跳过、flaky replace 两重试成功）、ProviderDiscoveryService（not-found/static 跳过）、ModelsDevImportService（列表/导入全流程/needs-base-url/oauth 拦截/custom registry fetch 失败）。冒烟中 2 处失败经核为冒烟 fixture 错误（config 与 providers 共享同一存储对象使相等守卫恒真），已分离存储复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第六十三批：app/capability/ 全量（10 文件 2023 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-63 wrappers` a–e 段）：

- `errors.ts`（CapabilityErrors 错误域，守卫式定义与生成表一致）、`capability.ts`（ICapabilityService 令牌）、`capabilityEvents.ts`（CapabilityChanged 类）、`types.ts` 运行时面（CapabilityId 等类型仅声明）。
- `host.ts` 全量：runCommand（spawn 失败降级 -1、超时 CommandTimeoutError+kill）、downloadToFile（header 空闲超时、idle watchdog 中断、percent 节流至 99 后 100）。
- `entries/windowsCuProcesses.ts`：PowerShell 进程枚举/停止脚本（stop 变体含身份二次校验与 Kill+WaitForExit）、manage/find 双路（候选回退与聚合失败消息）。
- `entries/kimiCu.ts` 全量：windowsCuExeCandidates/resolveWindowsCuExe、verifyDownloadedChecksum（sha256sidecar 校验）、parsePermissionStatus/parseWindowsDoctorOutput、PowerShell 路径推导、readAppBundleVersion、elevatedSwapScript 引号转义、detectPluginLayer/installPluginLayer（marketplace 直装与 CDN 兜底双路）、legacy MCP 文件解析与迁移删除；macOS 入口（detect 四步+legacy optional 步、install 的 ditto 直装/elevated osascript 回退、backup 回滚、service 注册与 settle、permissions 提示）、Windows 入口（installer probe 双 PowerShell 探测、doctor 直连优先、install 的 setup 下载+校验+执行、进程占用 consent 与 withMcpServersSuspended 包裹）。
- `entries/kimiWebbridge.ts`：binaryAssetName 矩阵、detect 五步（daemon-binary/daemon/skill/standalone-skill optional/extension optional）、install（marketplace 或 CDN 直装 resolved、二进制下载 staging、running daemon 时 backup+stop+恢复、daemon start 轮询、skill 迁移备份）、renameAcrossDevicesFallback、`__kimiWebbridgeInternals` 导出。
- `entries/context.ts` 纯类型（无运行时）。
- `capabilityService.ts`：CapabilityService（entriesOverride 或默认双入口构建、install 并发锁与 managed policy 拦截、processes-running 转 confirmationRequired 进度、permission 请求 promise 去重、statusOf 状态机 ready/partial/not_installed/unsupported 与 safe 降级）。

验证：新增冒烟 `.tmp/smoke_app63.mjs`（已入回收站），双侧对拍 **98/98 PASS**（exit 0）。覆盖：runCommand 三态与超时、downloadToFile 进度与 HTTP 错误、PowerShell 脚本双变体与进程计数/回退、cu 助手矩阵（候选路径/doctor 与 permission 解析/ps 路径/plist 版本/swap 引号）、mac detect 三态（裸机/已装 app+legacy MCP/权限子项）、mac permissions unsupported、windows detect（doctor 直连）与进程占用拦截及 arm64 unsupported（经 KIMI_CU_WINDOWS_EXE 环境变量注入双侧同 fixture）、webbridge asset 矩阵/detect 三态/install 全链路（二进制落盘+daemon start+standalone skill 迁移备份）、CapabilityService（describe/list 状态机/install 进度事件/confirmation 转码/失败进度含 warn step/permission 去重/managed 拦截）。冒烟中 3 处失败经核为冒烟错误（region 字面量须为 mainland-cn、跨侧 Error2 类须同侧构造、终态错误进度不含 step 字段仅 warn 日志含），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第六十四批：app/project/ + app/sessionManager/ 全量（15 文件 2781 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-64 wrappers` a–e 段；projectAlias.ts 切片第59批、FileProjectLocalConfigService 第55批已做不重复）：

- `project/errors.ts`（ProjectErrors 错误域，守卫式）、`projectEvents.ts`（WorkspaceCreated/Updated/Deleted 三事件类）、`projectWorkDir.ts`（projectDirAt/counterpartOf/placeOf，grouped checkout 对位映射）、`implicitProject.ts`（decideImplicitProject 占用优先与 grouped 仓库决策、repositoryOf 的 home 覆盖排除、isNonDirectory 双 stat）、`sessionProject.ts`（unlessProjectGone）、`sessionRetention.ts`（贡献注册表 Map 与 holds 查询）。
- `fileProjectPersistence.ts` 全量：FileProjectPersistence（watchCandidates 懒委托 human watch、catalogVersion bigint stat 缓存键、LockFile 互斥 2s 等待、load/update 双路、legacy workspaces.json 三次确认读迁移与 .bak 备份、schema_version 2 严格校验、根目录 normalizeDir 与时间解析、未知字段保留合并）。
- `projectService.ts` 全量：WorkspaceService（runExclusive 串行队列、ensureMerged 的 rebuild/merge 双路、session index compaction、create 幂等键、createOrTouch/rootKey 别名复用、resolveImplicit/peekImplicit/reviveImplicit、touch/update/setPrimary（含 trustStore.carry 与 implicit 不可变）、delete 的 alias 级联与 session index 兜底、bucketRoots/bucketsHoldSession 占用判定、homeDirs、requireDirectory）。
- `sessionLookup.ts` 余部（getLiveSessionById 第48批已有）：handlerForSession/liveHandlerForSession/followWorkspaceHandlers/programForSession/resumeSessionById（失败遥测）/closeSessionById/reloadOnStale/followSessionLifecycles。
- `sessionManagerService.ts` 全量：SessionManager（openCreation 的 local/remote 环境分流、create/move/moveToWorkDir、resume 去重与失败缓存上限 64、whenResumeSettled、lifecycle 串行链与多键排序、closeIfIdle 的 lease+retained 双检、moveToProject 的 quiescence/meta 改写/目录原子移动/失败回滚/EnvironmentSetBinding 重放、archive/restore/delete 的 waitUntil 同步注册约束、fork/createChild 多键串行、controllerForWorkspace 代际复用与 idle retire、disposeEntry 三级释放）。

适配声明（等价范围）：

- `locateCheckout`/`isDegradedLocation`（app/git/workTree）经懒 require 委托 TS 模块（`acv2WorkTree()`/`acv2LocateCheckout`），git 批次落地后可直连；冒烟双侧同走 TS 实现。
- human/utils/watch（FileProjectPersistence 的 catalog 监听）经 59d 段 `acv2WatchCandidates` 懒委托，与 ConfigService 同法，归 human 批次。
- `@moonshot-ai/minidb` LockFile 经懒 require（bun 可解析；TS 为顶层 import，bun 下等价）。
- 本批注入令牌：IProjectTrustStore（`'workspaceTrustStore'`）、IWorkspaceLifecycleService（`'workspaceLifecycleService'`）、ISessionLifecycleService（`'sessionLifecycleService'`）、IAgentCronService（`'agentCronService'`）（名均已核对源码）；project/ 与 sessionLifecycle 本体归后续批次。

验证：新增冒烟 `.tmp/smoke_app64.mjs`（已入回收站），双侧对拍 **108/108 PASS**（exit 0）。覆盖：implicit 决策四场景、projectDirAt 四态（self/plain-dir/outside/relative）、retention 注册与 unlessProjectGone 三态、FileProjectPersistence（fresh 初始化/update 往返与文件形状/legacy 三确认迁移含 sha256 校验/损坏版本拒绝）、WorkspaceService（create 幂等、dup additional 拒、createOrTouch、resolveImplicit 复用、update、setPrimary 交换+carry 与 implicit 不可变、delete 级联与事件、revive 两路、config dirs 过滤）、SessionManager（create/resolveEnv/resume 去重与失败缓存/fork 未知拒/close/delete 的 waitUntil/dispose 释放）、sessionLookup 七助手（跨侧令牌分别构造）。冒烟中 4 处失败经核为冒烟错误（plain 子目录 projectDirAt 本就返回 undefined、index stub 缺 bad-resume summary、跨侧 DI 令牌须同侧构造），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第六十五批：app/worktree/ 全量（8 文件 1609 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-65 wrappers` a–c 段）：

- `errors.ts`（WorktreeErrors 十二码错误域，守卫式）、`worktree.ts`（IWorktreeService 令牌 `worktreeService` 与接口类型）、`worktreeName.ts`（normalizeWorktreeName 六规则校验：slash/length/chars/edge/dots/reserved 设备名，错误细节含 reason；generateWorktreeName 的 MMDD-随机后缀）、`worktreePorcelain.ts`（parseWorktreeList 状态机、splitNul、countStatusEntries 的 rename 双计跳过、hiddenIndexEntries 的 skip-worktree/小写 tag 与模式过滤、submodulePaths 160000）、`worktreeInclude.ts`（copyIncludedFiles：EXCL 拷贝、symlink 源跳过、真实目录链确立、abort 早停）、`worktreeTelemetry.ts`（origin 判定、sessionWorktreeProperties 的 local 环境短路、unpushedCommitsBucket、disk-full 文本、core 错误码过滤）、`worktreeCheckout.ts`（worktreesDirFor 的 encodeWorkDirKey 寻址、canonicalPath 递归父级回退、resolveWorktreeCheckout 的 main/managed/linked 与 bare 判定）。
- `worktreeService.ts` 全量（1157 行）：resolveCheckout/locate/worktreesDir/list（managed 优先排序与 main 分支/HEAD 条件展开）、create 全流程（planCreation 五路并发 settled、名称占用重试、branch ref 预创建、worktree add 事件流、include 拷贝、失败 discardWorktree 三态清理与 cleanupFailure 包装、ready/failed/stopped 遥测事件）、copyIncludedFiles（ls-files --exclude-from + check-ignore 双过滤）、inspectRemoval/measureRemoval（status+index+presence+uniqueCommits 四路并发、hiddenEdits 的 hash-object 比对含 symlink 与行不安全路径双路）、remove（in-use/uncommitted/unique 三守卫、forceArgs 矩阵、空 checkout 的 leftover 删除与二次注销、branch 删除）、git/run 基础设施（resolveProgramPath 寻址、lease process spawn、waitForProcess 的 exit/timeout/abort 三路竞速、SIGTERM→SIGKILL 升级、output grace、streamError 备注）、findLinkedEntry 的 symlink 拒绝与 canonical 双路匹配、countUniqueCommits 的 rev-list 排除集。

适配声明（等价范围）：

- `locateCheckout`（app/git/workTree）与 `resolveProgramPath`（environment/programPath）经懒 require 委托 TS 模块（git 批次落地后可直连）；冒烟双侧同走 TS 实现对拍通过。pathe 操作经 node:path + 正斜杠归一助手等价（join/resolve/relative 在 win32 混用正斜杠路径时行为一致，冒烟以服务自身 worktreesDir 计算 managed 路径验证）。
- `ISessionPresence` 令牌（`'sessionPresence'`，名已核对）于本批注入；sessionPresence 服务本体归后续批次。

验证：新增冒烟 `.tmp/smoke_app65.mjs`（已入回收站），双侧对拍 **92/92 PASS**（exit 0，fake git spawn + 真实 .git/HEAD fixture 驱动 TS locateCheckout）。覆盖：name 十违规 reason、porcelain 五解析、copyIncluded 五场景（symlink 在 Windows 无权限时条件跳过）、telemetry 五助手、checkout 寻址与 canonical、WorktreeService（list managed 排序、locate、create detached/branch/existing-branch/invalid-name/dirty 五路含事件序与遥测、inspectRemoval 计数、remove 四守卫与 happy+branch 删除、copyIncluded 无文件短路）。冒烟中多处失败经核为 fixture 错误（ls-files -v -s 字段格式、Windows 8.3 短路径与 realpath 长路径的目录段哈希不一致、缺 Readable 导入、缺 .git/HEAD），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第六十六批：app/web/ 全量（9 文件 1580 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-66 wrappers` a–e 段）：

- `errors.ts`（WebErrors 三码 + retryable 列表，已与生成表一致，守卫式不重复注册）、`web.ts`（IWebFetchService 令牌）、`tools/fetch-url-types.ts`（HttpFetchError 类）、`providers/fetch-url-dispatcher.ts`（undici Agent 的 TCP 预连接超时包装：https 才预连、connect 后移交 httpSocket、ConnectTimeoutError 含 attempted addresses）。
- `cache/webCache.ts` 全量：WebCache（bun:sqlite FTS5 外部内容表 + 三触发器同步、WAL、memory 双模、cacheKeyFor 的 protocol+normalized 复合键、get 的 url/normalized 双路命中、put 的过期清理与 LRU 淘汰、pruneDbOverflow、searchPassages 的 FTS 优先与 recent 回退）、extractMarkdownTitle、chunkContent（标题分段、段落/空格断点、150 字符 overlap）、tokenizeForSearch（CJK 双字 bigram）、rankPassages（BM25 k1=1.5/b=0.75、空集合两路回退）。
- `providers/pdf-extract.ts` 全量：literal string 转义全表（含八进制与 CRLF 续行）、hex string 奇数补零、UTF-16BE 字节序解码、balanced paren 提取、BT/ET 块与裸流双路、Tj/TJ/'/” 操作符与 Td/Tm 换行、FlateDecode/zlib 头嗅探双路解压与 32MB 上限、不可提取占位文案。
- `providers/local-fetch-url.ts` 全量：LocalFetchURLProvider（cache 命中短路、redirect 手动跟随 10 跳与逐跳 validateFetchUrl、deadline+idle 双 abort、content-length 与流式双上限、PDF 魔数嗅探分流、JSON 美化、Readability 主提取与 title/body 回退、空正文错误、query excerpts 与 500 下限截断塑形、HttpFetchError 语义）。
- `providers/moonshot-fetch-url.ts`：MoonshotFetchURLProvider（tokenProvider→apiKey 三级凭据解析、401/403 等非 200 转 HttpFetchError、失败统一 localFallback 并以 classifyFetchError 遥测、aborted 直抛）。
- `webService.ts`：WebFetchService（services 配置优先、managed OAuth 次之、local 兜底的候选序，cacheDir 存在才建 WebCache，dispose 关缓存）。

适配声明（等价范围）：

- WebErrors 已由第48批生成表注册同形对象，本批守卫式跳过重复定义与注册（值逐项一致）。
- undici 的 Agent/buildConnector/errors 经既有切片 `UndiciAgent`/`UndiciBuildConnector`/`UndiciErrors` 别名（第54批规约）；`@mozilla/readability` 与 linkedom 经懒 require（bun 可解析；TS 为顶层 import，bun 下等价）；bun:sqlite 经懒 require（失败自动回退 memory 模式，与 TS 同语义，node 下双侧均走内存）。
- WebFetchService 的 `isOAuthCatalogVendor` 经 62e 段 `acv2IsOAuthCatalogVendor` 懒委托（失败回退 false），与 60/62 批同法。

验证：新增冒烟 `.tmp/smoke_app66.mjs`（已入回收站），双侧对拍 **96/96 PASS**（exit 0）。覆盖：WebCache 内存模式（normalized 命中/过期/LRU/close 后语义）与 sqlite 模式（FTS 检索/重开持久——bun 下双侧均 sqlite-backed）、chunk/tokenize/BM25 纯函数、pdf 七场景（literal/hex/TJ array/flate/转义/占位/非法头）、LocalFetchURLProvider 九场景（text/json/readability/fallback/404/非法 scheme/重定向跟随与死循环双上限/长度双限/pdf 分流/query excerpts/500 下限截断/cache 命中与 bypass）、MoonshotFetchURLProvider 四场景（ok 头形状/http 回退遥测/无凭据回退/abort 直抛）、WebFetchService 三路候选与 dispatcher 构造。冒烟中 4 处失败经核为冒烟期望错误（截断下限 500 非配置 300、abort 须由 fetch 实现响应信号），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第六十七批：app/memory/ 全量（5 文件 1342 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-67 wrappers` gen+a–c 段）：

- `projectIdentity.ts` 全量：findGitLocation（.git 目录与 gitdir 文件双形态、向上遍历）、commonDirOf（commondir 文件相对解析）、originUrl 的 [remote "origin"] 段解析、normalizeRemoteUrl（scp 形态、scheme+凭据剥离、host 首段小写化、.git 后缀剥离、Windows 路径拒绝）、resolveProjectIdentity 三级（git-remote/git-repo/path，sha256 前 12 hex 摘要）、legacyProjectIdFromCwd。
- `memoryPaths.ts` 全量：projectIdFromCwd/memoryDir/scopeDir 三域布局、parseMemoryPath 三域解析、extractTitle（H1 优先、文件名回退）、detectType（frontmatter type 优先于 ## 标题、非法值穿透）、parseAppliesTo（inline 数组与列表双形态）、buildSnippet（±40/+80 窗口与省略号）。
- `memoryRepo.ts` 全量：MemoryRepo（git init/add/commit/log/revert 的 run 封装：stdin 关闭、双流排空、30s 超时 SIGKILL、spawn 失败降级、串行 queue、logCommits TSV 解析、recentCommitShas 的 NUL 帧首见胜出）。
- `memoryStore.ts` 全量：MemoryStore（MiniDb json/memory 模式、memory_body TextIndex、10 分钟 reconcile marker 节流、put/delete 的 readOnly 守卫与 revision 计数、get 的 LRU 触碰语义在 db 层、list 排除 meta、search 的 overFetch 3x 与 0.15 分数阈值及 scope 过滤、reconcile 的 fingerprint 跳过与 stale 删除、walkDir 的 .md 过滤与 `size-mtimeMs` 指纹）。
- `tools/memoryTool.ts` 全量：MemoryTool（zod 输入 schema + toInputJsonSchema closeObjectNodes、resolveExecution 的 write/delete 加锁分流、legacy scope 目录迁移、search/read/write/list/delete/log/revert 七动作、gitMemory 引用门禁（7–40 位 hex 候选×双仓 cat-file 探针、8 候选上限）、commit 后 sha/intent/appliesTo 回填、delete 的文件+索引+commit 三步、LockFile 写锁 2s 等待降级）、memory.md 描述生成嵌入、registerAgentToolService 注册（懒委托失败不影响直构）。

适配声明（等价范围）：

- `toInputJsonSchema`（tool/input-schema.ts）与 `ToolSideEffects`/`RepoMutations` 常量（tool/toolContract.ts）为小段纯函数/常量，本批直接移植（tool 本体归 agent 批次）。
- MemoryTool 的 `t` 直用 `@moonshot-ai/kimi-i18n`（与 TS 同源懒 require，失败回退 app-client t），非 app-client 的委托 t（其未初始化时不插值）——冒烟实测插值输出双侧一致。
- `registerAgentToolService`（agent/toolRegistry）懒 require 委托 TS 模块，失败静默跳过（工具注册表本体归 agent 批次；MemoryTool 直构不受影响）。
- MiniDb 经懒 require `@moonshot-ai/minidb`（bun 可解析；TS 为顶层 import，bun 下等价）。
- flag 常量 ASSOCIATIVE_MEMORY_FLAG_ID/GIT_MEMORY_FLAG_ID 值已核对源码后定义（features 本体归后续批次）。

验证：新增冒烟 `.tmp/smoke_app67.mjs`（已入回收站），双侧对拍 **120/120 PASS**（exit 0）。覆盖：identity 七场景（含真实 .git 目录与 commondir 指针的 linked worktree）、paths 全函数、MemoryRepo fake-git 五路径（init/commit/log/NUL shas/revert/失败降级）、MemoryStore（put/get/list/search+filter/readOnly/reconcile 索引与 stale 清除，MiniDb 双侧同库）、MemoryTool（参数 schema 深比、write 的 git 提交回填写的更新语义、reference 门禁、git 禁用短路、非法文件名、read/search/list/delete/log/revert、legacy 目录迁移）。冒烟中 16 处失败经核为冒烟错误（commondir fixture 缺失、appliesTo 列表正则吞 `---` 的既有行为、reconcile 首次 seed 清空未落盘条目的既有语义、t 须同源），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第六十八批：app/workflow/ 全量（6 文件 1271 行 + 9 builtin 脚本）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-68 wrappers` gen+a–d 段）：

- `workflowRegistry.ts`：九个 builtin 脚本的生成嵌入（`?raw` 导入逐字生成）、启动时 parseMeta 校验抛错、listBuiltins 排序、getBuiltin、resolveUserWorkflow（名称白名单正则、homeDir/workflows 读取、Bun.file 文本）、parseMeta（export const meta 字面量解析、phases 数组提取、whenToUse/phases 缺省 undefined）。
- `workflowSandboxWorker.ts`：WORKFLOW_SANDBOX_WORKER_SOURCE 常量——由生成脚本按模板字面量语义解转义原文求值（`\\n`/`\\w` 等转义折叠）后 JSON 嵌入，与 TS 运行时字符串逐字一致（冒烟直接比对 3660 字符相等）；沙箱含 MiniURL、call/notify 通道、buildSandbox 钩子面、stripMetaExport。
- `workflowRuntime.ts` 全量：executeWorkflow（Semaphore 并发上限 hardwareConcurrency 派生、agent/phase/log/readFile/writeFile/glob/exists/fetch/search/exec 十一钩子、worker 消息桥、deadline+abort 双路竞速、postReply 失败降级、finally terminate)、spawnAgent（schema 提示拼装、caller 模型解析、subagents.run、JSON 结果三级解析回退）、resolveInWorkspace（绝对路径/../段拒绝与根前缀校验）、globToRegex/translateGlob、walkDir 忽略表、linkSignals、错误形状互转。
- `workflowService.ts`：WorkflowService（wf_N 计数 runId、50 条保留修剪、runWorkflow 状态机 completed/failed/cancelled 与 deadline 原因甄别、wait 的 timeout 竞速、cancel 的 5s settle 宽限与强制收尾、dispose 时 abort 全部 running、listBuiltins 懒加载）。
- `tools/workflow.ts`：WorkflowTool（zod 输入 schema + toInputJsonSchema 参数、run/status/wait/cancel 四操作、name/script 互斥、builtin 与 user workflow 双路解析、formatStatus 格式化、registerAgentToolService 注册（when: agentId===main，懒委托））、workflow.md 描述生成嵌入。
- `workflowTypes.ts` 纯类型（无运行时）。

适配声明（等价范围）：

- builtin 脚本与 workflow.md 经生成脚本逐字嵌入（与 TS `?raw` 导入一致）；沙箱 worker 源码经模板字面量解转义生成嵌入（已逐字比对一致）。
- `registerAgentToolService`（agent/toolRegistry）懒 require 委托 TS 模块，失败静默跳过（工具注册表本体归 agent 批次；WorkflowTool 直构不受影响）。
- runtime 的 `t` 直用 kimi-i18n 同源懒加载（与 memory 批同法）；`navigator.hardwareConcurrency` 经 typeof 守卫取值（bun/node ≥21 均有 navigator，结果一致）。
- execHook 保留 Bun.spawn 逐字（bun 下正常、node 下 ReferenceError 被 catch 降级 exitCode 1，与 TS-under-node 行为一致）。

验证：新增冒烟 `.tmp/smoke_app68.mjs`（已入回收站），双侧对拍 **76/76 PASS**（exit 0，真实 node:worker_threads eval 沙箱双侧运行）。覆盖：registry 九内置与 parseMeta 四态、沙箱源码逐字相等、runtime（basic/phase/agent/schema JSON/io 钩子全集/路径逃逸/脚本错误/parallel/空 prompt）、WorkflowService（completed/wait-timeout/cancel/deadline-failed/listBuiltins）、WorkflowTool（参数 schema 深比、run 双路与三拒、status 两态、wait completed 格式、cancel、unknown）。冒烟中 3 处失败经核为冒烟/拼接错误（模板字面量原文与求值混淆、pathe 正斜杠与 node 反斜杠混比、parseMeta 函数声明顺序），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第六十九批：app/managedPolicy/ 全量（6 文件 1243 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-69 wrappers` a–d 段；examples/managed-policy 示例目录不在 src 范围内不移植）：

- `errors.ts`（ManagedPolicyErrors 双码错误域，守卫式与生成表一致）、`managedPolicy.ts` 余部（IManagedPolicyOptions 令牌、MANAGED_INSTRUCTIONS_HEADER/MAX_BYTES、双 MCP source id 常量、EMPTY_MANAGED_POLICY、withManagedInstructions、modelPolicyViolation、isMcpServerAllowedByPolicy、permissionModePolicyViolation；blockedErrorMessage/isPluginAllowedByPolicy/matchesPattern 已在第61a段移植不重复）。
- `policySchema.ts`：PolicyFileSchema 六域 zod 结构（models/permission/hooks/tools/mcp/plugins，DefaultPermissionModeSchema 与 HOOK_EVENT_TYPES 枚举）、parseManagedPolicy 的 snake→camel transformPlainObject 映射与 collectUnknownKeys 递归收集（ZodOptional 解包 + ZodObject 形状下钻、排序输出）。
- `trust.ts`：IManagedPolicyTrustChecker 令牌、posixTrustViolation（symlink/类型/uid/0o022 组写位含八进制格式化）、windowsTrustViolation、createStatTrustChecker（lstatSync 异常即违规消息）、ManagedPolicyTrustCheckerService 按 platform 分派、App 域注册。
- `managedPlugins.ts`：loadManagedPlugins 全量（plugins 目录信任门、条目排序与点文件过滤、整树 collectTreePaths 信任校验、非目录条目跳过、manifest 双路径解析、validateManifestPaths 的 skills/agents/commands/interface.locales/mcpServers 路径 containment 与类型断言、systemPrompt 内联+文件双路与 32KB 双限、重复 id 拒绝、policy 过滤后 loadedFiles 仍记录）。
- `managedPolicyService.ts` 全量：ManagedPolicyService（rootDir 默认三平台路径、watch 懒委托 human watch 的 150ms debounce reload、snapshot 十四字段投影、loadSnapshot 全链：root 信任门、config.d/rules 双目录文件收集、候选文件逐个信任判定与 skipped 记录、mergeManagedToml 的 hooks/rules 数组拼接语义、transformTomlData + 逐域 validateDomain、policy.toml 解析与 unknownKeys 诊断、default_permission_mode 与 allowed_modes 冲突诊断、mcp.json 的 stdio cwd resolvePath 改写、instructions 组装（AGENTS.md/rules/plugins 系统提示上限校验）、pinnedKeys 叶子收集、reload 失败保留旧 snapshot 并 reject）、resolveManagedRoot 导出、DefaultManagedPolicyOptions 空类注册。

适配声明（等价范围）：

- `PERMISSION_SECTION` 常量（`'permission'`，值已核对 agent/permissionRules/configSection.ts）于本批注入；`PermissionRuleSchema` 与 `McpServerConfigEntrySchema` 经懒 require 委托 TS 模块（agent/mcpCore 批次后可直连）；`watch` 经懒 require human/utils/watch（与 ConfigService 同法，human 批次落地本体）。
- `IManagedPolicyOptions` 令牌（`'managedPolicyOptions'`，名已核对）于本批定义；DefaultManagedPolicyOptions 空类本地定义（TS 同为仅 brand 的空类）。

验证：新增冒烟 `.tmp/smoke_app69.mjs`（已入回收站），双侧对拍 **88/88 PASS**（exit 0）。覆盖：策略纯函数矩阵（model 三拒一过、mcp/plugin 门禁、permission 三态、instructions 拼接四态）、schema camel 变换与 unknownKeys 双层、trust 两 OS 规则与真实文件 checker、loadManagedPlugins 七场景（无目录/合法/策略拒绝仍 loaded/systemPrompt 双路拼接/containment 抛错/信任跳过/重复 id）、ManagedPolicyService（缺失根空快照、不可信根跳过、happy 全链：fragment 覆盖/ hooks 解析/instructions 组装/plugins 过滤/mcp cwd 改写/pinnedKeys、reload 生效、无效 reload 保 snapshot）。冒烟中 2 处失败经核为冒烟错误（resolveManagedRoot 归属 service 文件、glob `bad-*` 不匹配 `badplug`），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第七十批：app/sessionExport/ 全量（7 文件 1217 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-70 wrappers` a–d 段；ISessionExportService 令牌第60c段已定义不重复）：

- `errors.ts`（SessionExportErrors 四码错误域，守卫式与生成表一致）、`sessionExport.ts` 类型面（ShellEnvironment/ExportSessionPayload/Manifest/Stats 等纯类型）。
- `file-source.ts` 全量：exportErrnoCode/isTransientExportLockError（EPERM|EBUSY|EACCES）、openExportFile（指数退避重试上限 500ms、错误 path 注记）、openZipSource（bigint stat、非文件 FS_IS_DIRECTORY、size 安全整数校验、空文件零长流、identity{dev,ino} 与 sourcePath、close 幂等）。
- `manifest.ts`：buildExportManifest（WIRE_PROTOCOL_VERSION 默认、os/nodejsVersion、first/last activity ISO 转换、undefined 键保留语义）。
- `wire-scan.ts`：scanSessionWire（根 wire.jsonl + agents/ 递归收集、逐文件流式 readline 扫描、turn_begin 的 lastUserMessage 与首个非空 userInput、min/max 时间聚合）、normalizeTimestampMs（秒/毫秒双界与非有限/非正过滤）。
- `zip.ts` 全量：collectFilesRecursive（skipDirs 与排序）、writeExportZip（yazl lazy 流激活/释放串行 close 队列、output 错误三路监听、tempdir+rename 原子落盘、abort 中止、失败时 unusedSources 全量回收、conflicting source 的路径相等与 dev+ino 同文件双判、返回条目序 manifest 优先）。
- `sessionExportService.ts` 全量：SessionExportService（版本空白守卫、summary 缺失与 globalLogOnly 双路、flushLiveSession 的 metadata/log/wire 三路 flush 与 warnIfFails 重试、preview 的相对路径投影）、exportSessionDirectory（log slot 三路打开与 transferred 追踪、排除目录过滤、失败文件逐个省略重试上限 8 且 core 条目不可跳、manifest 随 skippedFiles 动态重建、defaultExportZipName 时间戳命名）、addressing 助手切片（workspacePersistenceScope/sessionScopeOf/sessionDirOf，值已核对）与常量 FILE_HISTORY_BLOB_PREFIX/SESSION_PRESENCE_DIR。

验证：新增冒烟 `.tmp/smoke_app70.mjs`（已入回收站），双侧对拍 **50/50 PASS**（exit 0，yauzl 读回校验 zip 内容）。覆盖：manifest 两态、wire-scan 聚合与时间戳六值、file-source 五场景、zip 四场景（collect 跳过目录/多源写入内容比对/输出冲突保原文件/abort 不留产物）、exportSessionDirectory 三场景（正常条目与 manifest 字段/空会话 NOT_FOUND/global-only）、service 三路径（缺版本/不存在/happy+preview）。冒烟中 1 处失败经核为路径分隔符比较错误（pathe 正斜杠 vs node 反斜杠），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第七十一批：app/git/ 全量（4 文件 1087 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-71 wrappers` a–c 段）：

- `git.ts`：九个 fs* zod schema（status 八枚举、pullRequest、lookup 状态、status/batch request-response、diff request-response）与 IGitService 令牌（`gitService`）。
- `gitParsers.ts` 全量：parsePorcelain（`## ` 分支头解析含 ahead/behind/upstream/detached/No-commits-yet、XY 折叠全表含 rename 双记录跳过、filter 与 pathPrefix 切片）、parseNumstat（二进制 `-` 归零）、countTextLines（前 8KB NUL 二进制探针、末尾换行计数）、parsePullRequest（draft 归一化、number/url/state 严格校验、isSafeHttpUrl 控制字符排除）。
- `workTree.ts` 全量：findGitWorkTree/findNearestGitMarker 向上查找、probeGitControlDir（目录直认与 gitdir 指针解析含 BOM/首行裁剪）、locateCheckout 全链（directory+HEAD→groupedAt、pointer 的 small-file 与 gitDir 实体校验、worktrees 子目录的 backpointer/commondir 双校验、mainCheckout pointsTo、core.bare 与 core.worktree 两路挽回、六种 own/rejected reason 的 Degraded 分界）、parseCoreConfig（section 追踪与 bare 真值行）、readSmallText 上限门、realpathOrEmpty 失败降级。
- `gitService.ts` 全量：GitService（status 的 scopeToCwd 前缀、numstat 与 untracked 并行统计及 failures 聚合、PR 查询的 includePullRequest 三态写入、untrackedAdditions 的 8 路并发与 2000 文件/1MB 双限、pullRequestLookup 的 detached 空分支短路、diff 的 untracked/no-head 走 no-index 双路与空结果的存在性核验、readPullRequest 的 60s TTL 与 64 条 LRU、runCommand 的 localProgramPath 寻址与 lease spawn、collect 的 1MB 截断与 UTF-8 尾裁、classifyPullRequestLookup 四分类、gitUnavailable 错误构造）。
- 附带移植 `environment/programPath.ts` 本体（resolveProgramPath：含分隔符强制绝对路径与 cwd 内拒绝、PATHEXT 候选、PATH 逐项可执行探测）——此前第65/64批为懒 require，本批落地后 gitService 直用同源实现；64/65/68 批的 `acv2LocateCheckout`/`acv2WorkTree()` 懒 require 保留不动（仍调用同一 TS 模块，行为一致，台账在此声明直连化延期至收口）。

验证：新增冒烟 `.tmp/smoke_app71.mjs`（已入回收站），双侧对拍 **76/76 PASS**（exit 0，fake spawn 路由 + 真实 .git fixture）。覆盖：parsers 全矩阵（porcelain 五头形态与 XY 全表、numstat、countTextLines 五态、parsePullRequest 六拒一过）、schema 八判、resolveProgramPath 四拒一过、workTree 七场景（plain grouped/linked pointer+commondir/invalid marker/no-HEAD/not-a-repo/backpointer mismatch/findGitWorkTree 向上与相对拒绝）、GitService（status 全量统计含 untracked 3 行、scoped+filter、PR found/draft 与缓存命中、detached none、unavailable/none/failed-parse 三分类、diff tracked 与 untracked 双路、not-a-repo 错误、findWorkTree 委托）。冒烟中 26 处失败经核为冒烟 fixture 错误（unborn 头不设 upstream、短路径与长路径/正反斜杠混比、gh 程序名匹配须容忍 .exe 后缀、diff 路由须按目标文件分流），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第七十二批：mcpConfig + mcpManagement + session/mcp + mcpCore 全量（27 文件 6387 行，含 mcpRegistry 177 行与 configView 18 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-72 wrappers` a–h 段）：

- `mcpCore/config-schema.ts` 三传输 schema 与 preprocess 补默认此前批次已在 RS（守卫引用不重注册）；`config-override.ts` 的 McpServerOverrideSchema（looseObject+superRefine 未知键拒绝）与 McpServerConfigEntrySchema（union：完整 config 优先）本批补齐，isMcpServerConfig 沿用既有导出。
- `mcpCore/types.ts` 的 assertMcpInputSchema、`schema-compaction.ts` 全量（首句截断与三键丢弃）、`configView.ts` 全量（env/headers 脱敏为 envKeys/headerKeys）、`client-shared.ts` 全量（McpClassifiedStartupError、classify/isMcp* 四判、probeMcpLiveness、toMcp* 三路转换、McpToolListChangeSource 基类）、`client-remote.ts` 全量（bearer 头替换与 auth-static/auth-oauth 分类）、`refCountedPool.ts` 全量（holders 引注与等配置复用跳过）。
- `mcpCore/oauth/` 全量：store（sanitizeStoreKey/canonicalMcpOAuthResource/mcpOAuthStoreKey 的 sha256 逐字）、coordinator、connectionBinding（守卫链与 pending settle 等待）、provider（类 McpOAuthClientProvider，OAuthTokenTransaction 与 OAuthTokensSchema 经 require `@moonshot-ai/kimi-code-oauth` 与 SDK shared/auth，bun 实测可达）、callback-server（真实 node:http 监听与 host 校验、四路响应）、service（类 McpOAuthService：registry/tokenState/sweep/refresh 去重/invalidate/scoped invalidate/scheduleRefresh 提前量编排、beginAuthorization 的 attach 引用计数与 deadline 取消、AlreadyAuthorizedError）。
- `mcpCore/client-http.ts`、`client-sse.ts`、`client-stdio.ts` 全量：三 client 的 connect/started/closed 状态机与 SessionEvidence 边沿（http 的 hard/weak 分流、sse 的 terminal 判定、stdio 的 stderr 快照证据）、EnvironmentStdioTransport（acquireWhenReady 接线、cwd/env 分派、terminate 三段与 process group 轮询）、StdioFrameBuffer 与 BoundedTail、mergeStdioEnv、classifyStdioStartupError。SDK 子路径 `@modelcontextprotocol/sdk/client/*`、`shared/stdio.js` 均经 require（实测 bun 可达）。
- `mcpCore/connection-manager.ts` 全量：类 McpConnectionManager 八态状态机（transition/planTransition 全事件表、attemptId 递增规则、双 client 关闭时机、failureTarget 分级、稳定清零 streak、指数退避乘随机、reconcile 定时器、toolsChanged 合并刷新、probe 探活、markNeedsAuth 全守卫、upsert/retireEntry、reconnect/not-found 与 disabled 守卫、createClient 三路、resolveOAuthProvider、discoverTools 的 compact 遥测）与 mcpServerConfigsEqual/stableConfigJson、withTimeout。
- `app/mcpConfig/` 全量：configSection 的 registerConfigSection('mcp', ...) 注册（此前仅常数与 schema 导出，本批真注册，guard 防重复）、McpConfigStore（串行 mutate 尾链与 onDidWrite、mcp.json 读写与错误文案、令牌 `mcpConfigStore`）、configLoader（四层加载、policy 过滤、origins 打标、stdioCwdBase 归一、mergeMcpServerEntries）、oauthStore（aes-256-gcm 加密 blob、机器指纹派生键、createMcpOAuthStore 与 McpOAuthStoreAdapter，令牌 `mcpOAuthStore`）、oauthService 令牌 `mcpOAuthService` 与 AppMcpOAuthService（identity 就绪后 sweep）。
- `session/mcp/`：ephemeralMcpServers/sessionMcpHandle/mcpSource/mergedConnectionView 的导出此前已在 RS（探针确认 MCP_SOURCE_PRIORITY、ISessionMcpHandle 等种子与类齐全，本批不重定义）；补 sessionMcpService 全量（类 SessionMcpService：source 注册/启停、managed 保留守卫、policy 过滤、baseline 冻结、runtime upsert、acquire 代次调度、disposeAsync 逆序 detach；令牌 ISessionMcpService 为 ISessionMcpHandle 同对象别名，与 TS 一致）。
- `app/mcpRegistry/` 全量（mcpManagement 的依赖闭包）：IMcpRegistryService 令牌（`mcpRegistryService`）与 McpRegistryService（无 cwd 的 global 两层合并、可信项目目录分支、plugin 条目追加、resolveRuntimeTarget 的 global 优先）。
- `app/mcpManagement/` 全量：McpManagementService（list/get/add/update/remove/test 的 policy 与 read-only 守卫、withProbe 临时 manager、listAuthStatuses/inspectServers 的离线判定与探针合并、begin/complete/cancel/reset 的 OAuth 流管理与 idle 定时器、mcpServerId/describeMcpServerLocator/selectServerDescriptors/configuredMcpAuthState/standaloneTestResult）；IMcpManagementService 令牌此前已在 RS，守卫复用。

验证：新增冒烟 `.tmp/smoke_app72.mjs`（已入回收站），双侧对拍 **209/209 PASS**（exit 0）。覆盖：schema preprocess 与 override union、assertMcpInputSchema、compact 首句/长截断、toMcpToolResult 三路、remote headers bearer 替换、probeMcpLiveness 六态、classify 四判、sanitizeStoreKey/canonical/storeKey（跨侧 sha256 逐字）、BoundedTail/StdioFrameBuffer/mergeStdioEnv、configView、configsEqual、coordinator 广播、McpConfigStore 全生命周期（假 storage）、configLoader 四层与 origins 与 stdioCwd 归一（真 tmp 目录 + 假 fs）、McpConnectionManager 的 disabled/无环境 failed/reconnect 守卫/deferred 默认、RefCountedMcpServerPool 引注、加密 store 往返与腐败不可读、provider metadata/state/verifier/stale 注册、McpOAuthService tokenState/meta/sweep/invalidate/refresh 守卫、connectionBinding 守卫链、CallbackServer 真 HTTP 四路（code/error/404/close）、SessionMcpService 的 source 生命周期与 baseline、McpRegistryService 三路、McpManagementService 的 list/add/test/auth 流全路径。冒烟中 7 处失败经核为 fixture 错误（SDK ESM/CJS 双实例 instanceof 须按侧取类构造、sanitize 对 `.hidden` 先替换后判点、loader fake fs 须抛 HostFsError、listServers 的 mutable 直通预期、testServer 无 resolver 时 acquireWhenReady 报错、dispose 取消须在未完成的流上触发），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第七十三批：app/ 剩余小目录全量（sessionLegacy/sessionPresence/task/projectAliases/projectSessions/hostFolderBrowser/feature/edit/workspaceLifecycle/gateway/authLegacy/bashParser/llmProtocol/file + addressing 补缺，31 文件 2386 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-73 wrappers` a1–g 段）：

- `sessionLegacy/`：sessionProtocol 全部 zod schema（goal 配对 refine、permissionRule、strict profile 请求）与 SessionLegacyService（令牌 `sessionLegacyService`；resume→ensureMainAgent→handleOf 链；IAgentGoalService 令牌经懒 require TS `features/goal/goalService.ts`，features/goal 本体未移植期间真实 DI 解析延期，台账声明与既往懒委托同类）。
- `sessionPresence/`：常量 SESSION_PRESENCE_DIR 与 SessionPresenceService 全量（令牌 `sessionPresence` 此前已在 RS，守卫复用）：staged 写入后 rename 的 marker 文件、`process.on('exit')` 清理、holdOpen 引用计数、sessionsUnder 的 workspaceRootKey 双写比对与 canonical 缓存、hasLiveMarker 的自有进程豁免与死 marker 回收、staged TTL 清理；附带补 `project/sessionLifecycle/internal/addressing.ts` 的 workspacePersistenceScope/projectPersistenceScope/agentScopeOf/legacySessionMetaScopeOf 四导出（sessionDirOf/sessionScopeOf 此前已在 RS）。
- `task/`：TERMINAL_TASK_STATES、TaskCancelledError、令牌 `taskService` 与 TaskService（RunHandle/DeferHandle 双句柄：running 先行转换、output 的终态门、abort 原因透传、defer 的 resolve/reject/cancel 互斥、trackDisposable/markAsDisposed 接线）。
- `projectAliases/`：令牌 `workspaceAliases` 与 WorkspaceAliasesService 全量（catalog 与 sessionIndex 双缓存、invalidationGeneration 重跑循环、store.onDidChange 与 appendLogs.onDidWrite 双失效源、catalogMergePrimed 一次性预热、storage.size 门控的 index 缓存）；`projectSessions/`：常量 RECENT_SESSIONS_LIMIT=20、令牌 `workspaceSessions` 与 WorkspaceSessionsService 全量（listRecent/count 别名展开、listForWorkdir 的 100 页扫描与 ranIn 过滤、limit 命中即 nextCursor、missing 目录双路）。
- `hostFolderBrowser/`：五 schema 与三错误类（HostFolderNotAbsolute/NotFound/Permission，码取 CoreErrors/FsErrors）、令牌 `hostFolderBrowser` 与 HostFolderBrowser（realpath 后盘根补 sep、仅目录条目、点开头沉底排序、parent 根判定、home 的 recent_roots 前 8）。
- `feature/`：FeatureServiceContribution collection（`feature-service`，重复贡献校验文案逐字）、令牌 `featureManager` 与 FeatureManagerService（provideUnit 的双签名分派与前任 dispose、units 的 uid 容错读取、updateUnit 未托管错误、onDidChangeUnits 事件）；冒烟仅覆盖接线面（provideUnit 的 fiber runtime 集成属第50批已验范围）。
- `edit/`：TextModel（CRLF 视图与 materialize 回写、非重叠计数）、EditService（replace_all 双路与两错误文案逐字）、令牌 `fileEditService` 与 FileEditService（strict+preserveBOM 读取、EISDIR 识别文案、错误透传）。
- `workspaceLifecycle/`：WorkspaceLifecycleService 全量（令牌 `workspaceLifecycleService` 此前已在 RS，守卫复用）：handlerFor 的 lease 替换释放、handleOf 的 controllers/handles/leases 三表、accessor 仅放行 ISessionLifecycleService 的 BugIndicatingError、onDidMaterializeHandler、handlers/sessions 双 registry。
- `gateway/`：令牌 `restGateway`/`wsGateway` 与 RestGateway（prompt/steer 经 loopUserEntry 与 promptHandle.launched 的三段等待、unknown session/agent 双错误码、cancel 透传、getStatus、flushLogs 双路）与 WSGateway（connections 集合、broadcast 空实现）。
- `authLegacy/`：三 schema 与令牌 `authLegacyService`、AuthLegacyService（config.ready 等待、providers/models/default 三段取值、resolveModelForReady 经既有 `acv2ModelAuth()` 懒助手直连 TS llm-adapter、managed provider 名经 require `@moonshot-ai/kimi-code-oauth` 的 KIMI_CODE_PROVIDER_NAME、status 失败回退未登录）。
- `bashParser/`：令牌 `bashParserService`、normalizeBashCommandName 与 BashParserService（`@moonshot-ai/tree-sitter-bash` 经 require 实测可达；snapshot 的显式栈后序重建与 aborted 透传）。
- `file/`：FileErrors 错误域（守卫注册防重复）、fileMetaSchema、FILE_ID_REGEX/isFileId、FileError/fileNotFoundError/isFileError 与 FileServiceImpl 全量（令牌 `fileService` 此前已在 RS，守卫复用）：计数流 save 的失败回滚、index 的 corrupt 备份与 orphan 清理、expired 修剪与写串行链、get 的 range 流。
- `llmProtocol/` 三文件为纯 re-export：APIEmptyResponseError/APIStatusError/ChatProviderError（contract/errors）、createUserMessage/extractText（contract/message）、inputTotal（human/llm/usage）经懒 require TS 原模块赋值，失败回退 undefined（llm-adapter/human 本体批次直连化时改直引，台账声明）。

验证：新增冒烟 `.tmp/smoke_app73.mjs`（已入回收站），双侧对拍 **125/125 PASS**（exit 0）。覆盖：protocol/authLegacy/browse/fileMeta 四 schema 组、folder 三错误类、fileId 正则五判、normalizeBashCommandName 五判、addressing 五式、llmProtocol 六导出种类、TaskService 的 run/defer/cancel/dispose 全路、TextModel CRLF 与重叠计数、EditService 四路、FileEditService 三路（假 fs）、HostFolderBrowser 真目录浏览与三错误、FileServiceImpl 的 save/get/range/delete/expired/corrupt 四恢复路（假 blob store）、SessionPresenceService 的 marker 写/读/死回收/排除语义（真 tmp 目录）、WorkspaceAliasesService 双失效、WorkspaceSessionsService 分页与 missing 双路、FeatureManagerService 接线守卫、WorkspaceLifecycleService 的 lease 替换与三表释放、gateway prompt/steer/cancel/flush（假 loop）、authLegacy 双快照、bashParser 真解析、sessionLegacy 缺失会话错误。冒烟中 7 处失败经核为 fixture 错误（输出事件的同步竞态、TERMINAL 常量须从 task.ts 导入、llmProtocol 三模块须合并、SessionPresence markerNames 误读目录、storage fake 缺 read、双侧令牌须各喂各侧、Event 订阅返回对象非函数、loopUserEntry 的 meta 落 attributes、Bash 根节点为 list、resumeSessionById 的 telemetry/sessionManager 链须通用假件），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第七十四批：agent/ 叶子子系统群（injection/llmRequester/scopeContext/state/command/permissionGate/subagentModelsReminder/pluginCommand/actorService/toolActivation/tokenCounting/agentContext/testScopeGuard/interruptionReminder/fileCapture/checkpoint，26 文件 2312 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-74 wrappers` a–h 段；跨批次令牌先行声明见段首注释，字符串均已对 TS 源码核对）：

- `injection/renderedLines.ts` 全量：模块级 rendered Map（32 会话/1024 行双上限逐 older 淘汰）、sha256 前 16 hex 指纹（trim+lower）。
- `llmRequester/configSection.ts` 全量：LLM_REQUESTER_SECTION='llmRequester'、env KIMI_LLM_REQUEST_BYTE_BUDGET 的正整数解析、guard 注册分节（defaultValue {}）、resolveRequestByteBudget 32MiB 默认。
- `scopeContext/scopeContext.ts`：IAgentScopeContext 令牌与 makeAgentScopeContext 此前已在 RS，本批只补 agentContextOfScope/agentContextOf/tryAgentContextOf 三助手（guard）。
- `state/`：IAgentStateService 令牌此前已在 RS，补 AgentStateService 全量（extends StateRegistry，inspectScope 类字段 'agent'、inspectParent 注入、replayable meta 的 contribute/withdraw 双监听与 contribute 抛错回滚、模块 'state' 注册）。
- `command/`：CommandContribution collection（'command'）、IAgentCommandService 令牌（'agentCommandService'）与 AgentCommandService 全量（list 按名去重后写者胜、run 的 REQUEST_INVALID 与 invokeFunction 注入、contributions.onDidChange 转发、模块 'command' 注册）。
- `permissionGate/`：IAgentPermissionGate 令牌（'agentPermissionGate'）与 AgentPermissionGate 全量（onBeforeExecuteTool 订阅 adjudicate、data() 拼装、telemetry.track2 字段逐字、ask/approve/veto 三路、authorize 复用 resolvePermissionResolution）。
- `subagentModelsReminder/`：IAgentSubagentModelsReminderService 令牌（'agentSubagentModelsReminderService'）、变体常量与 AgentSubagentModelsReminderService 全量（profileName 门、Agent/AgentSwarm/TowerSpawn 三工具任一活跃、disclosure 同值抑制、default 标记与 changed 前缀渲染、撤回文案、模块 'subagent' 注册）。
- `pluginCommand/`：PluginCommandActivated 事件类（AgentEvent2 子类，type='plugin_command.activated'，observable=true）、IAgentPluginCommandService 令牌（'agentPluginCommandService'）与 AgentPluginCommandService 全量（listPluginCommands 查找与双冒号错误、expandCommandArguments 展开、dispatcher.dispatch、loop.submit 的 origin 形状、仅主 agent 的 promptMetadataTextFromText 更新、模块 'pluginCommand' 注册）。
- `actorService/agentActorService.ts` 全量：抽象基类 AgentActorService（attachActor 的 context 闭包组、createActor 经懒 require `@moonshot-ai/agent-core-v2/human/xstate2`——human 本体移植前通用回退为抛错、durable 的 previous 去重与首帧抑制、participant 组装、restorePhase==='ready' 的 queueMicrotask 晚attach 与 disposed 竞态、afterRestore 路径、_register 的五步释放序）。
- `toolActivation/`：IAgentToolActivationService 令牌（'agentToolActivationService'）、isToolAvailable（requiredEnvironmentCapabilities 与 inspect().connect 双探针、when 门）、toActiveToolDescriptions（name 排序、select_tools 的 disclosure 回退、parameters structuredClone、deferred 键恒写）与 AgentToolActivationService 全量（AgentStatusUpdated 与 ToolsSet/ResetActiveTools——后二者经懒 require TS profile/profileOps 取类，失败不订阅、contributions.onDidChange 的 add/remove 分派、activateRecords 的 workspaceVeto/profile 双门与 resolve 已注册跳过、deactivateRecord、模块 'toolActivation' 注册；isToolActive 走既有懒 require evaluate.ts 助手，失败回退 disallowedTools 判定，toolPolicy 本体批次直连化延期台账声明）。
- `tokenCounting/`：configSection 的 TokenCountingConfigSchema/bindings 此前已在 RS，本批 guard 真注册 'tokenCounting' 分节；tailAnchor 全量（shouldReanchorTail、1200 字截断、planTailContract 的 lastInjected 抑制）；tokenCountingOps 的事件类此前已在 RS，补 anchorsEqual（引用同一性语义）与 normalizeAnchorLength；tokenCounting.ts 纯类型无运行时导出。
- `agentContext/`：AgentSpaceImpl 全量（guard 定义，makeAgentScopeContext 的 space._bindContext 目标）：instances/leases/retired/disposed 四表、use 的同步与 Promise 双路释放、ensureModel 六守卫（dead/host/active/context/applier 覆盖双向校验）、bridge 四方法、retireModel/_kill、disposeEntry 的 Promise 拒绝转 onUnexpectedError、agentSpaceOf 守卫文案。
- `testScopeGuard/`：六常量正则组与纯函数全量（normalizeDirectory、repositoryRootOf 经 findUpwardRoot、runsFromWorkspaceRoot 的 cd 三态、wholeSuiteRunWarning 的分段匹配与 narrowing flag 豁免、renderReminder 全文）与 IAgentTestScopeGuardService 令牌（'agentTestScopeGuardService'）、AgentTestScopeGuardService（parseBooleanEnv !== false 启用、onDidExecuteTool.register('test-scope-guard') 先观察后 next、warnedThisTurn 的 turn.started 复位、repositoryRootPromise 缓存、模块 'testScopeGuard' 注册）。
- `interruptionReminder/`：IAgentInterruptionReminderService 令牌（'agentInterruptionReminderService'）、两事件类（type/durable/schema）、interruptionReminderKey 的 defineState 链（replayable+undoable+双 on 折叠，consumed 时原样返回）、AgentInterruptionReminderService 全量（notifyUserCancellation 双 dispatch、TurnEnded 的 cancelled+user_cancelled 双门、lastComparableMessage 的空 user 与 vacuous assistant 跳过——isVacuousContentPart 经懒 require TS vacuouseContent，失败回退 false、injection origin 去重、reminder.notify 变体、dispatch 失败 warn、模块 'interruptionReminder' 注册）。
- `fileCapture/`：IAgentFileCaptureService 令牌（'agentFileCaptureService'）、warnMissingFileCaptureOnce（WeakSet 一次性）、sha256Hex、readCapturedFile 全量（stat 三态、oversize 先行、verifyExactSize/restatOnOversize 双选项、读后比对）与 AgentFileCaptureService 全量（64 calls 上限逐 older、pre/post 两阶段键、bytes/missing/oversize 三复用门、unreadable 不缓存、post 清 pre、clearCall、dispose 清表）。
- `checkpoint/checkpointService.ts` 全量：CHECKPOINT_MAX_FILE_BYTES/TURNS 双常量、CheckpointRestored 事件类（type/object observable）、IAgentCheckpointService 令牌（'agentCheckpointService'）与 AgentCheckpointService（OPERATION_LOG_FLAG_ID 启用时零注册早退——flag id 经预声明常量 'operation_log'、storageScope=agent.scope('checkpoints')、onWillExecuteTool 的 writePaths 收集与 waitUntil、onDidExecuteTool.register('checkpoint-after') 的 afterSha 记录、undoRegistry.register 的 reconcileAfterUndo、ensureGroup 的 20 turn 按 turnId 升序淘汰、captureFile 的 blob 落 storage 与三态 existed、restoreAfterUndo 的 guarded/manual_edit 冲突判定与 outcomes 去重、restoreFile 五路结局、discardBlobs/clearScope、dispose 返回 clearScope 的 Promise、collectWritePaths、模块 'checkpoint' 注册）。

验证：新增冒烟 `.tmp/smoke_app74.mjs`（已入回收站），双侧对拍 **70/70 PASS**（exit 0）。覆盖：renderedLines 指纹与 1024 淘汰、llmRequester 解析、tailAnchor/contract 三组、normalizeDirectory 与 runsFromWorkspaceRoot 五判、wholeSuiteRunWarning 七判、isToolAvailable 五判、toActiveToolDescriptions 排序/克隆、AgentStateService 双监听与回滚、AgentCommandService 去重与转发、AgentPermissionGate 三路裁决、subagentModelsReminder 四态注入、pluginCommand 激活与未找到、toolActivation 注册/注销、tokenCounting env 解析、AgentSpaceImpl 六守卫与 lease 生命周期、testScopeGuard 三段观察（真 .git 目录）、interruptionReminder 双 dispatch 与 TurnEnded 门、fileCapture 缓存六路、readCapturedFile 四态（含真实 sha256 值断言）、checkpoint 的 capture→afterSha→undo 恢复与 dispose 清域、actorService 的 xstate2 真 actor 双路。冒烟中 7 处失败经核为 fixture 错误（Event 订阅返回对象非函数、contribute 订阅返回 IDisposable、输出列表含 '- mini' 末行无换行、cd .. 相对目标按设计不算根、undefined callId 亦计读次数），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第七十五批：agent/ 次级叶子子系统群（guardian/userTool/interaction/blob/shellCommand/permissionMode/toolApproval/modeMutex/progressTrack，26 文件 2665 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-75 wrappers` a–g 段；跨批次令牌预声明：IAgentSpecService/IAgentSwarmService/IAgentHelloWorldService/IAgentTowerService/IAgentSuperAgentModeService/IAgentToolResultTruncationService/IAgentGoalService，字符串均对 TS 源码核对）：

- `guardian/guardianService.ts` 全量：七常量、GuardianAssessment 事件类（type guardian.assessment，observable）、IAgentGuardianService 令牌（'agentGuardianService'）、parseAssessment（首 `{` 深度扫描截取、outcome 小写归一、默认 unknown/空 rationale）、GuardianService（enabled 读 KIMI_GUARDIAN===1、circuit 三路：3 连 deny 或 50 窗内 10 deny 开路、60s cooldown 后放行、recordAllow 复位、review 的 bypass/deny 默认高风险文案、buildReviewMessages 的 8 条×400 字转录与 2000 字 args 截断、system prompt 全文、模块 'guardian' 注册）。
- `userTool/`：IAgentUserToolService 令牌（'agentUserToolService'）、ToolsRegisterUserTool/ToolsUnregisterUserTool 双事件类（type/durable/schema）、userToolKey 的 defineState 链（immer original 等值跳过、注册对象四字段重建、注销守卫）、AgentUserToolService 全量（contributeState、afterRestore('user-tool') 恢复、register/inheritUserTools/unregister 三路 dispatch、applyRegister 的 resolveExecution 闭包与 source:'user' 注册、profile active 名增删、executeUserTool 的 user_tool_* id、interaction tags 组装含可选 turnId、abortable 与 signal.aborted 时的 respond 回执、模块 'userTool' 注册）。
- `interaction/`：engineMessages 全量（GoalPauseReason 九值常量、GOAL_PAUSE_REASONS_WITH_DETAIL 六项、withDetail 拼接、isGoalPauseReason 前缀判定、SUBAGENT_CANCELLATION_MESSAGES 四句与 trim 精确匹配）、reviewDecisions 全量（ReviewDecision 四值、Plan/Spec 别名同对象、legacy label 映射表、reviewDecisionFromLabel 三段判定、REVIEW_DECISION_LABELS）、interactionOps 两事件类（interaction.request/resolved 的 durable+schema，并先行 batch 已注册同名类时守卫不重定义不重注册——探针确认 RS 已有该二类，本批只补缺守卫）、interactionWiring 全量（attachInteractionAgent 转发、detach 的 agent_closed 批量响应、cancelInteractionsForTurn 的 turn_ended 响应、toolCallId 的 tag 优先 payload 回退）。approval.ts/question.ts 为纯类型无运行时导出。
- `blob/`：IAgentBlobService 令牌（'agentBlobService'）、BLOBREF_PROTOCOL/MISSING_MEDIA_PLACEHOLDER 双常量、ByteLruCache 全量（LRU 触摸刷新、超限逐 oldest 淘汰、超容量单条拒存、replace 字节数会计）、AgentBlobServiceImpl 全量（threshold getter 4096、storageScope=agentCtx.scope('blobs')、dehydrateParts 的 data URI 正则与 payload 长度门、sha256(payload 文本) 哈希、pendingWrites/cache/pending 三不重入、writeBlobs 的 pending 同引用清除、loadParts 的双 throwIfAborted 与 placeholder 回退、readBlob 的 pending/cache/store 三级与 abortable、mediaEntries 的任意容器 url 扫描；TS 源文件无 registerScopedService 故不注册，仅记录构造注入序）。
- `shellCommand/`：IAgentShellCommandService 令牌（'agentShellCommandService'）、ShellOutput/ShellStarted/ShellCompleted 三事件类（observable）、shellCommandTasksKey、AgentShellCommandService 全量（bash-input/bash-stdout/bash-stderr 的 escapeXml 追加形态、120s 前台超时、resolveExecution.isError 短路、onUpdate/onForegroundTaskStart 分派、truncateForModel 的 task_id 前缀后台化与 loop.submit steer、isError 且空输出时的 stderr 回填与 ShellOutput 补发、ShellCompleted 收尾、injected 选择式（truncated 或非错取 shaped.output 否则 stdout）、catch 的 message 追加与双事件、finally 的 controller/task 清理与 shell_command_finished 遥测、cancel 的 userCancellationReason、ensureBashTool 的 INTERNAL 错误、模块 'shellCommand' 注册）。
- `permissionMode/`：configSection 的 DEFAULT_PERMISSION_MODE_SECTION/DefaultPermissionModeSchema 此前已在 RS，本批 guard 真注册 'defaultPermissionMode' 分节；permissionModeOps 两事件/两 key（PermissionSetMode 的 type/durable/schema、permissionModeKey 与 permissionModeConfiguredKey 的 replayable 折叠）；injection/permissionModeInjection 全量（两 md 原文逐字嵌入——enter 416 字符、exit 198 字符，均以换行收尾；PERMISSION_MODE_INJECTION_VARIANT='permission_mode'；reminder 的 current===previous 时 positions 门与 auto 重播、切换时 lastMode 先行更新、enter/exit 分派）；permissionModeService 全量（IAgentPermissionModeService 令牌此前已在 RS；contributeState 三 key——profileManagedFallbackWarningsKey 经懒 require TS profile/profileOps，失败回退自建同名 key 台账声明；coordinator.join 条件注册；PERMISSION_MODE_REMINDER_ENV 门控 injection 注册；afterRestore('permissionMode.managed') 条件对齐；policy/pinnedMode/effectivePinnedMode/hasManagedConstraint/fallbackMode 五级取值；mode getter 的 violation 回退；applyStartupDefault 的托管分支；alignMode 的 Restored/Configured 双文案、warnings 集合追加与 WarningIssued dispatch（懒取类，失败跳过 dispatch 台账声明）；setMode 的 MANAGED_POLICY_BLOCKED 抛出；commitMode 的 configured 去重与双 dispatch 及 onDidChangeMode；setModeAndBroadcast 的主 agent 广播与 yolo_toggle/afk_toggle 遥测；profileName 经 ref() LiveRef；模块 'permissionMode' 注册）。
- `toolApproval/toolApprovalService.ts` 全量：PermissionApprovalRequested/Resolved 双事件类（observable）、AgentToolApprovalService（resolvePermissionResolution 四分支——approve 的 metadata 条件键、deny 的 denyToolExecution（第75批预声明的等价实现 {output,isError:true} 与 TS 逐字一致）、ask 转 requestToolApproval、result 直通 veto；requestToolApproval 的 nonInteractive 分流（resolveNonInteractive 或默认 deny 文案且 worker 指导后缀随 agentId）、display 的 generic 回退、approval_* id 与五标签 tags、PermissionApprovalRequested 先行 dispatch、abortable 等待的 catch 三路（respond cancelled、isUserCancellation 透传、error 遥测+Resolved(error)+resolveError 回退）、sessionApprovalRule 条件、Resolved(成功) 与 recordApprovalResult、permission_approval_result 遥测九字段、resolveApproval 回退、approved 返 undefined 否则拒绝 veto；formatApprovalRejectionMessage/formatDenyMessage 的 worker 指导后缀门（agentId!=='main'）、模块 'toolApproval' 注册）。
- `modeMutex/`：IAgentModeMutexService 令牌（'agentModeMutexService'）与 AgentModeMutexService 全量（CONFLICTS 六行冲突表逐字；七路 eventBus 订阅——六个 ModeEnter 事件类与 GoalUpdated 经懒 require 各 TS ops 模块，失败可达性逐项守卫跳过订阅的台账声明，features/ 本体批次直连化；activeModes 的 superagent→plan→spec→swarm→hello-world→tower 序；beforeTowerEnter；switchTo 的 transitionChain 串行与 runSwitchTo 的 spec-run 阻断、allowedPair（plan↔swarm/hello-world）、enter 失败回滚再入旧模式并 reportFailure、superagent refused 错误文案；leave/enter 六模式分派（plan/spec 经 state key active 判定——三 key 经懒 require TS ops，undefined 时 activeModes 跳过 plan/spec 而 enter 走直调的守卫分支）；evictConflictsOf 六路退出与 reportFailure 文案；pauseActiveGoal 的 active 门；模块 'modeMutex' 注册）。
- `progressTrack/`：isVerificationCommand（双正则）、EMPTY_SAMPLE/EMPTY_TRACKER 双常量（Sets 在构造时复制的隔离语义）、ProgressTracker 全量（scoreRound 的 discriminating 清债/ churn 计债双路、debtAge/blind 推进；scoreReceipt 的 command 分流与五路 switch；scoreCommand 的 mutation 练习判定、verifySeen/verifyPass 的 objective/regression 翻转、成功新命令 exploration、失败新命令计 exploration；noteMutatedPaths 的 basename≥3 门；noteAction 签名 `${toolName}\u0000${paths}` 去重）、EBM_REMINDER_VARIANT/EBM_BLIND_MUTATION_THRESHOLD 与提醒全文、IProgressTrackerService 令牌（'agentProgressTrackerService'）、ProgressTrackerService（hooks.onDidExecuteTool.register('progress-track') 先观察后 next、blindMutations≥3 的单回合一次注入、turn.started 复位、receiptFromContext 的 accesses 四操作映射、模块 'progressTrack' 注册）。

验证：新增冒烟 `.tmp/smoke_app75.mjs`（已入回收站），双侧对拍 **104/104 PASS**（exit 0）。覆盖：parseAssessment 五判、GoalPauseReason/Review 全量、ByteLruCache 四路、ProgressTracker 六轮脚本（blind/objective/regression/豁免练习/重复读）、GuardianService 全链（deny×3 开路、cooldown bypass、allow 复位、provider 失败 bypass、请求规格断言）、AgentUserToolService 的 register/execute（真 interactions facade 应答）/abort/inherit/restore、blob 的 dehydrate/writeBlobs/loadParts 三源与 placeholder、shellCommand 的 happy/backgrounded/throw/missing 四路与事件序、permissionMode 的 setMode 去重/injection 四步/托管阻断/align 回退告警/startup default、toolApproval 的四 kind 解析/双文案格式/交互 approve+session 规则+遥测/交互 reject/nonInteractive、modeMutex 的冲突表全序/allowed pair/回滚恢复/spec-run 阻断/GoalUpdated 清道、progressTrack 服务的 EBM 注入节律、interaction wiring 的 request/resolve/cancelForTurn/detach 四路（真 facade）。冒烟中 8 处失败经核为 fixture 错误（tracker 的 verify 失败亦计 discriminating 故 blind 清零、新命令成功亦计 exploration、同 registry 二次 contribute 同 key 抛 BugIndicatingError、fold 须按双侧 key 对象落 map、warnings key 须以 TS 模块键为种子、modeMutex 三 key 同理、GoalUpdated 类须以 TS 类为 handler 索引），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批；注： wrappers75g 签名分隔符曾误写 NUL 字节进源文件，已机械替换为 `\u0000` 转义文本并复验加载），cargo test 基线不变（177）。


## 第七十六批：agent/ 中层群之一（tool/outputPointer + toolContract 运行时 + toolPolicy/toolRegistry/toolResultTruncation/microCompaction/usage，24 文件 2043 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-76 wrappers` a–f 段）：

- `tool/outputPointer.ts` 全量（guard 定义）：outputUnitWord 双表、formatOutputSize/outputSizeLine、READ_OUTPUT_HINT 与 outputNextStep 三路、renderAppendedPointer 三 headline（partial/media/plain）、renderReplacedPointer（partial/full×media 双 headline、byteSize 条件行）、renderUnpersistedPointer。
- `tool/toolContract.ts` 运行时补缺（guard）：DEFAULT_TOOL_RESULT_MAX_CHARS=50000、DEFAULT_TOOL_RESULT_MAX_RETAINED_CHARS=10000000、MCP_OAUTH_AUTHORIZATION_URL_TOOL_UPDATE、ToolSideEffects 四值、RepoMutations 双值、ToolAccesses 全量（none/all/file 与六个具名构造器、conflict 的 all 优先与写操作任一侧触发、normalizePath 的反斜杠折叠与小写与尾斜杠剥离、recursive 前缀重叠判定）、canonicalToolValue 键序canonical 化与 toolDefinitionSchemaSignature/toolDefinitionParametersSignature/toolDefinitionVersionSignature（WeakMap 缓存）三签名函数；其余皆类型导出无运行时物，isMcpToolName 此前已在 RS。
- `toolPolicy/`：configSection 全量（TOOLS_SECTION='tools'、ToolsConfigSchema、guard 注册分节）、evaluate 全量（picomatch 经 require 实测可达；isToolActive 的 tools 允许门在 mcp 源下仅 mcp 模式参与 glob 匹配、disallowedTools 的 builtin 精确与 mcp glob 双路；isToolActiveComposed 五层与 empty 数组转 undefined 的两处长度门；resolveActiveToolNames 的 mcp 源自动判定；literalToolNames 与 findInactiveToolPatterns 的三 kind 判定——incomplete-mcp-name 仅当无 glob magic 且后缀无双下划线）、toolPolicyService 全量（构造时 globalPolicy 快照、TurnStarted/TurnEnded 的 agentId 门与 turnActive 冻结、onDidSectionChange 的 tools 域门刷新、registerToolCallGuard 的 managed 优先与 select_tools disclosures 分流、isManagedDisabled、isToolActive/isToolDenied/isToolActiveForDisclosure/isToolActiveForProfile 四面、getPolicyFingerprint 的八元数组 JSON（undefined→null、余者去重排序）、activePolicy 的 turnPolicy 缓存、setSession*Tools 的 PROFILE_NOT_BOUND 前门（ProfileError 类以其 TS 逐字体例 guard 定义，profile 本体批次直连化延期）、模块 'toolPolicy' 注册）。
- `toolRegistry/`：toolContribution 的 registerAgentToolService/overrideAgentToolService/getAgentToolContributions/_clearAgentToolContributionsForTests 全量（模块级 _agentToolContributions 数组、OnDemand 注册与 domain 回退 'unknown'、override 的 findIndex 替换语义；AgentToolContribution collection 此前已在 RS）、builtinToolAssemblyService 全量（IAgentToolAssemblyService 令牌 'builtinToolAssemblyService'、构造时逐 record this.provide、模块 'toolRegistry' App 作用域注册）、toolRegistryService 全量（createEntry 的 parameters structuredClone 与缺 type 时补 {type:'object',properties}、register 的 revision 双增点——新注册与 pending 替换均 +1 且同签名复用旧 info 只换 tool、同版本签名时 active 并 fired、异签名时 pending 不 fired、list 的 pending 遮蔽取 info 快照而 live 取 liveInfo、listLive 的 pending 覆写、listReferences、reserve 的计数与幂等释放、registration 的 pending/active 双 dispose 语义（pending 处置 +1 revision、active 处置走 unregisterTool）、unregisterTool 的 pending 清理与 unregistered 事件、模块 'toolRegistry' 注册）。
- `toolResultTruncation/`：ToolResultTruncationService 全量（IAgentToolResultTruncationService 令牌此前已在 RS）：spillExempt 与 ≤50000 直通、retainedText 的 10000000 码点边界截取、shapedChars 与 rawText 双路计数（逐行 terminator 处理 CRLF、think 段计 think+encrypted）、已 spill 时 outputPath/totalChars 复用不重存、saveToolResult 的 safe stem（80 字截断与 tool-result 回退）与随机后缀、storage 失败走 unpersisted 指针、shaped ≤50000 走 appended 指针（dropInlineSuffixLines 的行级去重）、否则 replaced 指针（byteSize 仅当 preserved===preview 全长时附字节数、preview 的 head 4096/tail 1024 与 elided 区间标注）、mergeSpillPointer 的 media 保留、appendToToolResultOutput 的 string/array 双路、isSpillFilePath/isWireJournalPath 的 normalize 比对、模块 'toolResultTruncation' 注册；pathe 的 normalize/join/basename 以自写正斜杠助手等价复刻（normalize 语义为反斜杠转斜杠加多斜杠折叠，join 为 59 段助手）。
- `microCompaction/`：flag 全量（MICRO_COMPACTION_FLAG_ID/ENV 双常量、FlagDefinitionInput 对象、registerFlagDefinition 以 try/catch 守卫重复注册）、microCompaction 常量与令牌（'agentMicroCompactionService'、DEFAULT_MICRO_COMPACTION_CONFIG 五字段逐字）、microCompactionOps 全量（MicroCompactionApplied/Clamped 双 durable 事件类与 schema、microCompactionKey 的 defineState 链——applied 直写 cutoff、clamped 取 min、ContextClear/ContextApplyCompaction 双清零、ZERO_STATE Object.freeze）、microCompactionService 全量（contributeState、onWillBeginStep.register('micro-compaction') 先 detect 后 next、onDidFinishStep 记 lastAssistantAt、ContextSpliced 的 start>0&&deleteCount>0 门 clamp、ContextUndone 的全长 clamp、detect 的 flag 门/缓存年龄门（null 返回）/usage 比率门（max 为 0 或缺省时 ratio=1）/previousCutoff 等值早退仍先 apply、measureEffect 的 markerTokenCount 惰性计算、tokensBefore/After 的 raw 减增量公式、micro_compaction_finished 遥测十六字段、compact 的 cutoff 与 minContentTokens 双门与同引用返回、reset/clampTo 的 dispatchFailed warn、模块 'microCompaction' 注册；estimateTokensForMessages/estimateTokensForContentParts/imagePricingForModel 均取 RS 既有 llm-adapter 契约助手）。
- `usage/`：errors 的 UsageErrors 域与 UsageError 类此前已在 RS（守卫不重注册）、usageOps 的 UsageRecord/copyUsage 此前已在 RS（守卫补缺定义同形）、buildCacheObservation 全量（inputTotal 委托、缺省三零）、IAgentCacheBreakService 令牌（'agentCacheBreakService'）与 AgentCacheBreakService 全量（eventBus.subscribe 单监听的 CompactionCompleted 门 reset、observe 的 cache 缺失/未测量双门不更新 baseline、baseline 先行赋值后判定、0.95 比率门与 2000 token 差门双闸、classifyCacheBreak 四级（model/effort/projection 引用不等/messageCount 递减）、warn 文案含百分比四舍五入与秒数一位小数、cache_break_detected 遥测十九字段、reset、模块 'cacheBreak' 注册）、cacheProbeUsage 全量（hit_rate 三 undefined 门）、IAgentCacheProbeService 令牌（'agentCacheProbeService'）与 AgentCacheProbeService 全量（loadedAt 构造时刻、parentId/forkedFrom 取值、parentRequest 经 llmRequesterLastMeasuredRequestKey 读取——该 key 与其模块属 loop 本体批次，wrapper 经懒 require TS requestObservation.ts 取键，失败回退 module.exports 既有值（当前 undefined 则 parentRequest/own 比较整体跳过的台账声明）、onDidRecord 的 agentId 门、probeFirstRecord 的 seen 先行语义、gapSinceLoadedRecord 三门、modelInfo 的 try/catch 回退空对象、probeResume/probeFork 双遥测（fork 的 contextRevision 一致性门、tools/system_prompt 双 hash 比较、parent 字段条件键）、模块 'cacheProbe' 注册）；usage.ts/usageEvents.ts 的 AgentStatusUpdated 此前已在 RS 不重定义。

验证：新增冒烟 `.tmp/smoke_app76.mjs`（已入回收站），双侧对拍 **94/94 PASS**（exit 0）。覆盖：outputPointer 三渲染器逐字、ToolAccesses 八判冲突矩阵、签名三函数、isToolActive 十判与 composed 七判、inactive patterns 三 kind、buildCacheObservation/cacheProbeUsage、toolPolicy 的 guard 双路/turn 冻结四步/fingerprint 逐字比对/session setters 双门、toolRegistry 的 pending 双列表/同签名替换/三事件序/reserve 计数/contribution 替换语义、truncation 的直通/appended/replaced/unpersisted/预 spill/media 保留/代理对安全/双路径谓词、microCompaction 的三段 detect 门与 cutoff 应用/compact 替换面/splice clamp/reset、cacheBreak 的 effort/model/projection/prefix 四因与双闸、cacheProbe 的 resume 单发语义。冒烟中 7 处失败经核为 fixture 错误（canonical JSON 键序为 properties 先行、工具参数在注册后变异污染签名判定、emoji 未达 50000 截断阈值、verify 失败亦清债务、新命令成功计 exploration、重复 contribute 同 key、cacheProbe 的 seen 先行使 operation 事件先到则 resume 不发、model_switch 比率非 1、ContextSpliced 与 warnings key 须按侧取键对象），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第七十七批：agent/knowledge + agentsMdReminder + profile/context 与 errors/missingModel（12 文件 2220 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-77 wrappers` a–d 段）：

- `profile/errors.ts` 全量（守卫）：ProfileErrors 错误域此前已在 RS 不重注册；补 isMissingConfiguredModelError（isError2 + CONFIG_INVALID/MODEL_CONFIG_INVALID 双码 + details.model 等值 + 消息逐字四连门）。
- `profile/missingModel.ts` 全量（守卫）：missingConfiguredModelAlias（getModel 空串与 resolveModelContext 缺失双早退、MANAGED_POLICY_BLOCKED 豁免、isMissingConfiguredModelError 命中返别名、其余错误原样抛出）。
- `knowledge/knowledge.ts`：IAgentKnowledgeService 令牌（'agentKnowledgeService'），余皆类型。
- `knowledge/sqliteKnowledge.ts` 全量：模块级 database/sqliteModule 双单例（loadSqlite 的 bun:sqlite 懒加载失败缓存 null）、SCHEMA_SQL 与三条查询 SQL 逐字（FTS5 外部内容表加三触发器、SCOPE_SQL 的 scope 前缀匹配 rtrim/replace/instr、FTS_SQL 的 rank、TAGGED_SQL）、knowledgeOpen（先关旧库、mkdirSync dirname、WAL pragma、entries 表存在性探针决定是否建 schema）、knowledgeClose、knowledgeAdd（ulid、scope 空转 null、tags 逗号拆分过滤空、返回 JSON 条目）、knowledgeSearch（三路 scope/fts/tag 命中累加——scope 命中 null scope 计 1 否则 3、fts 计 2/(1+|rank|)、tag 按重叠数、relevance=score×confidence、match_source 去重、按 relevance 降序、limit 截断、minConfidence 下推 SQL）、knowledgeRemove/knowledgeConfirm（confidence→1.0 且 source→ai-confirmed）、knowledgeStats（双 GROUP BY 与 COALESCE avg）、knowledgeImport（\n---\n 分块、header 首行去 # 后首 colon 切分 category/title、tags:/scope: 头行消费规则与空行终止、content 的 \n\---\n 反转义、CHECK 约束失败静默跳过、confidence 1.0/human 固定）。
- `knowledge/knowledgeLearner.ts` 全量：LEARNED_CONFIDENCE=0.4、十条 CORRECTION_PATTERNS 逐字、KnowledgeLearner（turn.ended 订阅、history 末 5 条逆序扫描、user 角色门、text part 门、首命中即学并返回、title 取 60 字并空白归一且 <5 跳过、category 三段覆盖式判定（coding-style/architecture/workflow 后写胜出）、tags 四探针、add 的 ai-learned/0.4 固定、成功 info 与失败 warn 分支）。
- `knowledge/knowledgeInjection.ts` 全量：MAX_INJECTION_TOKENS=800/MAX_ENTRIES=5/MAX_DISCLOSURE_IDS=64/HEADER_TOKENS=16 四常量、路径词法六助手（isWordChar/isPathChar 的码位判定、extensionAt 的八扩展名与词界、matchPathToken 的尾部非词字符回退与多点取最长合法结尾、findPathToken 的首命中）、KnowledgeInjection（register('knowledge') 变体、新回合门、extractSignals 的 latestUserPromptText 取文、200 字截断、标点替换分词、>2 长度词前 8、scopePath 首路径、tags 四探针去重、query 与 scopePath 双信号门、seen 集合的 fresh 过滤、formatInjection 的 800 token 预算（非首条超限 break、首条超限截断加 ... 且至少保留 header 长或 remaining<24 时 break）、disclosure 的 seen 合并与末 64 截断）。
- `knowledge/knowledgeService.ts` 全量：INJECTION_CONFIDENCE_FLOOR=0.5、构造时 sqlite 不可用 warn 与 main agent 才注册 Learner/Injection、ensureDatabase（initialized 短路、KIMI_KNOWLEDGE_DB 覆盖优先、项目 .kimi-code/knowledge.db 存在优先、userDb 兜底）、openExisting（覆盖路径不存在即 false、项目不存在看 userDb 存在性）、openAt 的 try/catch warn 三字段、open() 的先关旧库与双路径回退及双失败 error、search 的 openExisting 门与 confidence 二次过滤及失败 error 后重抛、add 的默认 source/confidence 与 catch 后 warn 返 null、confirm/reject/remove 三路、stats 的双失败回退零统计、importMarkdown 的 entries/skipped 双形解析与 skipped 非空 warn、模块 'knowledge' 注册。
- `knowledge/tools/knowledge-tool.ts` 全量：KnowledgeInputSchema（zod 八字段）、IKnowledgeTool 令牌（'knowledgeTool'）、KnowledgeTool（name/sideEffect=write/repoMutation=none 类字段、description 为 knowledge-tool.md 原文 1096 字符逐字嵌入——经 python JSON 转义注入段源、parameters=toInputJsonSchema(schema)、resolveExecution 的 description/approvalRule 形状、四 action 的 execute 全分支文案逐字——search 的首行截取与编号格式、add 的三必填错误与 Learned/Failed 文案及 isError:false 显式键、confirm/reject 的 → 符号文案）、registerAgentToolService 注册（domain 'knowledge'、when=main agent 门）。
- `profile/context.ts` 全量（465 行，本批补齐此前缺失的 AGENTS_MD 助手族）：AGENTS_MD_RECOMMENDED_MAX_BYTES=32768、LIST_DIR 双宽度常量、splitAgentsMdFiles（markerRe 全局扫描、wanted 外段落并入前一 wanted 体的语义、trim）、AGENTS_MD_PLAIN_NAMES 双名、dotKimiAgentsMdPath/agentsMdCandidatePaths、extractAgentsMdPathsFromSystemPrompt（basename 白名单、normalize 去重）、findAgentsMdInDir（.kimi-code 恒收且 plain 名首命中 break、isNonEmptyFile 的 errors:'ignore' 读）、loadAgentsMdForRoots（brandDir 缺省 .kimi-code、generic 首命中 break、每 workDir 的 git root 链 root→leaf、每目录 .kimi-code 恒收加 plain 首命中、seenByFs 按 fs 隔离去重、readAgentFile 的 isFile/entryExists 双 warn 与空内容跳过、renderAgentFiles 的 <!-- From --> 注解、totalBytes 超 32KB 警告 formatKB 规则、LoadedAgentsMd 四字段）、loadAgentsMd/loadAgentsMdDetailed 薄封装、agentsMdWatchRoots 三段计划、findProjectRoot、dirsRootToLeaf（normalize 后上溯至 projectRoot 再 reversed，normalize 以自写反斜杠助手等价——pathe normalize 对 . / .. 段的折叠在本批路径域内无差异）、prepareSystemPromptContext（dedupeDirs 的 trim 与类型门、cwdListing/agentsMd/additionalDirsInfo 三路并发、preloadedAgentsMd 直通）、listDirectory 渲染全量（collectEntries 的目录优先排序与 maxWidth 截断、collapseHiddenDirs 的点目录折叠、树形连接符与 remaining 文案、不可读与空目录两哨兵串）。
- `agentsMdReminder/`：bashTargets 全量（extractBashTargetDirs 的 cd 基准推进——pipeline 内 cd 跳过、dropped 时 base 置 undefined、无参 cd 回 homeDir、多参 cd 置 undefined、绝对/相对拼合、去重保序；LISTING_COMMANDS 七命令与 find 的 takeLeadingPaths（-H/-L/-P 与 -- 跳过、-/(/)! 终止）及 ls/tree 的 dropFlags（= 形态不吞下参、take-arg 选项集合 ls/tree 双表逐字）；collectCommands 的透明包装四型与 pipeline 标记；commandNameAndArgs 的 command_name 子节点与 / 拒绝、literalText 的 word 转义与 UNSAFE_OPERAND 双检、raw_string 与 string_content 拼接）、agentsMdReminderService 全量（IAgentAgentsMdReminderService 令牌 'agentAgentsMdReminderService'、三 defineState key、构造的 contributeState×3 与 reminder.register('agents_md')/instructions.onDidChange/afterRestore('agentsMdReminder')/hooks.onDidExecuteTool.register('agentsMdReminder') 四注册——afterRestore 内 profileKey 与 changeNotifierSnapshotKey 经懒 require TS ops 模块、profile.agentsMdPaths 缺省走 systemPrompt 提取、snapshot 的 try/catch 包裹、seedInjected 三写、trackChanges 的 seeded 门与 modified/deleted 双 mark、injectReminder 的 readRecently 快照清空与 known/readRecently 双过滤及 disclosure 合并、ensureSeeded 的 lease 门与 homeDir 门与 loadAgentsMdDetailed 种子、probeAndRemind 的 outcome 门与 known/queue/selfKnown 三滤、telemetryFired 单次遥测与 agents_md_reminder_shown 字段、targetDirs 的 Bash 分支（stringArg 双键、cwdArg 归一与绝对判定、parse 失败时 cwdArg 有则单目录否则空、targets 首位插入 effectiveCwd）与五文件工具的 accesses 分派、probeDir 的 anchor 上溯与 candidates 全 known 跳过链、resolveProjectRoot 缓存、nearestExistingDir 的 debug 日志、reminderText 全文、模块 'agentsMdReminder' 注册；acquireEnvironmentLease 与 normalizeUserPath 经懒 require TS 原模块取用（失败回退直通 path 的台账声明，environment-lease 本体随 permissionPolicy 批次直连化））。

验证：新增冒烟 `.tmp/smoke_app77.mjs`（已入回收站），双侧对拍 **47/47 PASS**（exit 0）。覆盖：errors 四连门、missingModel 四路、candidate 路径序、systemPrompt 提取去重、dirsRootToLeaf、splitAgentsMdFiles 的并入语义、sqliteKnowledge 全链（真 bun:sqlite 临时库——add/search 三路命中源断言、scope 内外、stats 均值、confirm/remove、importMarkdown 双块加 CHECK 跳过、未开库错误）、knowledgeService env 覆盖流、Learner 纠正文案与分类标签、Injection 的信号提取与 token 截断（首条截断 ... 与非首条 break 两态）、KnowledgeTool 四 action 全文案与 md 原文同一性、profile/context 真 tmp 目录加载（brand/generic/链序、双文件并收、32KB 警告 KB 数、watchRoots 与列表渲染经跨侧逐字比对）、agentsMdReminder 的 probe→inject→delete 再发现→self-known 抑制→failed 跳过全链。冒烟中 6 处失败经核为 fixture 错误（第二条超限按设计 break 非截断、已注入 disclosure 下 oversize 首条反走截断分支、sub 目录 .kimi-code 与 plain 双文件均收集、32KB 警告数按含注解总字节计算），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批；注： wrappers77a 的 KnowledgeLearner 以 eventBusSub 助手复刻参数属性赋值的时序，行为等价），cargo test 基线不变（177）。


## 第七十八批：agent/profile 全量（profile.ts 剩余 + profileOps + profileService 1384 行 + provider-catalog/capability，2071 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-78 wrappers` a–c 段；跨批次令牌预声明：IAgentChangeNotifierService/IGitMemoryService/IAssociativeMemoryService/ISessionNotify/IProtocolAdapterRegistry 与 NOTIFY_USER_TOOL_NAME='NotifyUser'/EXIT_PLAN_MODE_TOOL_NAME='ExitPlanMode' 双常量，字符串均对 TS 源码核对）：

- `provider-catalog/capability.ts` 全量（guard 定义）：UNKNOWN_CAPABILITY_MARKER 以 Symbol.for('moonshot-ai.kosong.UNKNOWN_CAPABILITY') 注册、UNKNOWN_CAPABILITY 的 Object.freeze+defineProperty 标记双层构造、isUnknownCapability 的同一性/marker/全假形状三段判定、markUnknownCapability 的浅拷贝打标、toLlmCapability 的七字段映射（含 pdf_in 可选键恒写）、fromLlmModelSpec 的 undefined/spec.capability 缺失双回退与 ?? 逐字段默认。
- `profile/profileOps.ts` 全量：ProfileBind/ConfigUpdate/ToolsSetActiveTools/ToolsResetActiveTools 四 durable 事件类与 schema（disallowedTools 在 bind 中必填 readonly、config.update 的 thinking 双字段并存）、WarningIssued observable 事件类（type 'warning'，无 schema/durable）、profileManagedFallbackWarningsKey、EMPTY_LOOP_PROFILE 三字段字面量、reduceLoopProfileBind（renderGeneration 缺省递增、activeToolNames 整表替换可为 undefined）、reduceLoopConfigUpdate（next 惰性拷贝、systemPrompt 块三条件触发时 environmentDisclosure/renderGeneration 同步改写、thinking 别名冲突抛 THINKING_ALIAS_CONFLICT 且 details 三字段、stringArrayEqual 引用与逐项双路）、reduceLoopActiveTools 引用保持、registerEvent2Class 四类以 try/catch 守卫、profileKey 的 defineState 链（ProfileBind 返回新对象、ConfigUpdate 变异草稿）、profileActiveToolsKey 的三 handler（immer original 同引用跳过、ToolsResetActiveTools 与 bind-undefined 两路 nothing 删除）。
- `profile/profile.ts` 剩余运行时面：IAgentProfileService 令牌此前已在 RS；ProfileError 类此前以第76批逐字体例 guard 定义（构造逐字一致：super(code,{details})+name），本批不重定义，台账声明直连化完成于本批（同文件同实现）。
- `profile/profileService.ts` 全量（1384 行拆 b/c 两段，后段方法经 Object.assign 挂 prototype、七个 getter 经 Object.defineProperties 定义以保留活绑定——Object.assign 直写 getter 会求值的安全修复）：describeInactiveToolPattern 三文案逐字、PLUGIN_SECTIONS_MAX_BYTES、五 defineState key（overlay/agentsMdWarning/emittedThinking/emittedToolPattern/emittedPluginBudget）、promptCacheKeyFor 四段 update 的 sha256 前 32 hex、AgentProfileService 全方法——构造（register+configure、restorePhase 双路 restoreProfile（retiredModelReplacement 替换的 catch 静默、syncTelemetryModelContext、refreshBoundSubagentAllowlistInternal）、catalog.onDidChange/config.onDidSectionChange tools 域门/discovery.onDidRetireModel 三订阅、instantiation 取 IEventBus 的 CompactionCompleted 订阅清 frozenSkillListing 并 resetCatalogWindow）、register 的七 key contributeState、configure 的 emitStatusUpdated 合并、update 的 activeProfile 失配失效与 ConfigUpdate/ToolsSet 双派发及 onDidDispatchChange、applyBindingSnapshot（agentsMdPaths 的 systemPrompt 提取回退、persistent 的 thinking 配置回退、ProfileBind 派发后 alignRestoredModel 的回退告警与返回模型替换、seedInjected 回调）、warnManagedFallback/getManagedFallbackWarnings、managedModelsPolicy/pinnedModelAlias（非空字符串门）、modelViolation 的 pinned 显示名拼接（displayName 不同于 alias 时引号拼式）、assertModelAllowed 的 MANAGED_POLICY_BLOCKED、alignRestoredModel/findManagedFallbackModel（pinned 单候选、否则 MODELS_SECTION 的 Object.keys 序、无候选抛 blockedErrorMessage）、bindSubagents 的 main 门与 rootDelegationExtras/subagentAllowlistFor/withoutDelegatingTargets 三段、refreshBoundSubagentAllowlistInternal 的长度加逐项双变检测、bind 全链（ready 双等、assertBindable 前后双检、PROFILE_UNKNOWN 的 available 拼接、MODEL_NOT_CONFIGURED 双空门、默认模型 align 回退、assertModelAllowed、strictThinking 前门、sessionToolPolicy.ready、buildSystemPromptContext、renderAgentProfilePrompt、thinkingLevel 的 currentProfileName 双路取值、persistent 双路取值、ProfileBind 派发与 afterConfigDispatchInternal 与 seedAgentsMdReminder 与 seedChangeNotifierBeliefs 与双 publish、返回 snapshot 的 bindSubagents 二次求值）、setModel 的未绑走 bind 默认画像与已绑走 update 双路及 model_switch 遥测、setThinking 的支持断言与 toggle 遥测（enabled/effort/from）、setPersistent 的等值早退、assertThinkingEffortSupported 的 supported 拼接（空 efforts 时仅 'off'）、getModel/useProfile/applyProfile（warnAboutDroppedVars 的 droppedVars undefined 与空双门日志）、seedAgentsMdReminder 的 dropped agents_md 门、seedChangeNotifierBeliefs 的 invokeFunction 取 IAgentChangeNotifierService、data() 的十一字段拼装（含 disallowedTools 默认空数组拷贝、agentsMdPaths/activeToolNames/subagents 的 undefined 保持）、resolveModelContext（MODEL_NOT_CONFIGURED 抛 Error2、loopControl 三字段透传）、resolveRequestParams（sampling 双 undefined 时整体 undefined、thinking.keep 三级取值）、getModelCapabilities/getModelProviderType/getMaxOutputSize/hasModel/isRunnable/hasProvider/getSystemPrompt/getActiveToolNames/getModelWireName、addActiveTool/removeActiveTool 的 overlay 语义、refreshActiveTools 的 overlay 短路与逐项等值短路、resolveConfigPayload（不含 activeToolNames 的 payload 组装、thinking 字段仅当 thinkingLevel 或 modelAlias 变更时填充）、afterConfigDispatchInternal 与 afterConfigDispatch 双份（telemetry 同步、anthropic 警告、emitStatusUpdated 三字段门）、warnAboutAnthropicThinkingEffort（anthropic 协议门、on/off 豁免、supportEfforts 空或包含时跳过、NUL 拼接去重键、整段 try/catch 静默）、setActiveTools（overlay 先清、undefined 走 Reset 且不 fire onDidDispatchChange）、emitStatusUpdated（custom 回调优先、modelAlias 缺失早退、maxContextTokens 的 0 门）、republishStatus、profileState/model/modelAlias/profileName/systemPrompt/thinkingLevel（含 stored==='off' 且 alwaysThinkingModel 时重解析）六 getter、alwaysThinkingModel、tryResolveRawModel/resolveModelForThinking 的 catch 吞、assertBindable 的 PROFILE_ALREADY_BOUND 三字段 details、cacheAgentsMdWarning/publishAgentsMdWarning（agents-md-oversized 码）、publishToolPatternWarnings（contributions+registry references+builtin literalToolNames 三源 known 集合、四检查组、context|field|pattern 去重键、tool-pattern-no-match 码）、buildSystemPromptContext（notify.ready 等待、workspaceInstructionsSnapshot 的 splitAgentsMdFiles、fsAvailable 双路 lease、EnvironmentWorkspaceView 组装、prepareSystemPromptContext 的 preloaded 直通、skills/pluginSections/modelName/modelAdaptation 五路汇聚、repoMemory/memoryCode 双 await、isToolActiveForProfile 四工具探针 Skill/NotifyUser/TodoList/ExitPlanMode）、resolveModelAdaptation 的 wire 缓存、wireModelNameFor、isToolActiveForProfile 的 managed 前门加 composed 四层、resolveSkillListing 的 frozen 缓存与 catch warn 返空、resolvePluginSections 的 64KB 预算逐条跳过与 newlySkipped 单次告警及 hasLoadedSnapshot 才冻结、defaultProfile/prepareBindingSnapshot/prepareUpdate（activeTools 三态：undefined 取 changed.activeToolNames、null 走 Reset 事件、数组走 Set 事件）、refreshBoundSubagentAllowlist 的 main 与 profileName 双门、resolveBinding/resolveModel/resolveThinkingLevel、capabilityOf（pdf_in 覆盖）与 toLlmModelSpec（spec 直通补 provider、缺省拼装 thinking 四字段）双助手、模块 'profile' 注册与 28 序构造注入记录。IAgentProfileService 此前已在 RS，守卫复用令牌对象。

验证：新增冒烟 `.tmp/smoke_app78.mjs`（已入回收站），双侧对拍 **40/40 PASS**（exit 0）。覆盖：UNKNOWN_CAPABILITY 冻结与标记三判、capability 双转换、reduceLoop 三函数（renderGeneration 递增、alias 冲突错误逐字）、promptCacheKeyFor 与手工 sha256 对照、profileService 初始化 data、applyBindingSnapshot 派发与种子、active tool overlay 三步、resolveModelContext/RequestParams 规格、model helpers 六项、pinned 回退告警、bind 双错误（含先行 assertBindable 序）、tool pattern 警告去重、prepareUpdate 三态。冒烟中 6 处失败经核为 fixture 错误（emitted/overlay 键须按侧取 TS 模块键对象、fake fold 须同步 activeTools 状态、protocolAdapters 假件缺 resolveAdapterIdentity、bind 的 already-bound 在 unknown 之前判定）、1 处实现段缺陷（getModelWireName 在分段写作时遗落首定义，已补 prototype 定义并重拼复验——此条计为本批修复而非 fixture 问题），修正复跑全过。

无新 Rust 代码（纯 JS 复刻批；分段事故两起均已修复并在台账记明：78b 类体闭合括号缺失、Object.assign 求值 getter 改 defineProperties），cargo test 基线不变（177）。


## 第七十九批：agent/goal/judge + changeNotifier + environmentBinding（11 文件 2179 行，含 workdirMoveReminder 全局路径助手子集）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-79 wrappers` a–c 段）：

- `goal/judge/judgePrompt.ts` 全量：JUDGE_SYSTEM_PROMPT 全文逐字（含证据标准六条与三分支输出格式）、buildJudgeUserPrompt（criterion trim 空回退 objective、escapeJudgeData 的 &<> 三替换、双分支结尾句）、buildJudgeVerificationPrompt（cwd 行条件插入、输出格式行文）。
- `goal/judge/goalVerifierProfile.ts` 全量：GOAL_VERIFIER_PROFILE_NAME/FLAG_ID/FLAG_ENV 三常量、goalSubagentVerifierFlag 对象（ga 三端与 effectTiming immediate）、registerFlagDefinition 以 try/catch 守卫、GOAL_VERIFIER_TOOLS 四工具数组、GOAL_VERIFIER_ROLE 五段拼接（TASK_AGENT_ROLE_PREFIX 头）、registerAgentProfile 注册（description/whenToUse/tools 逐字、renderSystemPrompt 的 skillActive:false+readOnly:true 选项）。
- `goal/judge/goalJudgeService.ts` 全量：RETRY_SYSTEM_PROMPT、DEFAULT_SUBAGENT_VERIFIER_TIMEOUT_MS=120000、REJECTED_VERIFIER_SHELL_PATTERNS 十二条正则逐字、IAgentGoalJudgeService 令牌（'agentGoalJudgeService'）、parseJudgeVerdict（直解→fenced→候选逆序三段、impossible 优先于 ok 的归一、extractJsonCandidates 的字符串感知括号扫描）、AgentGoalJudgeService 全方法——evaluate 的非 main 早退文案、normalizeEvaluateOptions 的 AbortSignal 分流、transcript/subagent 双路与 onPhase started/completed 发射、evaluateViaSubagent 全链（checkin 跳过、flag 门（useSubagent 与 flags.current.enabled 双条件）、planSpawn/spawn/run 三函数 typeof 门、120s 超时 AbortController 与外部 signal 转发、spawn labels、setMode('auto')、registerLegacyStarting 的 Bash/PowerShell 守卫（shellCommandOf 取 command 且空 command 亦 veto）、workspaceFingerprint 前后比对（git status entries 排序、ignored 跳过、fileFingerprint 的 8MB 全读/1MB 头读与 non-file/unreadable 双哨兵）、mutated 裁定文案、首答解析失败的 repair 二轮（4000 字截断回喂）、catch 后 fallback warn、finally 的 timer/externalSignal/commandGuard/spawnedAgentId 清理（removeById 优先 get+remove 回退、cleanup_failed warn））、evaluateFromTranscript（historyFromContext、maxOutputSize 的 4096 上限、goal_judge/goal_judge_retry 双 attributes、请求失败与重试失败双文案、parseFailed 后 Response 前 200 字回显）、workspaceFingerprint/fileFingerprint 双助手、模块 'goalJudge' 注册与 12 序注入记录（含 ref() 五 LiveRef 参数：lifecycle/workspace/git/hostFs/flags）。
- `changeNotifier/changeNotifierOps.ts` 全量：ChangeNotifierSnapshotEvent（type/durable/schema——agentsMdHash/skillsHash 可空必填、其余四字段 nullable 可选）、changeNotifierSnapshotKey 的 defineState 链（replayable+undoable、ContextClear/ContextApplyCompaction 双 handler 只保留 workspace 双字段、SnapshotEvent handler 的 null→undefined 六字段重建）。
- `changeNotifier/changeNotifierService.ts` 全量：四变体常量与 RESTORED_CHANGES_VARIANT、AgentChangeNotifierService 全方法——构造七订阅（afterRestore 回调、ContextUndone 的 agentId 门 arm、CompactionCompleted 的 skills 通知、restored_changes 的 pending 门消费、instructions/skillCatalog/agentCatalog/workspaceInfo 四 onDidChange 转发、agentCatalog.ready.then 的 legacySubagentBaseline 单次种子（main 门与 snapshot.subagentNames 缺失门））、armRestoredChangesCheck 的 main+profileName 双门、prepareForReload 的 mute 先行与 guard.restoreAfterFailure（unmute+notifyAllChanges 的 catch 吞）、notifyAllChanges 四连序、notifyAgentsMdChanges（main/muted 双门、lease 的 loadAgentsMdForRoots 调用形、hashText 全文哈希、snapshot.agentsMdHash 等值短路、recordSnapshot 先行、classifyAgainstBeliefs 与 classifyAgentsMdChanges 双分类器（后者以 prompt 内嵌 injected 片段判定 modified）、零变化早退、agents_md_change 单条通知、catch warn）、notifySkillChanges（listing 的 hash 等值短路、snapshot.skillsHash 缺失时的空 listing 与 prompt 内嵌 listing 双豁免、skills_change 文案双形）、toolActiveForBoundProfile 的 profileName 门与 composed 四层、boundExplicitAllowlist 的 defaultProfile 与单 '*' 双豁免、notifySubagentChanges（sameStringSet 短路、baseProfiles 四级回退（snapshot/input.previous/legacyBaseline/current）、added 的 description/whenToUse label 拼装、allowlist 双过滤、recordSnapshot 先行、Agent/AgentSwarm 任一 active 门、subagents_change 文案）、seedBeliefs（main 门、splitAgentsMdFiles 哈希三写、catch warn）、notifyWorkspaceDirsChanges 的 enqueueWorkspaceDirsNotification 尾链串行（then(work,work) 双路）、notifyWorkspaceDirsChangesNow（workspaceInfo.ready、ISessionProjectInfo 的拼写保留解构、samePrimary/sameDirectory 双快照短路、muted 二次检查与回滚 recordSnapshot、双 undefined 早退、diffProjectDirs 的 primary 按 workspaceId 排序与 added/removed 的 primaryPaths 排除、inspect().host 的 try/catch、resolveEffectiveWorkspaceRoots 调用、workspace_dirs_change 文案六行组装）、syncAgentsMdSnapshot（global 路径保留旧哈希、project 路径覆写新哈希、agentsMdHash 置 undefined）、recordSnapshot 的 next 合并与六字段 null 化拷贝、hashText/difference/sameStringSet/hashAgentsMdContents/classifyAgentsMdChanges/agentsMdChangeText/skillsChangeText/addedProfileLabel/subagentsChangeText/samePrimarySnapshot/sameDirectorySnapshot/directoryKeys/directoryDifference/diffProjectDirs/workspaceDirsChangeText 十六助手逐字、模块 'changeNotifier' 注册与 20 序注入记录。
- `workdirMove/workdirMoveReminder.ts` 子集（本批补入，全文件归 workdirMove 批次）：canonicalPathKey（反斜杠归一加盘符小写）、globalAgentsMdPaths（brandDir 缺省 .kimi-code、plain 双名）、isGlobalAgentsMdPath。
- `environmentBinding/environmentBindingOps.ts`：EnvironmentSetBinding 类与三 schema 此前已在第58批以 slice 形式移植（探针确认），本批守卫不重定义类，仅补 environmentBindingKey 的 defineState 链（replayable、handler 返回 {environmentId,cwd} 双字段对象——cwd 可为 undefined 键恒写）。
- `environmentBinding/environmentEvents.ts` 全量：EnvironmentStatusChanged observable 事件类（type environment.status.changed）。
- `environmentBinding/environmentBindingService.ts` 全量：ENVIRONMENT_BINDING_REMINDER_VARIANT/PROJECT_CONTEXT_REMINDER_VARIANT/MISSING_WORKDIR_REMINDER_VARIANT 三常量、projectContextReminderText/environmentReminderText 双文案函数、AgentEnvironmentBindingService 全方法——构造（contributeState、afterRestore 的 replayed 缺失时以 seed current 派发 EnvironmentSetBinding、applySessionWorkDir、remote 或 seed roundtrip 时的 environment reminder、missingWorkdirRegistration 的 main 门）、isSeedRoundTrip 三等值、applySessionWorkDir 的 main 门、effectiveRoots 的 remote+无 cwd 时 inspect.host 回退、current 的 state??seed 回退、bind（acquire([],) 探针后 commit）、rebindLocalWorkDir（dispatch 含 originCwd/pendingBaseline 双透传、state.set 直写、applySessionWorkDir、changeEmitter.fire、返回 next）、commit（等值早退返 previous、dispatch void、state.set、applySessionWorkDir、emitProjectContextReminder、fire 序）、emitEnvironmentReminder 的 host 缺失双早退、emitProjectContextReminder 的 main 门与 catch warn（文案含 environmentId）、probeProjectContext（EnvironmentError 豁免其余重抛、fs/homeDir 双门、loadAgentsMdDetailed 的 paths 非空才通知、finally dispose）、missingWorkdirReminder（isNewTurn 门、非 local 早退、acquire 的 EnvironmentError 豁免、stat 三态判定（isDirectory 为 present、isHostFsNotFound/NotDirectory 为 missing、其余 unknown）、alreadyDisclosed 的 sameDir 比对、present 时已披露才发 available 文案、missing 时发 no longer exists 并披露 missingCwd）、dispose 三步、模块 'agentEnvironmentBinding' 注册与 11 序注入记录。
- `environmentBinding/agentEnvironment.ts` 全量：IAgentEnvironmentService/IAgentEnvironmentOverlay 双令牌（前者此前已在 RS）、acquireOrWhenReady 双路、pinnedGeneration、environmentTempTarget（acquire 失败返 undefined、tempDir 的 host.tempDir 优先 localTempDir 仅 local 环境、path.join 的 kimi-code/subdir 拼合、finally dispose）、snapshotAgentEnvironmentBinding（inspect 成功拼 environment 六字段含 capabilities 展开、失败回退 available:false 无 environment 键）、AgentEnvironmentService 全方法（构造双订阅——binding.onDidChange 直转发、resolver.onDidChange 的 environmentId 门与 current 同一性门（change.current 与 resolver.current 不等时跳过）、inspect/workspaceRoots（remote 无 cwd 时 inspect.host 的 try/catch 回退、resolveEffectiveWorkspaceRoots 调用）、isAvailable 的 ready 门与 capabilities.has 逐项、acquire/acquireWhenReady 的 overlay.decorate 包裹、dispose 三步、publishEnvironmentStatus 的 main+isAgentActive 双门与 publish(ev,agent) 双参）、模块 'agentEnvironmentBinding' Agent 作用域注册、DefaultAgentEnvironmentOverlay 的恒等 decorate 与 Session 作用域同名模块注册。

验证：新增冒烟 `.tmp/smoke_app79.mjs`（已入回收站），双侧对拍 **60/60 PASS**（exit 0）。覆盖：judgePrompt 双分支与转义、parseJudgeVerdict 直解/fenced/嵌入/逆序四路、capability 标记与转换、GoalJudge 的 transcript ok/retry/双失败/请求失败四路与 phase 序、非 main 早退、subagent 的 spawn 标签与 setMode auto 与 commandGuard veto 三判、workspace mutated 裁定、checkin 跳过、changeNotifier 的 seedBeliefs→modified 通知→hash 短路、skills 双发去重、subagents added 与 allowlist 过滤、mute/unmute、prepareForReload 双步、envBinding 的 seed 回退/bind 提交与 project_context 通知/同值 noop/rebindLocal 双透传/missing workdir 三态、agentEnvironmentService 的 available 双探针/overlay 计数/registry change 双门 publish、tempTarget 与 snapshot 双助手。首跑即全过，无 fixture 修正（注：79a 段文件曾被一份残缺旧稿覆盖致 goalJudgeService 主体缺失，已重写全量段并重拼复验——此条为本批过程事故，已在台账记明，不计为实现差异）。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第八十批：agent/workdirMove + undo + replayBuilder（9 文件 1953 行，含 contextOps/loopEventFold 子集）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-80 wrappers` a–d 段）：

- `workdirMove/workdirMove.ts`：WORKDIR_MOVED_REMINDER_VARIANT 常量与 IAgentWorkdirMoveService 令牌（'agentWorkdirMoveService'），余皆类型。
- `workdirMove/workdirMoveOps.ts` 全量：workdirMoveStateKey 的 defineState 链（EnvironmentSetBinding handler 的双 undefined 早退原样返回、null 清除与 ?? 保留双路）。
- `workdirMove/workdirMoveReminder.ts` 全量（守卫定义，与第79批子集同名导出不重复）：canonicalPathKey（normalize 加盘符小写）、isGlobalAgentsMdPath/globalAgentsMdPaths（第79批已定义同体，本批全文件移植时守卫沿用）、resolveProjectAgentsMdPath（全局排除、relative 为空/.. /绝对时取 normalizedPath）、extractProjectAgentsMdFiles（sha256Hex 哈希、content 透传）、overlaySnapshotHashes（snapshotFiles 缺失原样浅拷贝、byRel 以 relativePath 为键的整表替换语义）、selectWorkdirMoveBaseline（双空早退、disclosure 的 pending 同 cwd 优先否则 disclosure 三字段重组、compaction 时 promptBaseline、无披露回 pending??prompt）、buildWorkdirMovedReminder（sameDir 早退、old/new 双 Map 的 stale/fresh 双扫、moveLine 与 section 拼接、disclosure 三字段投影不含 content）、formatMovedAgentsMdSection（双空 undefined、仅 stale 时单句、header 的 stale+intro 合并与 blocks 的 From 注解拼接）、sha256Hex。
- `workdirMove/workdirMoveService.ts` 全量：AgentWorkdirMoveService（main 门才 register reminder、prepareRelocation 的 profileName+systemPrompt 双空早退、previous 双字段留存、syncAgentsMdSnapshot 先行于 baseline 计算、originCwd 三级取值（previous??disclosure.cwd??normalize(old)）、latestDisclosure 的 sameDir 判定与 oldWasDisclosed 双路（无披露时以 previousPendingBaseline 是否存在定性）、pendingBaseline 未披露复用早退、baseProjectFiles 的 disclosure 与 promptProjectBeliefs 双路、overlaySnapshotHashes 叠加、restoreAgentsMdSnapshot 的 main 门与 load+sync、provideReminder（local 环境门、profile 双空门、state 双空门、currentCwd 的 normalize、originCheckoutRoot 的 pending 同 cwd 复用否则 findProjectRoot、promptBaseline 组装、hasCompactionSummary 的 loop.history 扫描、selectWorkdirMoveBaseline 后 sameDir 早退、currentCheckoutRoot 与 loadAgentsMdForRoots 并发、extractProjectAgentsMdFiles 投影、buildWorkdirMovedReminder 直返）、promptProjectBeliefs（agentsMdPaths??systemPrompt 提取、splitAgentsMdFiles、extract 后三字段投影）、latestDisclosure 的逆序 injection+variant 扫描、readSnapshotFiles 的 try/catch 回退、nonEmptyCwd 双门、模块 'workdirMove' 注册与 10 序注入记录）。
- `contextMemory/contextOps.ts` 子集（本批移植 undo-cut 四函数，全文件归 contextMemory 批次）：computeUndoCut（injection 跳过、compaction_summary 止步、isPromptOwnedInjection 前插、remaining 递减）、isFullyUndoable、precheckUndo（三 reason 优先级 compaction>empty>insufficient）、formatUndoUnavailableMessage 三文案逐字。
- `contextMemory/loopEventFold.ts` 子集（placeToolCall 的 findIndex>splice 插入、recordedToolCall 的 arguments 优先级 argsRaw??args JSON??null 与四可选字段条件展开）。
- `contextMemory/compactionHandoff.ts` 子集：isCompactionSummaryMessage 一行谓词（origin.kind==='compaction_summary'，guard 定义）。
- `undo/turnUndo.ts` 全量：UNDO_PROTOCOL_EVENTS 七类数组、withLegacyUndoCheckpoints（silent+anchor 才 checkpoint、compaction/clear 双 clearCheckpoints 包裹、ContextUndo 仅缺失时注入且 count 校验）、isValidUndoCount、isUndoAnchorTurnPrompt（continue 拒绝、无 trigger/promptId/空 input 三空拒绝）、projectTurnUndo（clear/compaction 双重置、undo 的 pairedLegacy 跳过与 count 越界忽略、turn.cancel 的 target 门与 cancelledTurnIds 连续消费、turn.steer 的 notify trigger 伪装与 promptId 双源（messageId 优先 promptIds[0]）、turn.prompt 的 explicitTurnId 与 nextTurnId 推进、promptOwnedRecordStart 的 ownedMessage+injection 双轨回溯（ownedMessage 且已含 injection 才停））、cutTurnUndo（anchor 未命中与 count 非法双路返 projection 无 cut、line 为 cutIndex 行号减一）、wireLinesOf、turnPromptInput/asRecord 双助手。
- `undo/undo.ts`：IAgentConversationUndoService 令牌（'agentConversationUndoService'）。
- `undo/undoService.ts` 全量：ContextUndone 类此前已在 RS（守卫不重定义）、AgentConversationUndoService 全方法——availability 的 MAX_SAFE_INTEGER 全量、undo 的 isValidUndoCount 前门（REQUEST_INVALID 且 details.field==='count'，码值 request.invalid）与 undoQueue 串行尾链（失败不 poison）、undoNow 九步序（tryAcquireQuiescence 的 loop busy、compacting 的 compaction busy、restorePhase restoring 直抛 BugIndicatingError、failed 先 restore、非 ready 再抛、runGate.begin、assertUndoAvailable、removedFromTurnId 的 has/长度双门（anchorTurnIds 与 computeUndoCut 总数不等时返 undefined）、OPERATION_LOG 旗门下 restoreBeforeTurn、wire.switchBranch 的 ForkLineError 映射（SESSION_UNDO_UNAVAILABLE 与双 details）、dispatcher.restore 的一次重试 warn、resetLoop、recordTruncation、reconcileParticipants 双相（phase 精确匹配、allSettled 后逐项 error 日志）、flushAfterReconcile 的 catch 后重抛、reconcileLastPromptSafely 的 catch 吞、telemetry conversation_undo、ContextUndone 派发、finally quiescence.dispose）、forkError 的非 ForkLineError 直通、busyError 双文案、assertUndoAvailable 的 precheck 三字段 details、reconcileLastPrompt（非 main 早退、queue 中 tracked 末项优先、promptMetadataTextFromContentParts 的 hook part 过滤与 clientMetadata 条件来源、history 逆序 anchor 回退、metadata.update 与 SessionMetaUpdated publish 双写）、模块 'undo' 注册与 17 序注入记录。
- `replayBuilder/types.ts` 纯类型文件无运行时导出（台账声明跳过）。
- `replayBuilder/fold.ts` 全量：FOLD_RELEVANT_WIRE_TYPES 27 项与 FOLD_CARRYOVER_WIRE_TYPES 13 项双集合逐字、WireReplayFoldState 全状态机——apply 的 24 型 switch（append_message 的 turnId 注解读取、append_loop_event、undo、clear、apply_compaction、turn.prompt 的 updateTurnId、turn.steer 无操作、turn.ended、turn.cancel 的 target 门、full_compaction.begin/cancel 的 push/patch、goal 三型、forked、plan/spec 六型、config.update、permission.set_mode/record_approval_result、tools.update_store）、finish 的 pending 收尾、appendMessage 的 pending 期 deferred 入队、appendTurnEnded 的 turnId/reason 双门与 error 载荷条件键、flushDeferred 的 pending 门与 entry.time 保留、closePendingToolResults 的 interrupted 占位消息（createToolMessage 展开加 isError:true）、appendLoopEvent 五型（step.begin 先 closePending 再建 assistant 空消息、step.end 的 interrupted/error 豁免、content.part 的 unknown step 抛错文案、tool.call 的 placeToolCall/callIndex 双路与 toolCallDisplays 条件建键、tool.result 的 string/Array 双输出与 note 透传及已知 pending 门）、undo 的 injection 跳过与 compaction_summary 止步与 replay 双删（message 按对象同一性、turn_ended 按 removedFrom 索引）、clearContext 五清、applyCompaction（summary/contextSummary 双源回退、keptTail 的 legacy 选择（tokensAfter 与 keptUserMessageCount 双在时返空）、tokensAfter 的 estimate 双路、history 的 compactedCount 切片条件（keptUserMessageCount 缺失且 compactedCount<length 才保留尾））、patchLastCompaction 的 findLast 非 turn_ended 定位与 Object.assign 变异、selectLegacyKeptTail 的 20000 token 预算逆序选取、createGoal/updateGoal（status 缺失不 push、terminalReason 的 active 清除、budgetLimits 整表替换、complete 与 lifecycle 双 change 形、actor 透传）、applyForked 的 goal 清除与 system_trigger 消息、updateConfig 的 thinkingEffort??thinkingLevel、recordApprovalResult 的六字段投影、goalSnapshot/goalBudgetReport（remaining 三 Math.max(0) 与 overBudget 三或）、isRealUserInput 的 origin.kind 五路、readString/readNumber/readTurnEndReason/readErrorPayload（code/message 双门、name/details 条件展开、retryable 强转 boolean）/readCompactionSummary（summary string 直取、对象 content 的 text part 拼接）八读取器、journalMigrations（非 metadata 回退单迁移、metadata 畸形抛错、较新版本返空）、salvageJournalMigrations 的 catch 回退单迁移、migrateJournalRecords、foldWireRecords/foldWireRecordsSalvaging（逐条 try/catch 跳过坏记录）/selectFoldableWireRecords（metadata 首条保留、kept/skipped 分区）三入口与 turnId 注解管线（matchWireTurnInputRecords 的 appendIndex 映射）。

验证：新增冒烟 `.tmp/smoke_app80.mjs`（已入回收站），双侧对拍 **62/62 PASS**（exit 0）。覆盖：globalAgentsMdPaths 三键与盘符小写、extract/overlay 双函数、buildWorkdirMovedReminder 的 same-dir 早退与 stale/fresh 双文案、selectWorkdirMoveBaseline 四路、sha256 已知向量、isUndoAnchorTurnPrompt 五判、projectTurnUndo 的三锚点/undo/compaction/clear/owned-injection cutIndex、cutTurnUndo 双路、withLegacyUndoCheckpoints 的 checkpoint 计数与同 Map 回退、computeUndoCut 的 owned 前插 cutIndex 与 compaction 边界、precheck 三 reason 与 format 三文案、prepareRelocation 的 baseline 组装与 sync 先行、provideReminder 的 moved 全文与 same-dir noop、undoService 的 happy 九步序（order 断言 p1<flush<p2）、invalid count 后队列存活、loop/compaction 双 busy、ForkLineError 映射、insufficient 前门零 switch、fold 的基本/loop 乱序 placement/deferred 序/pending 中断占位/salvaging 跳过/selectFoldable 分区/undo+compaction 拼接/goal 生命周期+forked 清除/plan-spec-config-permission-store 六型。冒烟中 5 处失败经核为 fixture 错误（TurnPrompt/ContextUndo 键须按侧取类、REQUEST_INVALID 码值含点号、循环内变量名 sel 遮蔽外层 sel 致 TDZ、goal snapshot 的 turnsUsed 为 push 时刻值非最终值），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批；注： wrappers80c 的 reconcileParticipants filter 谓词意外重复一行，语义幂等，已在台账记明），cargo test 基线不变（177）。


## 第八十一批：agent/contextProjector + toolExecutor 全量（12 文件 2367 行，含 tool/executor legacy-adapter 与 contextMemory vacuousContent 子集）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-81 wrappers` a–d 段）：

- `contextMemory/vacuousContent.ts` 子集（guard 定义）：isVacuousContentPart（text/think 的 passthrough 形参双检、media/document 四型恒 false、默认 false）——renderToolResultForModel 此前已在 RS 不重定义。
- `contextProjector/contextProjector.ts`：MEDIA_DEGRADE_KEEP_RECENT=2 与 IAgentContextProjectorService 令牌（'agentContextProjectorService'），余皆类型（MediaStripSnapshot 以品牌符号声明，运行时结构为 {keys} 冻结对象）。
- `contextProjector/mediaProjection.ts` 全量：MEDIA_CONTAINER_KEY_CACHE WeakMap、isDegradableMediaPart（mediaOmissionOf 经 require @moonshot-ai/core/llm/message 实测可达）、markOmitted（omitMediaPart）、mediaStripKey（sha256(type\0id\0url) 且按容器对象缓存）、captureMediaStripSnapshot（Object.freeze({keys})）、stripMediaPartsBySnapshot（changed 标志决定原数组直返、messageChanged 决定消息对象替换、其余 part 原引用保留）、countMediaParts、degradeLeadingMediaParts（count<=0 直返、跨消息顺序递减 toDegrade、每消息 some 短路）。
- `contextProjector/requestSize.ts` 全量：estimateLlmRequestBytes（text/think+encrypted/image/audio/video 五路字节、omitted 优先走 mediaPlaceholderText 的按 kind 映射（image_url→image、video_url→video、其余 audio）、toolCalls.arguments 累加、null/undefined 归零）。
- `contextProjector/projection.ts` 全量：summarizeProjectionRepairs 九计数（whitespace 为 else 兜底类）、project/projectStrict 双入口、sliceLayout（partial 与 tool 跳过、assistant 置 sizing=false、lastNonToolIndex）、pairBlocks（partial 非 assistant 或有 toolCalls 或空 content 跳过、tool 消息在非 sizing 时按 openCalls 配对（无 toolCallId 跳过、未开丢弃 orphan、foreignBetween 标记与 reordered 异常）、空 content 与全 vacuous 双丢弃（后者发 vacuous_message_dropped）、markForeignBetween 对全部 openCalls 置位、exchange 建立与同 id superseded 合成 interrupted 并发 trailing 标记（ownerIndex>=lastNonToolIndex））、flattenBlocks（canMergeUserMessage 的 single/texts/parts 三态合并、appendMergeContent 的单 text 直入 texts 与多 part 的 text 累加加非 text 入 parts、flushMerge 的 single 直通与 texts 双换行 join 的 user 消息重建（name/toolCallId/partial 三键 undefined 恒写）、exchange 的 pending 三态输出（undefined 合成加异常、INTERRUPTED_RESULT 静默合成、实结果直通））、dedupeDuplicateToolCalls（call 去重、结果替换逻辑（先存 interrupted 后被实结果覆写、其余重复丢弃并异常）、全 vacuous 且无保留 call 时整消息丢弃并异常）、mergeConsecutiveAssistantMessages（content/toolCalls 双拼接）、dropLeadingNonUserMessages（逐条 leading 异常与 start===0 时浅拷贝）、projectedContent（tool 消息经 renderToolResultForModel 的 outputFromToolContent 单 text 解包）、cleanContent（blank 预扫 hasBlank、空白 text 的 thought_signature_b64 豁免、含空白内容才发 whitespace 异常、tool 空内容抛 REQUEST_INVALID——注 renderToolResultForModel 的空状态兜底使该抛错在常规路径不可达，冒烟实测确认）、TOOL_INTERRUPTED_TEXT 常量与 createInterruptedToolResult/isInterruptedToolResult、isBlankText、canMergeUserMessage（origin.kind==='user' 且 inTurn!==true）、hasDeclaredTools、toWireMessage（tool isError 时 attributes 条件展开）。
- `contextProjector/contextProjectorService.ts` 全量：contextProjectorLastRepairSignatureKey、AgentContextProjectorService（contributeState、project 的 strict 分流与 media 双策略（degradeCount in 判别、strip 快照）、captureMediaStripSnapshot/captureMediaDegradeCount（max(0,total-2)）、planMediaEviction 三段（预算内 undefined、degrade 后达标返 media-degraded 含双 count 差、否则 media-stripped 全量）、projectWithTrace 的 anomalies 收集、reportProjectionRepairs（trailing synthesized 过滤、空 notable 时 signature 置 null、signature 的 kind:toolCallId 排序拼接与 memo 短路、summarize 解构后 log.warn 九字段加 toolCallIds 前 5 与 telemetry snake_case 九字段双写）、模块 'contextProjector' 注册与 3 序注入记录。
- `tool/executor/{index,tool-executor,output-store,types,validate}.ts` 再导出层：ToolExecutor/isToolDetachAck/textToolContent、FileBody/OutputBody/fileOutputStore/memoryOutputStore、ToolTimeoutError、repairToolArgs/toolArgsError 十一导出经 require @moonshot-ai/core/tool/* 逐名 guard 赋值（实测 bun 可达；后续工具批次直连同源）。
- `tool/executor/legacy-adapter.ts` 全量：LEGACY_ABORT_GRACE_MS=2000、LegacyExecutableToolAdapter（name/description/parameters/deferred 四 getter 委托 legacy、prepare 的 resolveExecution 双路（无 execute 键走 synthetic 并 finalize+coerce、execute 键走 prepared 六字段加 cancellation:{}）、execute 的 legacyContext 组装（detach 双调 onDetach+detach、onDetach acknowledge 透传、onUpdate/taskId/write/set 转发）、durationMs 的 ??= 三写点与 onExecuted 的取走置空幂等、finally 的 cancellation.timer 清理、stopping 的非 execute 直接 abandon 与 2s 宽限 timer（执行 stopping 回调后仍设 timer、到时补 duration 并 abandon）、finalize 的 finalizer 可选与 normalizeLegacyResult 收尾、update 的 fields 先行与 stdout/stderr/status/progress/custom 五 kind 分派）、legacyToolDurationMs、coerceLegacyResult 三路错误文案逐字、normalizeLegacyResult 的空串/空数组双空、media 存在时无文本前置 TOOL_OUTPUT_NON_TEXT、纯文本拼接、note 非 string 删除、truncated 非 true 删除、legacyResult/toLegacyToolReturn（string 走 textToolContent、note 字符串追加 part、isError 的 failed outcome 含 reason 回退与 stopTurn 条件展开）、contentText 的 \n join。
- `toolExecutor/toolExecutorEvents.ts` 全量：ToolCallStarted/ToolUpdated/ToolResultEvent/ToolProgress 四 observable 事件类（type 串逐字）。
- `toolExecutor/beforeToolExecuteEvent.ts` 全量（denyToolExecution 此前第75批等价定义沿用）：BeforeToolExecuteEventImpl（veto ??= 首胜、allow、pass ??= 首胜、waitUntil 入队、closeRegistration 后四方法经 assertOpen 抛 BugIndicatingError 逐字文案、vetoResult/finalAllowed/passMetadata/pendingVetos 四 getter）、BeforeToolExecuteEmitter（isDisposed/_listeners 空双短路、逐 listener await 且 allow/veto 短路、closeRegistration 后 pendingVetos 逐个 await（veto 短路、executionMetadata ??= 合并）、最终 passMetadata 二态返回；RS Emitter 的 _listeners 条目形状 {listener,thisArg} 经探针确认同构）。
- `toolExecutor/legacyHooks.ts` 全量：legacyExecutionContext（非 execute 抛 'Legacy tool is not executable'、toolCall.arguments 的 JSON.stringify）、registerLegacyStarting 直通、runLegacyStarting（临时 emitter 的 event 注册与 fireBeforeExecute）、legacyStartingDecision（allow→skipPermitting、veto→reject+toLegacyToolReturn、executionMetadata 写 context.context.metadata）、legacySkipPermitting、runLegacyBeforeExecute（AsyncEmitter 的 fireAsync 转发）、legacyDidExecuteContext（synthetic/invalid/resolve/starting-permitting/aborted/executed 六 outcome 判定、accesses 仅 execute 透传、result 经 legacyResultOf）、legacyResultToToolResult（failed 时保留原 outcome 或合成 after-execute 错误、成功时替换 content 与 success outcome）、legacyResultOf（synthetic 直返 prepared.result、execute 且 result 已填直返、兜底 content 全 text 拼接与 isError 三态键与 stopTurn 条件展开）、legacyRejectedResult（starting/rejected 形）、textOf。
- `toolExecutor/toolScheduler.ts` 全量：ToolScheduler（add 的 aborted 即时拒绝、controlled promise 的 catch 吞、abort 时 queued 移除并 reject 并 startQueuedTasks、isBlocked 的 active+queued 双查、start 的同步抛错走 reject+finish、result 双 then 的 resolve/reject 转发与 finally finish、lease 的 notifyStarted/failStarted 双闸与 release 幂等闭包、startQueuedTasks 的 aborted 过滤与重排入队、removeAbortListener）、createControlledPromise 的 Object.assign 挂载。
- `toolExecutor/toolExecutorService.ts` 全量：toolExecutorToolCallDupTypesKey/toolExecutorDupTypeTurnIdKey 双 defineState、AgentToolExecutorService 全方法——构造（contributeState×2、resetHook 的 turnId 变更清 dupTypes、legacyHook 的 fireBeforeExecute+legacyStartingDecision、forkHook 的 starting 双发射器+guards 循环与 beforeExecute 的 willExecuteEmitter.fireAsync 与 afterExecute 的 executedPrepared 分流及 onDidExecuteTool 失败时 prepared.result 回写与 legacyRejectedResult、internalHook 的 lease 租赁与 onExecuted 回收、ToolExecutor 构造的 outputStore 回退 memoryOutputStore 与 get hook 的逐点位注册序 [reset,legacy,...hooks,fork,internal] 与 bind(this)、既有 registry 工具的 registerTool 预热、legacyStarting 与 registry.onDidChange 双 _register）、toolCallDupTypes/dupTypeTurnId 双 getter-setter、preflightMessage（missing describer 优先、guard 循环、unavailable describer 兜底）、registerHook 的 splice 移除、registerLegacyStarting/registerToolCallGuard/registerUnavailableToolDescriber/registerMissingToolDescriber 四注册面（后两者单例覆写语义）、execute 的 launch 先行循环（awaitPrepared 的 observe+then 双 finish 幂等、stopBatch 的 execute 与 result 双判、watchAbort 的 stop 转发与 listener 清理）与 drain 的 Promise.race 竞速收割（error 走 failedToolResult、成功走 executionResult）、executionResult 的 legacy/output 三路取值与 stopTurn/stopBatchAfterThis 合并、wrapExecute 的 onExecuteTool.run 包裹（terminalError 优先重抛、abort 文案与 hook 失败文案双路、returned 缺失的 no-result 兜底）、handlers/handler/handlerForCall/release（batchByTask 与 leases 双清、handlers 计数归零删 batch）、batch 的 turnId:step??taskId 键、recordDupType、registerTool 的 adapter 构造与 truncateForModel finalizer、registryChanged 的 unregistered 同一性门、observe（created 的 liveHandlers/taskIdsByCall/batch 计数三登记与 wait().catch release、announce 门、detached 时 lease 回收、ToolUpdated 派发含 output 条件键、progress/status 双签名的 WeakMap 去重与 ToolProgress 派发、output 短路返、终态三 status 门与 completed WeakSet 单次、ToolResultEvent 的 textToolOutput 与 synthetic 条件键、track 调用）、announce 的 phase/status 四 ready 条件与 ToolCallStarted 派发、resultOf/finalContent/track（legacyToolDurationMs、dup_type 读后删、error_type 条件键、tool_call 遥测）、textToolOutput/skippedToolResult/failedToolResult/coreResultFromLegacy 四助手逐字、模块 'toolExecutor' 注册与 7 序注入记录（IAgentTaskOutputService 令牌于段首 guard 预声明，字符串 'agentTaskOutputService' 已对 TS 核对）。

验证：新增冒烟 `.tmp/smoke_app81.mjs`（已入回收站），双侧对拍 **84/84 PASS**（exit 0）。覆盖：estimateLlmRequestBytes 五路字节与 omitted 占位、media 快照冻结与 strip/degrade 双路及 foreign 快照 noop、project 的 basic 配对/synthesized/orphan/reordered/sizing 直通/user 合并/blank-vacuous/empty 状态兜底、projectStrict 三修复、summarize 九计数、projector 的 media 双策略/planMediaEviction 双计划/repair 签名 memo 与 trailing 过滤、BeforeToolExecuteEmitter 的 veto 短路/pass 元数据合并/关闭后调用抛错、ToolScheduler 的冲突串行/abort queued/lease 阻塞、legacyAdapter 的 prepare/execute/synthetic/coerce/normalize/stopping 与 update 五映射、legacyHooks 的 outcome 六判与 decision 三路、toolExecutor 服务的 echo 执行/迟注册/未知工具/guard/missing describer/stopBatch 跳过序（skipped 先于 stopper 产出，双侧一致）/dup_type 遥测/handlers 运行时可见。冒烟中 7 处失败经核为 fixture 错误（手算字节数、foreign 消息 flatten 于 exchange 之后、全空白单 part 不发 vacuous 异常、空工具结果经 renderStatus 兜底不抛、planMediaEviction 预算估算误用双重包装、非对象 prepare 返回使 'execute' in 检查本身抛 TypeError——双侧忠实复现、stopBatch 结果序为 skipped 先行），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批），cargo test 基线不变（177）。


## 第八十二批：agent/toolSelect 全量（9 文件 2083 行，含 mcpCore/tool-naming 与 systemReminder 助手）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-82 wrappers` a–e 段）：

- `mcpCore/tool-naming.ts` 全量（guard 定义）：sanitizeMcpNamePart（非字母数字下划线连字符转 _ 并折叠重复 _）、qualifyMcpToolName（mcp__ 前缀与 __ 分隔、64 字上限时 FNV-1a 稳定哈希尾 8 hex 截断并以 _ 连接）。
- `human/utils/systemReminder.ts` 子集（guard，经 llm-adapter/contract/compaction 再导出链）：wrapSystemReminder（trim 后双侧包围）、systemReminderContent（双侧标记剥离）。
- `toolSelect/toolSelect.ts`：IAgentToolSelectService 令牌（'agentToolSelectService'），SELECT_TOOLS_TOOL_NAME 此前已在 RS，余皆类型。
- `toolSelect/toolSelectOps.ts` 全量（guard，签名函数与事件类既有 RS 导出时沿用）：toolSelectSchemaSignature/toolSelectParametersSignature 直通 toolContract、ToolSelectInitialized/ToolSelectToolsChanged 双 durable 事件类与 schema（components 以 custom 工具对象）、registerEvent2Class 双注册 try/catch 守卫、toolSelectKey 的 .on 双 handler（Initialized 的 initial 已存早退与双拷贝、ToolsChanged 的 removed 集合过滤加 added 按名排序与 changes 追加）。
- `toolSelect/dynamicTools.ts` 全量：三变体常量与 NO_LOADABLE_TOOLS_MESSAGE、isDynamicToolSchemaMessage/isRetrievedToolsAnnouncement/isLoadableToolsAnnouncement（injection variant 与 system_trigger name 双来源）/isToolSelectAnnouncementDisclosure（revision 数门加 snapshot/delta 双形）、announcementDisclosure 的 injection 门、isAddedRemovedAnnouncement、stripDynamicToolContext（select_tools callId 收集、快路径原样直返、snapshot 公告丢弃、delta 公告以 disclosure 或 tools_added/removed 文本块双路取名单后 wrapSystemReminder 重写、dynamic schema 消息剥 tools 键后空则丢弃、tool 消息按 hiddenCallIds 过滤、assistant 的 select_tools call 过滤与空消息丢弃）、collectLoadedDynamicTools（removed 名删除处理、schema 消息登记、末尾 current 对账（非 mcp 缺失删除、签名不等删除））、collectPendingSchemaUpdateNames（first/latest 双 Map、latest 等 current 且 first 不等 current 才 pending）、foldAnnouncedToolNames（removed 先删后 added 序）、matchToolNameBlocks（正则 lastIndex 复位、逐行 trim 非空收集）、renderRetrievedToolsAnnouncement（oneLine 120 字截断、空与非空双引导文案、末尾 replaces 句）、stripStaleRetrievedToolsAnnouncements（仅留末条、count<=1 直返）、renderLoadableToolsAnnouncement（removed/added 双块序、hasLoadableTools 双分支文案五句）、renderRuntimeToolChangeReminder（三段拼合）。
- `toolSelect/toolRetriever.ts` 全量：BM25 七常量与 STOPWORDS 39 词、rankToolsByQuery（limit 钳位 1..50、空 entries 直返、空 query 前 N 零分、mcp server 前缀直达（matchMcpServerQuery 命中且有命中时短路返 score 1 的排序结果）、stopwords 过滤后 queryTokens 全空回退零分、documents 的 name 双计与参数名入文档、DF 与平均长度、idf 公式、名称精确 EXACT_NAME_BOOST、nameTokens 命中时 NAME_TOKEN_BOOST×idf/maxIdf 追加、排序 score 降序加 name 升序、MIN_SCORE_RATIO 0.15 过滤）、matchMcpServerQuery（懒惰组加可选 __\* 回溯语义——全名含双下划线工具后缀时整名命中并拼尾 __，冒烟实测确认）、documentTokens/parameterNames 的 isRecord 双门与 32 上限、splitIdentifier 的 camel 与字母数字双拆、tokenize 的 NFKC 规范化、Han 单字加双字 bigram 汉字路径。
- `toolSelect/toolSelectService.ts` 全量（拆 c/d 两段，后段经 Object.assign 挂载——本段无 getter 键故安全）：toolSelectPendingLoadedKey defineState、STOP_RETRY_THRESHOLD=2/RETRIEVAL_MIN_TOOLS=20/RETRIEVAL_TOP_K=10/EMPTY_TOOL_PARAMETERS 四常量、AgentToolSelectService 全方法——构造（双 contributeState、registerUnavailable/MissingToolDescriber 双注册、FullCompactionBegin 快照/CompactionCancelled 清空/CompactionCompleted 清 pending 并恢复三订阅、ContextSpliced 双订阅（deleteCount 0 或 messages 非空时 dropPendingLoadedNotLanded、notifiedUpdates 按 surviving systemReminderContent 回收））、pendingLoaded getter、dropPendingLoadedNotLanded、snapshot/restorePreCompactionLoadedTools（enabled 门、activeLoadedToolNames 遍历、undefined info 的 mcp 判定与 loadable+active 双判、finally 清快照）、enabled 双真值、prepareForRequest 的 reconcileTail 串行（含 abortable(signal)）、awaitInitialMcp 的 remainingMs 计算与 timeoutOutcome 竞速及 deadline.clear、defaultTools/requestTools（disclosure 双路：true 时 deferred 丢弃且 select_tools 保留、false 时 select_tools 丢弃且 deferred 剥键、withDefaultTools 的 restoredNames 过滤、withInlineRuntimeTools 的 inline 追加与 parameters 缺省）、shapeTools/shapeHistory（非 disclosure 走 stripDynamicToolContext、disclosure 的 deferredNames/initialTools 过滤、withoutSnapshot 的 retrieved 豁免与 snapshot disclosure 剔除、retrievalMode 与 initialTools 空双路直返、快照注入消息的 wrapSystemReminder 与 revision 0 disclosure）、load（denied 优先于 loadable 的判定序、toLoad/alreadyAvailable/alreadyCallable/staleLoaded/unknown 五桶、escalated 的小写键 attemptsByKey 防同批重复计数、STOP_RETRY_THRESHOLD（2）升级、suggestions 仅对 unknown 且 caseFix 优先的 suggestToolNames（mcp 前缀剥离后子串、段尾长≥3 子串双路、sort 后取 3）、pendingLoaded 写入、schemas 的 schemaOf 平坦映射、loadable 列表的 loaded 排除）、drainPendingToolSchemas（enabled 门、排序、schemaOf 缺失跳过不删 pending、空返 undefined）、loadableToolsAnnouncement（disabled 时 snapshot 非空抑制）、retrievedToolsAnnouncement（initial 缺失与 <20 双门、retrievalAnnouncement 的 candidates 过滤、rank 空回退前 10 零分、announcement 与 history 末 retrieved 文本相等时抑制、tool_retrieval announce 遥测、snapshot disclosure 全量 entries）、buildLoadableToolsAnnouncement（retrieval 模式早退、lastRevision 双路（undefined 或超前走 legacy 优先否则 snapshot）、mergeToolChanges 后 added 的 loadable 过滤与 switchedInline 排除、delta 双 part 含 toolLifecyclePart）、legacyAnnouncement（foldAnnouncedToolNames 基线、excludeBaseline 的 initialNames 排除、known 的 current+initial+changes 三源、removed 的 known 查找投影、loadable>0 时 delta/undefined 双路、空时 NO_LOADABLE 抑制与空 snapshot 兜底）、modelState/currentTools/initialSelectTools/activeTools/liveTools（listLive??list 回退、normalizeTool 的 structuredClone 与缺省 parameters）、reconcile（initial 缺失时 Initialized 派发并 notifyUpdatedTools 直返、pendingMcpPrefixes 的 sanitize 前缀、removed 的 runtime disclosure 变更必删与 pending mcp 豁免、added 的 runtime 标记与 disclosure 变更重加、notifyUpdatedTools 的 live 签名比对、parametersChanged 双签名键、guidance 双文案、tool_update_pending variant 的 deliver:'now'）、notifyUpdatedTools 的 loaded 计算、defaultToolsForDisclosure/capableTools（initial 优先 current 覆写、runtime-only 追加）、shapeToolsForDisclosure（select_tools 直通、非 loadable 直通、未 loaded 且未 pending 跳过、loaded 者标 deferred:true）、resetFailuresIfToolsChanged（tools 数组引用+policy+revision 三键短路、environment JSON 的六元组排序、相等跳过否则清 failures 与 attempts）、loadedToolNames/historicallyLoadedToolNames/activeLoadedToolNames、loadableEntries/loadableToolNames、search（disabled 空返、tool_retrieval search 遥测）、isInactiveLoadedTool/isLoadedToolActive（undefined info 的 mcp+active 双判、disabled 时仅 policy、enabled 时 pendingSchemaUpdate 排除加 loadable loaded 门）、isDynamicallyLoadable（inline 恒 false、deferred 或 runtime 且 initial 无同名非 deferred）、isStaticCallable/isToolActiveForSelection、shapeActiveHistory（inlineNames 集、first/latest 声明映射、pendingSchemaUpdates、declaredDynamicTools 贯穿、shapeLifecycleAnnouncement 前置、next===message 时原样保留与 shaped 延续、undefined next 跳过）、shapeLifecycleAnnouncement（readToolLifecycleMeta 经 require @moonshot-ai/core/llm/message 取用、declaredDynamicTools.delete 的 removed 过滤、replacement 双路（part 自身文本替换的 system-reminder 保持、空文本 part 回写前一 part）、meta 的 removed 收窄重写、ensureCopy 惰性拷贝）、shapeActiveMessage（system 非消息直返、info/active 双判、keep 五条件（首声明、非 inline、mcp 与 builtin 双签名路）、schemaUpdates 的 latest+pending 双门、kept 的 slice 惰性、content 追加 schemaUpdate 文案、kept 空且 content/toolCalls 双空时返 undefined）、schemaOf/activeEntries（select_tools 的 disclosure 特例保活）、shouldIntercept/describeUnavailableTool（pendingSchemaUpdate 优先于 inactive 与 not-loaded 三路）/describeMissingTool（mcp 断连与通用注销双文案）、normalizeTool/renderSnapshotAnnouncement/toolLifecyclePart/mergeToolChanges（first/last 双 Map 与 unchanged 三等值）/renderDeltaAnnouncement/latestUserQuery（origin 非 user 跳过、text 累加后 trim 非空）/lastRetrievedAnnouncementText/schemaUpdateUnsupportedToolOutput/notLoadedToolOutput/suggestToolNames/inactiveLoadedToolOutput 七助手、模块 'toolSelect' 注册与 13 序注入记录。
- `toolSelect/toolSelectAnnouncementsService.ts` 全量：IAgentToolSelectAnnouncementsService 令牌（'agentToolSelectAnnouncementsService'）、双 reminder.register（loadable 的 isToolSelectAnnouncementDisclosure 类型守卫后转发、retrieved 的 prepare 后直取）、模块 'toolSelect' 注册。
- `toolSelect/toolSelectSchemasService.ts` 全量：IAgentToolSelectSchemasService 令牌（'agentToolSelectSchemasService'）、dynamic_tool_schema 变体的 drain 后 system 消息组装（{message:{role,content:[],tools}}）、模块 'toolSelect' 注册。

验证：新增冒烟 `.tmp/smoke_app82.mjs`（已入回收站），双侧对拍 **62/62 PASS**（exit 0）。覆盖：tool-naming 截断哈希、systemReminder 往返、rankToolsByQuery 七场景（空查/精确 boost/server 前缀/stopword 回退/CJK/limit 钳位）、matchMcpServerQuery 回溯语义、dynamicTools 四渲染器逐字、stripDynamicToolContext 的 call 过滤与 snapshot/delta 双公告、collect 双函数、foldAnnouncedToolNames、stripStaleRetrieved、toolSelectService 的 initialize 序与幂等、load 五桶与 drain、alreadyAvailable 的 history 落地、describeUnavailable 双路、policyDenied、search 遥测、announcements snapshot→delta 迁移、requestTools 双模式、两附属服务接线。冒烟中 7 处失败经核为 fixture 错误（registry 的 disclosure/source 须经 register options 而非工具对象、localeCompare 排序序与手写期望不符、pendingSchemaUpdate 用例的 current 须等于 latest、matchMcpServerQuery 对全名回溯命中、announcement 无披露时走 legacy delta 而非 snapshot、fake dispatcher 表达式括号错误、sel 变量名遮蔽 TDZ），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批；注： wrappers82c 类体闭合缺失与 82d 一处括号计数错误均在本批拼接期修复并复验，台账记明），cargo test 基线不变（177）。


## 第八十三批：agent/task 非 service 部分（14 文件 1592 行，taskService.ts 1879 行留第84批）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-83 wrappers` a–d 段）：

- `task/errors.ts`：TaskErrors 错误域此前已在 RS（守卫不重注册），retryable 数组 ['task.limit_exceeded'] 与双码逐字。
- `task/textAlign.ts` 全量：alignToCharacterStart（offset<=0 返 0、续字节 0b10 前缀跳过、越界返 offset 原值）。
- `task/wallTime.ts` 全量：formatTaskWallTime（endedAt??nowMs 减 startedAt 下限 0、三位小数秒）。
- `task/types.ts` 运行时子集：TERMINAL_STATUSES 五状态集，余皆类型。
- `task/task.ts`：IAgentTaskService 令牌（'agentTaskService'，此前已在 RS 故守卫），余皆类型与 AgentTaskPersistence 再导出（persist 本体见下）。
- `task/notificationXml.ts` 全量：NOTIFICATION_TITLE_LABEL/SEVERITY_LABEL 双常量、renderNotificationXml（五必填 attr 缺省 'unknown'、agent_id 可选段、title/severity/body 非空才出行、children??extraBlocks 的字符串直用与数组过滤空串/非串、escapeXmlAttr 转义）、stringAttr/optionalStringAttr/childBlocks 三助手。
- `task/completionRestore.ts` 全量：restoreTaskCompletions（readTaskRestore 的 journal 弃置、delivered 集合三源登记（messages+pending 的 contextFromHistoryEntry origin、human journal 的 agentId 过滤与 append_message 门、restorable 中 task.waitDelivered 的 keys 直加）、终态门（TERMINAL_STATUSES、lost 且 isLive 跳过、detached===false 与 terminalNotificationSuppressed 双跳、notificationId 拼装后 delivered 比对、toolCallId 的 question 与 parent 双路）；contextFromHistoryEntry 本批经懒 require TS loop/history 并以 entry.origin??attributes.origin 回退（loop 本体批次直连化台账声明）。
- `task/configSection.ts` 全量（guard 定义，schema/bindings 此前已在 RS 则沿用）：TASK_SECTION='task'、LEGACY_BACKGROUND_SECTION='background'、PrintBackgroundModeSchema 三枚举、AgentTaskConfigSchema 九字段、resolveAgentTaskConfig（legacy/current 双读 spread 合并后者胜）、resolvePrintBackgroundMode（三分支 exit>keepAlive drain>steer）、六环境变量常量、parsePositiveInt/parseNonNegativeInt（编号正则加 safe integer 双门、前者 >0 后者 >=0）、parsePrintBackgroundMode、taskEnvBindings 六字段映射、stripTaskEnv、双 registerConfigSection（task 与 background 同 schema 同 bindings，guard 防重复）。
- `task/printDefaults.ts` 全量：PRINT_WAIT_CEILING_S_DEFAULT（MAX_TIMER_DELAY_MS/1000 取整）、PRINT_MAX_TURNS_DEFAULT=100000、三零默认常量、isUnset 四源（user/env/memory 有值即否、effective 缺失为真、effective 等 defaultValue 为真）、fillSectionDefault（inspect 后 unset 且 legacy userValue 缺失才以 Memory 目标 set 全量 value 合并）、applyPrintModeConfigDefaults 四填（task.bashTaskTimeoutS 附 legacy userValue 豁免、loopControl.maxStepsPerTurn=0、subagent.timeoutMs=0、swarm.timeoutMs=0——SWARM_SECTION 字面经模块常量 'swarm' 对齐）。
- `task/taskOps.ts` 全量（schema 常量重命名 83 后缀避既有声明冲突，类与 key 经探针确认此前已在 RS 故守卫沿用）：TaskStarted/TaskTerminated 双 durable+observable 事件类（Terminated 的 outputTail 可选）、TaskTerminatedNotice/TaskNotified/TaskOutput 三 observable 类（Notice 与 Terminated 同 type 'task.terminated'）、TaskWaitDelivered durable 类、taskKey defineState 链（Started 的 s.set、Terminated 的 set 加 instanceof 门后 ctx.emit Notice 发射）。
- `task/handler.ts` 全量：agentTaskInfo（fields.task 缺失抛 TypeError 逐字文案、timing.execute??total 双源、base 十字段拼装、process/agent/question 三 kind 分派（question 的 toolCallId??snapshot.id 回退）、stopReason 的 fields??snapshot 双源）、agentTaskStatus（timedOut 且非 running/stopping 优先 timed_out、五状态映射）。
- `task/persist.ts` 全量：VALID_TASK_ID 正则与 TASK_READ_CONCURRENCY=16、TASKS_SCOPE/OUTPUT_LOG_KEY/JSON_SUFFIX/OUTPUT_TAIL_ALIGN_BYTES=4 四常量、validateTaskId 抛 BugIndicatingError 逐字、isTaskOutputFilePath（绝对且无 NUL、relative 三段恰为 tasks/<id>/output.log）、AgentTaskPersistence 全方法——primaryRoot/tasksScope/taskOutputScope/taskOutputFileAt、outputPathFor 的 spill 优先、mirrorOutput（WeakMap mirrors 缓存的 scope+size 比对、mkdir+writeText、失败删 mirrors）、serializeOutput 的 outputTails 串行尾链、taskOutputFile、open 的 bodies/outputs 双缓存与 closed 复用门、createOutputBody 的 sizeSync、writeTask/readTask（validate、docs.get、isReadablePersistedTask 门、fallbackRoot 回退）、appendTaskOutput（空 chunk 直返、serializeOutput 内 open+preview(0) 取 previousSize、append 返 undefined 抛错文案、flush、spill 的 mirrors.set 增量 appendText 与 mirrorOutput 全量双路）、taskOutputSizeBytes/taskOutputExists、readTaskOutputBytes（trunc 钳位、空返、subarray 解码）、readTaskOutputTailBytes（双 root 序、offset=size 时空 Uint8Array、readStream 分片 concat）、readTaskOutputSnapshot（locateTaskOutput 双 root、previewBytes=0 或 total=0 时空 preview 直返、tail 窗口的 alignToCharacterStart 对齐）、locateTaskOutput/readTaskOutputTail/readOutputRange（单 chunk 直返与多 chunk 合并）、listTasks（primary 的 reservedIds 阻断 fallback 同 id、sort by taskId）、listTasksAt（keys 排序、JSON 后缀与 VALID 过滤、16 并发 worker 的 next 索引分配、get 失败吞）、readTaskOutputData 双 root、normalizePersistedTask（legacy 分流与 detached??true）、legacyPersistedTaskToInfo（agent- 前缀定 kind、optionalNonEmptyString 的 trim 门、timeoutMs 数值门）、legacyStatusToCurrent（awaiting_approval→running、failed+timed_out→timed_out）、isReadablePersistedTask（isRecord 加 taskId/task_id 任一为 string）、isLegacyPersistedTask（'task_id' in）、StorageOutputBody（extends core OutputBody，persist 走 bytes.append、readPersisted 的 size 未定义返 '' 与 end 钳位与 readStream 拼接解码）、isRecord/optionalNonEmptyString 双助手。
- `task/taskOutput.ts` 全量：QUESTION_ANSWER_INLINE_BYTES=16000、IAgentTaskOutputService 令牌（'agentTaskOutputService'）、AgentTaskOutputService（构造的 fallbackRoot 仅 main、agentDir 的 sessionDir/agents/agentId 拼合、docs 与 bytes 同一 byteStore 双传、spillTarget 闭包 environmentTempTarget、open/appendTaskOutput/readTaskOutputSnapshot/readTaskOutputTail 四直通、createCompletion 的 snapshot 缺失时 notificationOutputSnapshot 与 catch 后 error 日志加 emptyOutputSnapshot 回退、notificationOutputSnapshot 的 question 全量预览与 process 零预览加 fullOutputAvailable 双路）、createTaskCompletionEntry（buildAgentTaskNotification 的 origin 三字段拼装、createUserMessage 经 require @moonshot-ai/core/llm/message 取 core 版——llm-adapter 同名函数只收 content 会丢 options，冒烟实测后修正为 core 直连，origin 落 attributes.origin）、emptyOutputSnapshot 五字段、taskNotificationId 拼装、buildAgentTaskNotification（question 标题/正文优先、agent_id 仅 agent kind、severity 双值）、buildAgentTaskNotificationBody（timed_out/killed-user-cancel/stopReason 三 baseLine 分支、wall time 前缀、非 agent 或 completed 直返、agentId 缺失或等于 taskId 直返、recovery 五段文案）、agentTaskNotificationChildren（question inline 优先答块、fullOutputAvailable 的 output-file 块、preview 非空才 preview 块、其余 undefined）、inlinesQuestionAnswer/renderAnswerBlock（escapeXmlTags）、questionNotificationText/questionOutcome（answered/dismissed 双判、answers 非对象返 undefined）、renderOutputFileBlock（escapeXmlAttr 路径加 escapeXml 正文）、renderOutputPreviewBlock（truncated 双文案）、isSerializedUserCancellation（与 userCancellationReason().message 等值比对）、模块 'taskOutput' 注册与 5 序注入记录。
- `task/tools/format.ts` 全量：formatValue（string 直用余者 String）、fieldName（大写转 _小写）、formatPlainObject（undefined/null 过滤、snake_case 键）、formatTaskRecord（剥 startedAt/endedAt 后 body 与 wall time 双行拼合、空 body 仅 wall time）。

验证：新增冒烟 `.tmp/smoke_app83.mjs`（已入回收站），双侧对拍 **48/48 PASS**（exit 0）。覆盖：alignToCharacterStart 六偏移（含越界返原值）、wallTime 三例、notificationXml 双形态逐字、configSection 的 merge 与三分支 mode 与 env 解析六项、TERMINAL_STATUSES、format 双助手、printDefaults 的四填与 set 值全跳（legacy 豁免含于内）、persist 的 invalid id 抛错、roundtrip 的 detached 缺省、legacy 归一（awaiting_approval→running、stopReason 空白转 undefined、agent 前缀定 kind）、listTasks 的 reserved 阻断与过滤、append/read/snapshot/tail 的字节精确性（含 ö 多字节 read 切片、preview 对齐）、taskOutputFile 路径与 isTaskOutputFilePath 双判、open body 的 preview totalBytes、createCompletion 的 process 文件块与 agent recovery 与 question answered 三路、restoreTaskCompletions 的三源去重与 lost-live 跳过、agentTaskInfo 四 kind 与 timed_out 优先与缺字段抛错。冒烟中 5 处失败经核为 fixture 错误（越界 offset 返原值非钳位、legacy id 须合 VALID_TASK_ID 的 8 尾格式、按字节切片的 ö 预期、createUserMessage 须取 core 版而非 llm-adapter 版——此条为段实现选源错误，已修正为 core 直连并重拼复验，台账记明），修正复跑全过。

无新 Rust 代码（纯 JS 复刻批；注： wrappers83b 的 schema 常量与既有 slice 同名冲突，已改名 83 后缀重拼），cargo test 基线不变（177）。

注：终验时发现 Node 下 @moonshot-ai/core/tool/output-store 因 TS 参数属性无法 strip 而 require 失败（bun 可加载），致 StorageOutputBody 基类 undefined 在 rust-anything 加载时崩溃；已于 83c 段首补最小 OutputBody 回退实现（仅 Node 路径走回退，bun 走真 core 类），Node 加载与 1245/1245 回放复验通过。

下一批：第84批 agent/task/taskService.ts（1879 行）。


## 第八十四批：agent/task/taskService.ts 全量（1879 行，task 子系统收口）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-84 wrappers` a–b 段；类跨段拼接：84a 打开类体、84b 续写方法后闭合，类内 getter 直写类体）：

- `agent/tools/task/task-list/taskListTool.ts` 的 formatTaskList 子集（guard 定义，TaskListTool 本体归 tools 批次）：active/background 双 label、空列表文案、各任务经 formatTaskRecord 以 \n---\n 连接。
- `agent/tools/task/task-wait/flag.ts` 全量（guard 定义并注册）：WAIT_FOR_FLAG_ID='wait_for'、WAIT_FOR_FLAG_ENV、waitForFlag 定义（tui/desktop/web 三 ga、immediate）经 registerFlagDefinition 注册（try/catch 守卫重复注册）。
- `task/taskService.ts` 常量与文件级助手（段内 acv284 前缀名，与第83批 taskOutput 段的同名助手区分——该段 buildAgentTaskNotification 为 (info, output) 双参签名，本批三参版 (info, nowMs, output) 独立命名不覆盖 module.exports 既有导出）：MAX_OUTPUT_BYTES=1MiB、MAX_SETTLED_TASK_ENTRIES=200、TERMINAL_RETAINED_OUTPUT_BYTES=64KiB、TERMINAL_OUTPUT_TAIL_BYTES=4KiB、MAX_TASK_OUTPUT_BYTES=16MiB、SIGTERM_GRACE_MS=5000、TASK_ID_ALPHABET=36 字符、SESSION_CLOSED_REASON='Session closed'、NOTIFICATION_FALLBACK_PREVIEW_BYTES=3000、QUESTION_ANSWER_INLINE_BYTES=16000、ACTIVE_BACKGROUND_TASK_INJECTION_VARIANT='background_task_status'、TASK_RESUME_TERMINATION_VARIANT='task_resume_termination'、ACTIVE_BACKGROUND_TASK_GUIDANCE 双句、SUBAGENT_BACKGROUND_TASK_NOTICE 全文导出、isAgentTaskTerminal 导出、outputLimitReason（MiB 取整文案逐字）、coerceTimeoutSettlement（timedOut 且 killed 转 timed_out）、isTaskOrigin（background_task/task 双 kind 加三 string 字段门）、notificationKey（\0 三段拼接）、taskOriginFromMessage、generateTaskId（randomBytes(8) 逐字节取模 alphabet）、normalizeReason（trim 空转 undefined）、isSerializedUserCancellation、createForegroundRelease（promise/resolve 闭包）、isCompactionSplice（deleteCount>0 且任一 compaction_summary origin）、shouldListTask（非终态恒列、activeOnly 排除终态、detached!==false 保留终态）、newerRestoredTask（终态优先、双 endedAt 取新、单 endedAt 优先、双 null 取 loaded）、previousSessionTaskLine（agent 的 subagent resume 行与 process→bash 标签行双形）、isPreviousSessionTermination（lost 恒真、killed+已压制+SESSION_CLOSED_REASON 三合取）、inlinesQuestionAnswer/renderAnswerBlock/questionOutcome（JSON 解析 answers 对象门、answered/dismissed 双判）/questionNotificationText/renderOutputFileBlock/renderOutputPreviewBlock/notificationChildren/buildAgentTaskNotificationBody（timed_out/killed-user/stopReason 三 baseLine、Wall time 前缀、agent 非 completed 的 recovery 五段）/buildAgentTaskNotification（三参版：question 标题优先、agent_id 仅 agent、severity 双值）。
- `task/taskService.ts` state 键五枚（guard 定义，名/默认值逐字）：taskNotificationDeliveryKey（'task.notificationDelivery'，replayable 数组，ContextAppendMessage 的 taskOrigin 去重 push 与 TaskWaitDelivered 的 keys 去重 push 双 handler）、taskGhostsKey（'task.ghosts'，Map）、taskScheduledNotificationKeysKey（'task.scheduledNotificationKeys'，Set）、taskDeliveredNotificationKeysKey（'task.deliveredNotificationKeys'，Set）、taskActiveTaskReminderPendingKey（'task.activeTaskReminderPending'，boolean false）。
- `task/taskService.ts` AgentTaskService 全量：构造（23 序参数、双 Emitter 以 _register 注册并暴露 onDidAppendOutput/onDidChangeTask 事件、六 contributeState、fallbackRoot 仅 main、persistence 以 sessionDir/agents/<agentId> 与 scopeContext.scope() 构造、spillTarget 闭包复用 environmentTempTarget、undoParticipants 注册 {id:'task.notificationDelivery', reconcileAfterUndo}、loop.beforeStart('taskHistory')、dispatcher.afterRestore('task.history')（先种子 deliveredNotificationKeys 再 restoreAfterReplay 与 flushRestoredTaskNotifications）、eventBus ContextSpliced 订阅（compaction splice 置 activeTaskReminderPending=true 并逐 message 以 isTaskOrigin 标记已投递）、reminder 双注册（background_task_status 与非 main 时的 subagent_background_task 三门：lastInjectedAt null、WAIT_FOR flag、tools.resolve('WaitFor') 存在、policy.isToolActive('WaitFor')））、ghosts/scheduledNotificationKeys/deliveredNotificationKeys/activeTaskReminderPending 四 getter 与后者 setter、nowMs（clock.now().getTime()）、restoreAfterReplay 四步（restoreGhostsFromWire、restoreTaskHistoryFromWireJournal（journal 的 started/terminated 双型与 agentId 门、ghost 非 running 跳过）、loadFromDisk({replace:false})、reconcile）、activeBackgroundTaskReminder（pending 门后清零、list(true) 空返 undefined、guidance 与 formatTaskList 双换行拼合）、registerTask（detached 缺省 true、timeoutMs 的 options??task 双源、entryOptions 的 signal 仅 foreground 保留、assertCanRegister、entry 全字段初始、armManagerTimeout、lifecyclePromise 的 then(start).catch（timedOut→timed_out/aborted→killed/余者 failed 且 stopReason 仅 failed 时取 errorMessage）与 settle 的 coerceTimeoutSettlement 包裹、installForegroundSignal、detached 时 persistLive+recordTaskStarted、fireChange、返 taskId）、track（handle 双订阅 onDidOutput/onDidChangeState（终态映射 timedOut 优先其余 cancelled→killed/failed/completed）、handleSubscription 双 dispose、lifecyclePromise=handle.result 双吞、返 {taskId, onDidDetach}）、refresh（终态与缺失双跳）、fireChange、getTask（entry 优先 ghost 兜底）、list（activeOnly 与 limit 双门、ghost 仅非 activeOnly 追加）、reconcileNotificationDeliveryAfterUndo（dropped 请求清理与无 pending 的 scheduled 清理）、persistOutput、loadFromDisk（replace!==false 清 ghosts、tasks.has 跳过、existing 以 newerRestoredTask 合并）、reconcile（markLoadedTasksLost 后 wire 恢复入 pendingRestoredNotifications 余者 recordTaskTerminated、appendPreviousSessionTasksReminder、restoreAgentTaskNotifications 串行队列、返 lostTasks）、flushRestoredTaskNotifications（detached===false 与 suppressed 双跳、lost origin 的 hasDeliveredTaskOrigin 门、context.append 与 markDeliveredNotification）、getOutputSnapshot（未知任务空快照、outputWriteQueue await、persisted 命中时 fullOutputAvailable 由 persistenceError 缺席决定、内存回退的 previewBytes 三 min 与 alignToCharacterStart 切片）、readOutputTail（persistence 优先、回退 snapshot.preview 的 TextEncoder）、readOutput（tail 缺省 MAX_SAFE_INTEGER）、suppressTerminalNotification（entry 置位并 persistLive、ghost 存在直返）、markTasksDeliveredViaWait（空直返、逐任务 drop pending 与 markDelivered、TaskWaitDelivered 一次派发汇总 keys）、detach/detachEntry（终态与 detachable===false 与 foregroundRelease 缺失三直返、cleanup 与 applyDetachTimeout、onDetach 三级回退 try/catch、startOutputPersist、persistLive、recordTaskStarted、fireChange、resolve 的 detached/timeout_detached 双值）、applyDetachTimeout（options 浅拷替换、旧 timer 清理、>0 重 arm）、armManagerTimeout（setClampedTimeout、canAutoBackgroundOnTimeout 为真走 detachEntry(true) 否则 terminateWithGrace timed_out）、canAutoBackgroundOnTimeout 双合取、stop（normalizeReason 后 killed）、stopByUser（userCancellationReason 的 message 与 reason 对象双传）、terminateWithGrace（终态直返、timeoutHandle 清理、timed_out 置 timedOut、handle.cancel 与 abortController.abort 双路、grace 竞速（lifecycle 双吞 then 与 setTimeout graceMs，killGracePeriodMs 配置优先 SIGTERM_GRACE_MS）、双终态复查点、forceStop 兜底、settleTask 收尾、persistWriteQueue await）、stopAll（Promise.all 全任务 stop 后过滤 undefined）、suppressAllTerminalNotifications（exitSuppressionArmed 置位并逐 pending drop）、stopAllOnExit（keepAliveOnExit 为真返 []）、dispose（非 keepAlive 时逐非终态 entry 清 timer/cancel/abort('Session closed')/forceStopOnDispose 后 super.dispose()）、forceStopOnDispose（void+catch 吞）、keepAliveOnExit（配置===true）、lifecycleActive（sessionEventBus.isAgentActive(scopeContext.agentContext)）、marksTerminalNotificationSuppressed（exitSuppressionArmed 且非 keepAlive 且已 detach 三合取）、wait（entry 缺失返 ghost、终态 await persistWriteQueue 后返 info、timeoutMs<=0 直返、waiters 入队与 clamped 超时竞速、abortable(signal) 包裹、finally 清 timeout 与 waiter 出队、终态补 await persistWriteQueue）、waitForForegroundRelease（终态 'terminal'、已 detach 'detached'、foregroundRelease 缺失 'detached'、releasePromise 与 lifecycle 'terminal' 竞速）、drainWrites（非终态 outputWriteQueue 全等）、assertCanRegister（maxRunningTasks 缺省直返、非 detached 直返、超限抛 Error2 TASK_LIMIT_EXCEEDED 双 detail 计数）、activeTaskCount（非终态且 startsDetached）、startsDetached、isDetached（foregroundRelease===undefined）、markLoadedTasksLost（终态跳过、wire 恢复者 endedAt??null 不落盘、余者 endedAt??nowMs 并 writeTask）、persistLive（persistWriteQueue 串行 catch 吞）、appendOutput（字节计数、onDidAppendOutput 偏移量为累加前值、appendRetainedOutput 与 publishTaskOutput、process 的 16MiB 上限一次触发 stop(outputLimitReason())、outputLimitTripped 后短路、未启动持久化时 pendingOutput 累积超 1MiB 触发 startOutputPersist）、publishTaskOutput（空 chunk 与未 detach 双跳、TaskOutput 派发）、appendTaskOutput（outputWriteQueue 串行、catch 置 persistenceError 首错并 log.error）、startOutputPersist（置位、pending join 一次 append、清 pending）、appendRetainedOutput（>=1MiB 单 chunk 切尾、余者 shift 淘汰至界内）、trimTerminalRetainedOutput（persistenceError 或界内直返、64KiB 对齐切尾）、recordSettledTask（settledOrder 入队、maxSettledTasks 配置或 200 上限逐最老 evict）、evictSettledTask（终态门后移入 ghosts）、settleTask（终态返 false、status/endedAt 置位后 fireChange、stopReason 的 settlement??killed 保留双路、foregroundSignalCleanup 与 handleSubscription 双清理、timeoutHandle 清理、marksTerminalNotificationSuppressed 双时点检查（置位后立即与 persist 后补查）、outputPersistStarted 时 persistLive+outputWriteQueue+trim 否则清 pending、persistenceError 的 warnOutputPersistenceFailed、fireTerminalEffects、recordSettledTask、foregroundRelease.resolve('terminal')、resolveWaiters、返 true）、warnOutputPersistenceFailed（WarningIssued 派发 try/catch 双路日志）、fireTerminalEffects（terminalFired 与是否 detached 双门、notifyAgentTask 的 catch 记 log、recordTaskTerminated 携 retainedOutputTail）、retainedOutputTail（4KiB 尾（无对齐））、recordTaskStarted（lifecycleActive 时 TaskStarted 派发、遥测 process→bash 映射）、recordTaskTerminated（inActive 时 TaskTerminated 派发、inactive 时 warn、遥测 duration_ms 三值）、notifyAgentTask（lifecycle 双检加 suppressed 检的 warn 与三文案、buildContext 后 delivered 门、loop.notify 形状 {message:{role:user,content,toolCalls:[],origin}, turnScoped:false, onConsume（删 pending 并 fireNotificationHook）, onDrop（clearPendingNotification）}、pendingNotificationRequests 登记）、restoreAgentTaskNotifications（notificationRestoreQueue 串行 catch 吞）、restoreAgentTaskNotificationsNow（terminal 且非 lost 逐条 restore）、appendPreviousSessionTasksReminder（resumeReminded 跳过、isPreviousSessionTermination 门、hasPreviousSessionReminder 或 lost 已投递者仅持久化 marker、余者收集、reminder.notify 三段文案与 variant、逐条 firePreviousSessionLostTaskNotificationHook 与 marker）、hasPreviousSessionReminder（injection variant 门加行前缀匹配）、hasDeliveredTaskOrigin（delivery state 数组、deliveredNotificationKeys、context 扫描三源或）、persistPreviousSessionReminderMarker（ghost 置 resumeReminded 并 writeTask catch 记 log）、firePreviousSessionLostTaskNotificationHook（lost 且非 detached false 且未 suppressed 且未 scheduled/已投递/已在 context 三门后 fireNotificationHook）、restoreAgentTaskNotification（context.append）、buildAgentTaskNotificationContext（detached false 与 suppressed 双门、buildingNotificationKeys 防重、scheduled 时 debug 返 undefined、delivered 双门、notificationOutputSnapshot 失败 catch 后用空快照继续、三重 delivered 复查后 scheduledNotificationKeys.add、renderNotificationXml 内容组装、finally 删 building）、notificationOutputSnapshot（question 走 16000 内联、余者先 0 预览判 fullOutputAvailable 否则 3000 回退预览）、fireNotificationHook（inactive warn、TaskNotified 七字段派发）、isTerminalNotificationSuppressed（exitSuppressionArmed 或 entry 或 ghost 三源）、markDeliveredNotification（scheduled 与 pending 删、delivered 加）、clearPendingNotification（请求同一性门、未投递时删 scheduled）、hasDeliveredNotification（context 扫描 isTaskOrigin 与 key 等值）、resolveWaiters（splice(0) 全唤醒）、installForegroundSignal（signal 缺失直返、abortFromSignal 的 detached 门与 userCancellationReason、已 aborted 立即触发、once 监听加 cleanup 赋值）、toInfo（base 十一字段、detached 时 outputPath 由 persistence.taskOutputFile 给出、toInfoFn 优先否则 task.toInfo）、注册（registerScopedService 'task' 与 23 序注入记录经 token 存在性 guard 逐个调用）。

验证：新增冒烟 `.tmp/smoke_app84.mjs`（已入回收站），双侧对拍 **46/46 PASS**（exit 0）。覆盖：formatTaskList 空/一、isAgentTaskTerminal、SUBAGENT 文案与五键、WAIT_FOR_FLAG_ID、registerTask 的 detached 投影与 Started/遥测、appendOutput 的偏移与持久化回读与 5 字节 snapshot 切片、settle completed 的 waiters 唤醒与 terminal 单次（二次 settle 返 false）与 loop.notify 形状与 Wall time 3.000 与 onConsume→TaskNotified、foreground detach 的 release 'detached' 与 onDetach 与 Started 补记、外部 signal abort 的 killed 与 userCancellationReason 文案、manager timeout 的 timed_out 与 autoBackground 的 'timeout_detached'、stop 的 grace 超时 forceStop 与 reason trim、stopByUser、maxRunningTasks 上限抛错（code 与双 details）、suppressTerminalNotification 的零通知、dispose 的 keepAlive 双路（Session closed 信号 reason 实测）、stopAllOnExit keepAlive、track 的 handle 输出/状态双路与 foreground release 'terminal'、reconcile 的 lost 标记与 previous-session reminder 文案与 variant 与二次幂等、ContextSpliced 的 compaction pending 置位与 guidance 发射与耗尽、构造三注册（afterRestore 'task.history'、beforeStart 'taskHistory'、undo participant id）。冒烟中 3 处失败经核为 fixture 错误（WAIT_FOR_FLAG_ID 非 taskService 模块导出须按 RS 侧比对、foreground 任务 start 立即解析致 release 竞速先达 'terminal'——须用 never  settling 的任务、其余同体双侧一致），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批；注：本批本地工作副本 index.cjs 行数 151019 与上批报数 150948 有 71 行差，系他处未提交改动混入工作树，终验以当前文件实测为准，台账记明），cargo test 基线不变（177）。


## 第八十五批：agent/contextMemory 全量（15 文件 2135 行 + human/agent compaction 两文件 173 行）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-85 wrappers` a–c 段）：

- `human/agent/compactionText.ts` 全量：extractText 的数组形态在本批以内部函数 acv285ExtractTextArray 实现并另行导出为 extractTextArray——RS 命名空间中 module.exports.extractText 已被既有批次的 core message 对象形态占用（签名 (message, sep)），两形态不可同名共存，数组形态改名导出并台账声明（compactionSelection 内部调用已切换）；truncateTextToTokens（ascii 每 4 字符计 1、非 ascii 每字符计 1 的逐字累加截断）、truncateTextToTokensFromEnd（逆序累加且代理对整体跳过）。
- `human/agent/compactionSelection.ts` 全量：COMPACT_USER_MESSAGE_MAX_TOKENS=20000、COMPACT_USER_MESSAGE_HEAD_TOKENS=2000、buildCompactionElisionText/buildCompactionContinuationText（经 wrapSystemReminder）、replaceMessageText（保留 hook 与 skill activation 两类 part、toolCalls 清空）、truncateUserMessage、selectCompactionUserMessages（总量未超直返 tail 全量、headBudget/tailBudget 双预算、tail 逆序填充加边界截断的 droppedPrefix 回填 headCandidates、head 正序截断、omittedTokens=max(0,total-kept)）。
- `contextMemory/compactionHandoff.ts` 全量：COMPACTION_SUMMARY_PREFIX 经 python 生成脚本从 compaction-summary-prefix.md 原文 trimEnd 后 JSON 嵌入（1091 字符，冒烟与 TS 导入值逐字比对通过）、COMPACTION_ELISION/CONTINUATION 双变体、defaultTokenEstimate 三绑定、buildContextCompactionShape（legacyTail 双路：legacy 直接 slice 拼接且 keptUserMessageCount=0、当前路的 compactable 收集与 selection、elision 按需插入 keptMessages 中段、inFlightTurn 的 rearmOnCompaction 过滤、appendedInjections 的 slice 后 injection 且排除 inFlight 同对象、tokensAfter 四项求和（overhead+summaryOutputTokens 或 estimate.text+messages 估算））、buildCompactionSummaryText（空 suffix 的 no summary 兜底）、createCompactionSummary/Elision/ContinuationMessage 三构造、collectCompactableUserMessages、isCompactionSummaryMessage（guard 定义，谓词一行）、isRealUserInput、compactionUserMessageDisposition（user 与 skill/plugin 的 user-slash 直通、其余九 kind 与默认均 drop）、selectRecentUserMessages（逆序填充加截断收尾加 reverse）。
- `contextMemory/conversationTime.ts`：markInTurnOrigin/isUndoAnchorOrigin/isUndoAnchor/isPromptOwnedInjection/isValidUndoCount/latestUserPromptText 此前批次已定义同体，本批补 registerUndoableProtocol 的四事件注册调用（try/catch 守卫重复注册）。
- `contextMemory/contextEvents.ts`：ContextAppendMessage/ContextAppendLoopEvent/ContextApplyCompaction/ContextClear/ContextUndo/ContextSpliced 六事件类此前批次已定义同体（type/durable/observable/schema 与 dehydrate 函数均已在 RS），本批无新定义（台账声明沿用）。
- `contextMemory/loopEventFold.ts` 全量：TOOL_INTERRUPTED_ON_RESUME_OUTPUT 常量、createLoopEventFoldWithState 全状态机（openStepUuid 的 undefined/null/值三态与 acceptsOpenStep、无 step 时 content.part/tool.call 静默忽略、step.begin 先 settleOpen、step.end 的 interrupted/error 豁免、content.part 的 timing 条件组装与 openVacuous 与运算、tool.call 的 placeToolCall 排序插入、tool.result 的 heldResults 与 releaseResultsInOrder 顺序释放、无序模式（openCallIndexes===undefined）直推、closePending 的 held 优先与 deferred 已有 tool 记录去重与 interrupted 兜底、settleOpen 的 vacuous 且无 toolCalls 时 drop 否则 seal、appendMessage 的 pending/held 双非空时 deferred、flushDeferred 三门、reset 的三字段复位（不触 heldResults/openCallIndexes——与 TS 同体照抄））、createLoopEventFold 入口、BoundFold 的 WeakMap 缓存（boundOf 的 sink.current()!==key 时以 recoverFoldState 重建）、keyOf 的 isDraft/original 解包、createFoldSink（mutable 与 frozen 双轨：updateOpen 的就地赋值与 slice+freeze、setMutable 时 frozen 转可变拷贝、openAssistant 的 partial:true 初始消息、appendOpenContent 的 contentTimings 稀疏数组组装、insertOpenToolCall 的 toolCallDisplays 条件合并、drop/seal/push 双轨）、findOpenAssistantIndex（逆序找 partial）、recoverFoldState（openHasToolCalls/openVacuous/pendingToolCalls 三恢复）、interruptedToolMessage、stepEndSealMeta（usage 与双 timing 的 hasTiming 门）、foldAppendMessage/foldLoopEvent/foldSettle/resetFold 四入口（immer 经 require('immer') 同源）。
- `contextMemory/contextOps.ts` 全量（contextMemoryKey 本体此前仅 replayable 切片在 RS，本批经既有 key 的 .on/.undoable 链式后注册补齐折叠）：STATE_DERIVED_REMINDER_VARIANTS 双变体集、dropSupersededReminders（非 injection 或 variant 不在集直返、immer draft 解包后按 variant 过滤同类 injection）、popSwarmModeReminder/popHelloWorldModeReminder（尾元素 variant 门后 resetFold 切片）、readContextCompactionShapeInput（keptUserMessageCount 先读作 legacyTail 缺省判定、各可选字段的 readOptional 三助手）、readContextCompactedCount（compactedCount??count 双路、缺失抛 STORAGE_DECODE_FAILED 带三 details）、readContextCompactionSummary（contextSummary??summary 字符串??消息对象三路、缺失抛错带三 details）、readContextCompactionRawSummary（消息对象转 textOf）、readLegacySummaryMessage、applyContextCompactionRecord、contextMemoryKey 的 undoable.onUndo（空直返、computeUndoCut 全量判定后 resetFold 切片）与四 .on 折叠 handler（AppendMessage 经 dropSupersededReminders、AppendLoopEvent、Clear 的空数组 undefined 守卫、ApplyCompaction 经 shape 构建后 resetFold）。undo-cut 四函数（computeUndoCut/isFullyUndoable/precheckUndo/formatUndoUnavailableMessage）此前第80批已同体定义，本批沿用不重复。
- `contextMemory/contextMemoryService.ts` 全量：AgentContextMemoryService（history()=get()、revision 字段、构造 contributeState 加 onDidChange 订阅（restoring 阶段每变更加 revision）、tokenEstimateFns 三委托 getter、prefixRevision、append（空直返、逐条 dispatch 后 publishSplice）、appendLoopEvent、publishTrailingRemoval（cutIndex<0、长度与逐元素 identity 双门后 dispatchCutEvents 与 splice 发布、返 boolean）、clear（空直返、dispatchApplied 后 rebase measured:true 与 splice）、applyCompaction（buildContextCompactionShape 后 ContextApplyCompaction 事件十四字段派发、followUp 的 rebase measured:false 与 splice 带 tokens、返 {...publicResult, messages}）、publishSplice（deleteCount>0 时 revision++）、dispatch 的 catch 转 reportDispatchFailure、dispatchApplied 的同步已应用直走 followUp 与异步 then 双路、reportDispatchFailure 的 warn 文案与 {event,error} 原样、dispatchCutEvents 的 recordTruncation）、模块 'contextMemory' 注册与 5 序注入记录（经 token 存在性 guard）。
- `contextMemory/conversationUndoParticipants.ts` 全量：IAgentConversationUndoParticipantRegistry 令牌（guard 定义 'agentConversationUndoParticipantRegistry'，TS 原类未导出故 RS 额外导出类本体并台账声明）、注册表 register（同 id 抛 BugIndicatingError 逐字、toDisposable 的同一性门删除）、list 浅拷贝、模块 'conversationUndoParticipants' 注册。
- `contextMemory/contextTranscript.ts` 全量：createContextTranscriptReducer（transcript 条目数组、foldedLength 与 clearFloor 双计数、openEntry 追踪、push 双计数、sink 六方法的 transcript 直写（含 dropOpenAssistant 的 indexOf 定位与 foldedLength 回退、seal 的 usage/llmTiming 赋值）、applyUndo（injection 跳过、compaction_summary 止步、isUndoAnchor 计数与 prompt-owned injection 连带删除、clearFloor 下界、resetOpenState）、add 的五 record 型分派（append_message/append_loop_event 直转 fold、apply_compaction 的 keptUserMessageCount 有无决定 settle 或 reset 并 recoverFoldedLength、undo、clear 置 floor）、result 三投影、toMutableEntry（可选字段条件展开加 usage/llmTiming 直带）、recoverFoldedLength（kept 直算式、compactedCount 尾保留式、selectRecentUserMessages 回退式三路）、readCompactionSummaryText 三路、isContextMessageLike（非数组对象门）、textOfParts、readNumber）、reduceContextTranscript 入口。
- `contextMemory/messageId.ts` 全量：newMessageId 经 require('ulid').ulid() 拼 msg_ 前缀。
- `contextMemory/openToolExchange.ts`：closeTrailingOpenToolExchange 与 INHERITED_IN_FLIGHT_TOOL_OUTPUT 此前批次已定义同体（探针确认 function/string），本批沿用无新定义（台账声明）。
- `contextMemory/types.ts`、`vacuousContent.ts`、`toolResultRender.ts`、`hookParts.ts`：纯类型与此前已定义运行时（isVacuousContentPart、renderToolResultForModel、hook 常量与工厂）本批沿用无新定义。

验证：新增冒烟 `.tmp/smoke_app85.mjs`（已入回收站），双侧对拍 **58/58 PASS**（exit 0）。覆盖：前缀逐字相等、truncation 三路（ascii/中文/代理对）、selectCompactionUserMessages 的 elided 双路与 replace、disposition 八判、legacy 与当前双 shape（inFlight rearm 过滤、appendedInjections 计数）、selectRecent 截断、createLoopEventFold 的 callIndex 乱序入序与 tool 结果顺序释放（tc-a 先于 tc-b）与 Bash 时长保留与 deferred 序、vacuous drop 与 interrupted 收尾、foldAppendMessage/foldLoopEvent 的 frozen 不可变与 seal usage、resetFold、pop 双模式 reminder、readContext 双抛错 details、legacy shape input 解析、applyContextCompactionRecord、contextMemoryKey.meta.folds 注册探针、AgentContextMemoryService 的 append/appendLoopEvent/applyCompaction（rebase measured 双值与 revision 递增）/publishTrailingRemoval 双路/clear 双测、undo registry 的重复抛错与 dispose（TS 侧类未导出仅验令牌、RS 侧验行为并台账声明）、reduceContextTranscript 的 undo/compaction-kept/clear-floor 三路与 foldedLength 三式、newMessageId 格式。冒烟中 4 处失败经核为 fixture 错误（legacy shape 的 compactedCount 切片长度手误、extractText 命名空间冲突须改名数组形态导出——此条为段实现选源问题已修正并台账声明、callIndex 首调用位置为 0 非 1 且 Read 不在 wall-time 白名单、fake dispatcher 的 fold 函数须取 loopEventFold/contextOps 模块而非 service 模块、undo registry 的 TS 类未导出），修正复跑全过。

无新 Rust 代码（纯 JS 复刻批；注：compaction-summary-prefix.md 经 python 生成嵌入时 trimEnd 用 rstrip 近似，冒烟逐字比对已确认相等），cargo test 基线不变（177）。


## 第八十六批：agent/fullCompaction 全量（11 文件 2419 行 + 两 md 模板）

范围（逐文件对应，`rust/port-conversation/index.cjs` 尾部 `part-86 wrappers` a–d 段）：

- `fullCompaction/errors.ts`：FullCompactionErrors 错误域此前已在 RS（guard 沿用，COMPACTION_FAILED/UNABLE 双码）。
- `fullCompaction/compactionInstruction.ts` 全量：renderCompactionInstruction（customInstruction trim 后非空才拼 Optional user instruction 块、renderPrompt 后 trimEnd）；compaction-instruction.md 原文（2639 字符）经生成脚本 JSON 嵌入占位符。
- `fullCompaction/contextRecovery.ts` 全量：CONTEXT_RECOVERY_HEADING、renderContextRecoveryPointer（window 标签双形：summarized 尾加 ← 标注、末行 next window 的 apply_compaction 说明、window_lines 双空格缩进、renderPrompt 后 trimEnd）；context-recovery-footer.md 原文（1003 字符）同法嵌入。
- `fullCompaction/compactionOps.ts`：FullCompactionBegin/Cancel/Complete 三 durable 事件、CompactionStarted/Blocked/Cancelled/Completed 四 observable 事件、fullCompactionKey（phase idle/running 双 .on 发射 CompactionStarted）与 fullCompactionWireRangesKey（ContextApplyCompaction 的 wireLines 追加与 ContextClear 清空）此前批次已定义同体（探针确认 folds 三键齐备），本批无新定义（台账声明沿用）。
- `fullCompaction/strategy.ts` 全量：DEFAULT_COMPACTION_CONFIG 九字段（trigger/block 双 0.85、reserved 50000、maxPerTurn Infinity、maxOverflow 3、maxRecent 4/Infinity/0.2、minReduction 0.05）、DefaultCompactionStrategy（shouldCompact/shouldBlock 的 maxSize<=0 直返与 reserved 上下文判定、computeCompactCount 的 manual 逆序首个可切点与 auto 的 recent 三限收集（bestN 更新序与 reachesMax 短路）、reduceCompactOnOverflow 的 minReducedSize 达标即返、fitCompactCountToWindow 的窗口适配回退、checkAfterStep/maxPerTurn/maxOverflow 三 getter）、RuntimeCompactionStrategy（delegate 与 windowDelegate 双构造、config 的 triggerRatio 与 blockRatio 取大与 reserved 覆盖、checkAfterStep 与两上限 getter）、canSplitAfter 与 prefixEndsWithOpenToolExchange 两_file 助手（user 拒切、assistant 带 toolCalls 拒切、次条 tool 拒切、tool 结果计数未追平 assistant 调用数拒切）。
- `fullCompaction/compactionUtils.ts` 全量：COMPACTION_OVERFLOW_SHRINK_RATIOS 三值与 SOFT/REBUILD 双比与 BUDGET_CAP 25000、resolveCompactionSummaryBudget（非有限/非正直返、softLine 与 rebuild 与 cap 三 min、512 地板）、boundCompactionSummary（未超直返、elision marker 本身超预算时走 prefix 二分、余者 head/tail 二分保留最优）、sliceSummaryHeadTail（keepChars<=0 返 marker.trim()、head ceil 与 tail floor 的 trimEnd/trimStart、tail 空时 marker.trimEnd 尾随）、sliceSummaryPrefixWithinBudget 二分、assistantUsageTotal（非 assistant 与 usage 缺失直返、grandTotal 的 finite 与 >0 双门）、buildHistoryTokenProfile（无锚点直返 base 函数、锚点 tokens 逆序单调钳制、spanEstimate 与 measuredDelta 的 distributeExcessTokens 按权重 floor 分配加尾差归末位、byMessage 映射与未命中回退）、CompactionTruncatedError 类、findAPIStatusError（cause 链 seen 防环）、collectSummary（truncated 抛错、hasThinking 双源判定、text part 拼接 trim 后空抛 APIEmptyResponseError、summaryOutputTokens 仅无 thinking 且 usage 非空时保留）、historySafeToCompact（长度、前缀 sameCompactedMessage 四 JSON 等值、尾部仅 real user 或 injection）、sameCompactedMessage、shrinkCompactionHistoryAfterOverflow（attempt 索引钳位取比、tokenBudget=floor(total×ratio)）、takeRecentMessagesWithinTokenBudget（逆序累加至超预算停、start===0 时强制 1 保非空）、dropLeadingToolResults、SNIPPED_TOOL_RESULT_MARKER 与三默认常量、snipLargeToolResults（首个 text part 定位、已 snip 与短文本与行数不足三跳过、head/tail/omitted 拼装、changed 惰性拷贝）、stripSummaryScaffoldText（unwrap reminder 双端、prefix 剥离、## 标题的 system-appended 集合判定含 TODO List 带括号前缀、cleaned 空返 raw 否则加 [Previous compaction summary] 前缀）、stripPriorCompactionScaffolding（仅 compaction_summary 消息逐 part 处理、未变直返原数组拷贝语义）、renderActiveSkillsRecoverySection（slashKept 与 latestByName 双 Map 的 user-slash 直通与 auto 覆盖序、fresh 取末 6、priorActiveSkillLines 的逆序恢复填补至 6、节文案三行拼合）、renderRecentWorkingSetSection（toolErroredByCallId 预扫、逆序 assistant 的 Read/Edit/Write 调用、parseWorkingToolArguments 的 path trim 与 line_offset/n_lines 双形 range、已见 path 的 modified 累积、10 文件上限、details 三段拼合）、四节标题常量与 MAX 双上限与 WORKING/WRITE 双工具集与 SYSTEM_APPENDED 集合。
- `fullCompaction/compactionGeneration.ts` 全量：COMPLETION_BUDGET_ESTIMATE_MARGIN_RATIO=0.02、COMPACTION_SNIP_CONTEXT_TRIGGER_RATIO=0.78、MAX_COMPACTION_OVERFLOW_SHRINK_ATTEMPTS=3、shouldSnipCompactionHistory（effective<=0 与 overflowShrink>0 双真、usedContextTokens 缺失假、窗口余量不足假真、0.78 比真）、generateCompactionSummary（stripPrior 起始、raw 与 snip 双路 messages 组装与 identity 比对选 estimatedTokens、completionMargin=ceil(effective×0.02)、outputSqueezedByWindow 判定、runOperationRequest 的 profile/tools 与 attributes（kind/droppedCount/cacheProbePending 首轮标记）、成功后 cacheProbePending=false 并 collectSummary、catch 的 overflow 与 truncated 双路（observeContextOverflow、shrink 后 retryCount 复位、droppedCount 累加、三重放弃条件：shrink 超限/达 maxAttempts/源长<=1）、非溢出的 isRetryableGenerateError 门（llm-adapter contract/errors 经懒 require，失败回退恒 false）与 sleepForRetry(retryBackoffDelay) 与 retryCount++、attempt 缺失抛 APIEmptyResponseError）。
- `fullCompaction/compactionApply.ts` 全量：applyCompactionRound（historySafe 双查加 fingerprint 比对的 cancel 双门、boundCompactionSummary、postProcessSummary 的 todo 非空追加 renderTodoList、captureWireLines（flush 失败 warn 后返 undefined、previous 末 range 与 lastContextClearLine 取大加 1、end<start 返 undefined）、signal.throwIfAborted、extraSections 三节过滤拼接、contextSummary 的 summaryText 与 extraFooter 双路、applyCompaction 的 droppedCount 0 转 undefined 与 summaryOutputTokens 的 extraFooter 估算追加、associativeMemory.writeNote 的 catch warn、返 summary/compactedCount/tokensBefore/tokensAfter/droppedCount/messages 五字段）、nonHistoryStateFingerprint（todos 与 active tasks 的 JSON）、postProcessSummary、renderRecoveryFooter（wireLines 与 journalPath 双门、windows 拼合）。
- `fullCompaction/fullCompactionService.ts` 全量：MAX_COMPACTION_RETRY_ATTEMPTS=5、DEFAULT_COMPACTION_MAX_COMPLETION_TOKENS=128K、OVERFLOW_CONTEXT_SAFETY_RATIO=0.85、OVERFLOW_STATUS_RECOVERY_RATIO=0.5、五枚新 state 键（compactionCountInTurn、observedMaxContextTokensByModel、lastCompactedTokenCount、consecutiveOverflowCompactions、activeTurnId）、AgentFullCompactionService 全方法——构造（hooks.onWillCompact 的 OrderedHookSlot、onDidFinishCompaction Emitter、七 contributeState、strategy 以 resolveModelContextWithEffectiveMax 与 tokenCounting.estimateMessage 构造、afterRestore('full-compaction')、TurnStarted/TurnEnded 双订阅、loop hooks 双注册（beforeStep 与 afterStep 均 next 透传）、registerLoopErrorHandler 的 match/handle）、五 getter/setter 组与 compacting getter、cancel（telemetry cancel 与 abort 双路）、getEffectiveMaxContextTokens（max_input??max_context、observed 的 alias 门与 configured<=0 取 observed 与 min 双路）、resolveModelContextWithEffectiveMax（双尺寸覆写）、currentRequestTokens/historyRequestTokens（estimated 与 usageAnchored 取大）、usageAnchoredRequestTokens（逆序首个 assistantUsageTotal 加其后 estimateMessages）、requestTokens（systemPrompt 与非 deferred tools 与 toLlmMessage 映射后 requestSize）、defaultTools（baseline 非空优先否则 toolSelect）、shouldRecoverFromContextOverflow（coded CONTEXT_OVERFLOW 直真、payload kind context_overflow 直真、llm error message 经 errorFromLlmMessage 归一（懒 require）、APIContextOverflowError 命中直真、413 且 estimated>=effective×0.5）、observeContextOverflow（finite 与正门、alias 门、observed=floor(×0.85) 下限 1、已不低于 current 时跳过）、begin（_compacting 在跑返 false、manual 的 runGate.begin 先行、reserveCompactionSlot 失败返 false、validateCompactionStart 抛错、manual 的 quiescence 缺失抛 COMPACTION_UNABLE、FullCompactionBegin 派发、createActiveCompaction 后挂 abort 监听至 cancelActive、worker 的 then(resolve,reject) 双绑与 promise.catch 吞、返 true、catch 释放 quiescence 后重抛）、reserveCompactionSlot（manual 复位 0、auto 自增后与上限比对）、validateCompactionStart（空历史抛错、manual 且非 idle 抛错、返 historyRequestTokens）、createActiveCompaction（双闭包 resolve/reject 与 requestId getter 的 trace 透传）、dispose（在跑且未 abort 时 abort 后 super.dispose）、cancelActive（同一性门、FullCompactionCancel 派发、_compacting 置空、abort 补发、CompactionCancelled 派发）、discardForChangedHistory（historyChanged 置位加 cancelActive 后返 cancelled reason）、markCompleted（同一性门后 Complete 派发、wire.flush、置空）、normalizeAfterReplay（phase running 时 Cancel 派发）、dispatch（catch 转 warn）、resetForTurn（三计数复位）、recoverFromContextOverflow（recordOverflowRecovery、beginAutoCompaction、block、retryFailedDriver）、recordOverflowRecovery（observe 加计数自增、超 maxAttempts 抛 CONTEXT_OVERFLOW 带 cause）、retryFailedDriver（signal aborted 返 false 否则 retry 返真）、beforeStep（activeTurnId 置位、hasModel 门、checkAutoCompaction、block）、afterStep（consecutiveOverflowCompactions 复位、hasModel 门、checkAfterStep 为真才 checkAutoCompaction(false)）、checkAutoCompaction（在跑返真、hasModel 门、lastCompactedTokenCount 节流门、strategy.shouldCompact 门）、beginAutoCompaction（在跑返真、countInTurn 达 maxPerTurn 时 throwOnLimit 双路：抛 CONTEXT_OVERFLOW 带 details 或返 false）、block（waitForActiveCompaction 后 discarded 且可再 begin 时二次 wait）、waitForActiveCompaction（blockedByTurn 置位、propagateBlockingAbort、CompactionBlocked 派发、await 成功返 false、catch 的 wasBlockingWaitAborted 返 false、historyChanged 返真、余者重抛）、propagateBlockingAbort（once abort 转发至 active.abortController）、wasBlockingWaitAborted 双合取、compactionWorker（round 成功后 _compacting 同一性复查、lastCompactedTokenCount=tokensAfter、markCompleted 复查、CompactionCompleted 的 result 剥 contextSummary、catch 的 abort 直 cancelActive 重抛与 blockedByTurn 的 cancelActive 重抛与余者 payload 的 FullCompactionCancel 加 AgentErrorEvent（懒 require mcpEvents 或回退同 type 的本地类）双派发、finally 的 _onDidFinishCompaction.fire 与 quiescence.dispose 双层 try/finally）、compactionRound（startedAt、flushReminders、capturedHistory 与 withoutTrailingEmptyLoadableSnapshot 双历史、applyDeps 组装、nonHistoryStateBefore 指纹、tokensBefore、signal.throwIfAborted、hooks.onWillCompact.run、resolveModelContext 的 thinkingEffort 与 maxContext 与 cap 双源、renderCompactionInstruction、buildHistoryTokenProfile（overhead=requestTokens([])）、generateCompactionSummary 的十三 deps（含 getThinkingLevel 经 loopService.resolveModelContext 的实时读取）、applyCompactionRound 的 cancel 回调双路（history 不安全走 discardForChangedHistory、余者 cancelActive 后抛 cancelled reason）、dispatcher.flush 与 replaceHistory(historyFromContextPreservingToolNotes,'compaction')、compaction_finished 遥测十三字段、catch 的 abort 直抛与 compaction_failed 遥测八字段、auth 双码直抛、余者包 COMPACTION_FAILED 带 cause）、inFlightTurnOf（loop 非 running 空返、逆序首个 real user 后 closeTrailingOpenToolExchange）、tokenCountWithPending（counted 与 usageAnchored 取大）、withoutTrailingEmptyLoadableSnapshot（末 real user 后 empty loadable snapshot 连续过滤、惰性 slice）、isEmptyLoadableSnapshot（injection variant 与 snapshot kind 与 tools 空三门）、isContextOverflowPayload、usageTelemetry（inputTotal 与三字段）、compactionCancelledReason（signal.reason 为 Error 直返否则新建 AbortError）、注册（registerScopedService 'fullCompaction' 与 16 序注入记录经 token 存在性 guard）。

验证：新增冒烟 `.tmp/smoke_app86.mjs`（已入回收站），双侧对拍 **60/60 PASS**（exit 0）。覆盖：两模板渲染逐字（instruction 的 Optional 块与 recovery 的三 window 标签）、strategy 的 DEFAULT 九字段与 should 双判与 counts 双路与 Runtime 委托、resolveCompactionSummaryBudget 五例、boundCompactionSummary 三路（内/标记/极小预算）、assistantUsageTotal 与 buildHistoryTokenProfile 的锚点钳制与 excess 分配（req=110 实测）、collectSummary 三路抛错与 thinking 抑制、historySafeToCompact 四路、shrink/takeRecent/dropLeading、snipLargeToolResults 的 marker 与行数、stripPriorCompactionScaffolding 的 TODO 节剔除、active skills 的 slash 排除与 args 行、working set 的 modified 与 failed 双行、shouldSnip 六矩阵、applyCompactionRound 的 happy（todo 追加、wireLines 起止、droppedCount 0 转 undefined、note 写入）与 fingerprint cancel、服务 manual 全链（begin→SUMMARY→completed 事件剥 contextSummary→replaceHistory→遥测→finish→quiescence 释放）、空历史与 running 双抛错、cancel 与 double-begin 抑制、overflow 双判与 observed 8500 钳制、loopErrorHandler 注册形状。冒烟中 7 处失败经核为 fixture 错误（manual computeCompactCount 在末 assistant 可切时返全长、human TokenUsage 字段名为 inputOther 非 inputTokens、snip 夹具字节数未达 1024 门槛、wireRanges 键须先 contributeState 再 set、todo 夹具字段名须为 title/parentId/kind、loopErrorHandler.match 入参为 context 对象非 error 本身、deferred requester 须在已 aborted 时立即拒（真实 requester 同语义）），修正复跑全过，非实现差异。

无新 Rust 代码（纯 JS 复刻批；注：llm-adapter contract/errors 与 agent/mcp/mcpEvents 两模块经懒 require TS 原文件（index.cjs 位置相对路径 bun 实测可达），失败时回退恒假判定与本地 AgentErrorEvent 同 type 类，台账记明），cargo test 基线不变（177）。
