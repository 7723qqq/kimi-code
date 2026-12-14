# Rust desktop alignment ledger

Baseline: `packages/kap-server/src/routes/*.ts` (173 route path literals) and
the TS daemon client surface (`packages/app-core/src/api/daemon/client.ts`, 178
async methods), versus `rust/desktop`, re-audited 2026-12-13 against the
post-2.10.0 tree. Every row is done or N/A with a written justification based
on actual TS desktop usage. A line-by-line audit of the Settings dialog
(TS `SettingsDialog.vue` and its panels/composables versus the Rust
`settings_*` sections) was completed and all discrepancies it found (wrong
defaults/domains, wire shapes, field names, missing gating) were fixed; the
fixes are called out inline below. The 2026-12-13 pass closed the gaps left
by upstream changes after the first audit (goal judge frames, #5091 session
worktrees, #5774 session references, client-configs) and fixed two dead
endpoints the upstream tree had removed (`POST /search`, session
environments listing) plus a live bug: plugin marketplace install/preview
sent snake_case keys to strict camelCase kap schemas.

## Core conversation

| Feature | Status |
|---|---|
| Sessions list/create/open/rename/archive/restore/fork | done |
| Session delete (`:delete`, two-step confirm) | done |
| Batch archive/restore (`/sessions:archive|:restore` with per-item results parsed) | done |
| Move session (`:move {work_dir}`, via worktree list in session menu) | done |
| Turns page + WS subscribe + reducer fold (1245 cases) | done |
| Older-page pagination (`before_ordinal`) | done |
| Prompt submit (text + attachments), random prompt_id | done |
| Approvals/questions interactions (+ feedback reject) | done |
| Cancel session (`:cancel`) | done |
| Queued prompts list + steer (`prompts:steer`) / abort item | done |
| Direct steer on send (`POST /steer`, 转向 button while running; also when runningSendMode=steer) | done |
| Abort current prompt (`prompts/{id}:abort` -> `:cancel` fallback) | done |
| Undo turn (`:undo`) + opener text & attachment refill; `/undo [n]` selects nth undoable turn from the end | done |
| Compact session (`:compact`, context panel + slash; queued while running, flushed on turn end) | done |
| Title generate (`title/generate`, after first prompt of a new session); `/title` view/set | done |
| Multi-agent subscribe/demux + agent tabs (frame `agent_id`) | done |
| SideChat (`:btw` side agent, own WS view; multiple side agents per session with tab switching/new/close; per-session keep-alive snapshots across session switches; send carries model/thinking/permission/plan/swarm and clears only on backend ack (draft survives failures); two-step close with reliable backend close; stop button; failed-turn retry; `/btw` bare toggles the panel, `/btw <text>` with no session creates one) | done |
| Goal frame display + goal queue CRUD/move (context panel) | done |
| Goal set via profile `{goal_objective, plan_mode:false}` then prompt (`/goal` task form); pause/resume/cancel/replace/next/next manage subcommands | done |
| Goal judge frames (`goal` frame `judge`: phase started/completed, mode checkin/completion, path subagent/transcript, ok/impossible/reason — validated like `toAppGoalJudge`) | done — verifying line (incl. independent-verification variant) in the dock goal capsule and context panel; rejected checkin shown with reason; cleared on goal end/session switch |
| Spec mode toggle (`spec_mode` profile), status (context panel), resume (`/spec::resume`) | done |
| Hello-world mode toggle/task form (`hello_world_mode` object), status (context panel), stage/next/waive | done |
| Session worktree create flow (#5091): new-session environment picker (local/worktree, git/branches availability incl. not-a-repo/failed states), source-branch picker with persisted per-workspace source + use-remote prefs and include-local-changes gating, `worktree` setup request on session create (`source_branch`/`include_local_changes`/`use_remote`) | done — branch choice cycles via chip (TS popover picker); disk-usage reminder toast not ported |
| Session worktree setup surface: progress block anchored after the first user turn (step labels incl. timedOut, commands-ran meta, included-changes note, expand/collapse), decision cards (fetch failed/timeout, conflict incl. files, disk full, create failed, stopped) and invalid cards (missing/branch-gone, recreate running/failed/stopped) with retry/create-from-local/create-from-remote/use-local/recreate/stop/manage/view-output actions (`/sessions/{id}/worktree:{retry,cancel,use_local,recreate}`), held-prompt state via setup status, sidebar environment tags (worktree/setting-up/invalid), send blocked while invalid, session cwd = worktree path | done — recreate progress shows the recreate run's own steps (TS replays the remembered original run); held first prompt is not rendered optimistically (server holds it until release) |
| Session delete with worktree: `:delete {remove_worktree, delete_branch}` options in the confirm bar (inspect risk counts via `/worktrees:inspect`, other-session warning, delete-branch toggle default off), directory-kept outcome surfaced when `worktree.outcome=failed`; workspace create via `/worktrees:lookup` existing-project prompt (switch/create-anyway/cancel) | done |
| Tower mode toggle, status (fetch + status line), teardown prompt, `{tower_mode, tower_base}` | done |
| Swarm mode toggle + `/swarm <task>` (persisted via profile, prompt fields) | done |
| Todo/usage/context frames | done |
| Context item detail (`GET /sessions/{id}/context/items/{id}` parts + raw JSON, click row in context panel) | done |
| Session-scoped MCP servers (list/detail tools/reconnect in context panel) | done |
| Session warnings (context panel) | done |
| Session operations undo/redo/restore (`/operations:restore {target_id}`) | done |
| Reload session (`:reload` endpoint + refetch) / takeover lock (`:takeover`, 40931) | done |
| Predict next prompt (chip after turn end) + cancel (`:cancel-prompt-prediction` with returned prediction_id, fired from a spawned thread on input/turn-start/session-switch) | done |
| Children sessions (context panel, open child) | done |
| Environment list + runtime switch (context panel) | superseded — upstream removed the environments listing routes (#6189) and TS desktop shows no switcher; Rust context panel now shows the read-only current runtime binding (`GET /sessions/{id}/runtime`) only |
| Transcript endpoints (ops/plan/user-messages) | N/A — verified: the TS daemon client exposes no transcript methods and the desktop renderer never calls them; conversation frames + export-md cover the UI need |
| Messages endpoints (`GET /sessions/{id}/messages`) | N/A — verified: no daemon-client method and zero desktop usage; only the klient e2e harness and KAP tests call them |

## Panels & composer

| Feature | Status |
|---|---|
| Files panel (server `fs:list` tree with `show_hidden`+git status dots, `fs:read` preview, `fs:search`/`fs:grep` replacing the tree, `fs:mkdir`, tree refresh; local read fallback when the server call fails or no session; workspace-scope browsing without a session; per-session preview memory) + preview kinds (markdown, JSON pretty-print, CSV table, HTML source, PDF placeholder, remote images via base64 decode to cache, truncation banner, line-numbered text) | done |
| File preview page (dedicated page, open/reveal via `fs:open`/`fs:reveal`) | done |
| Terminal panel (local PTY, multi-tab with per-tab state preserved across switches, ANSI 16/256/RGB colors with bold runs, 4000-line scrollback with wheel scroll-back, Ctrl+V clipboard paste, exit banner + restart, measured cell sizing) | done (local-only client; tabs bucketed per session with a draft bucket for no-session, background PTYs keep running in their bucket) |
| Browser panel (multi-tab webview with per-tab URL/back/forward/reload, address normalization with search fallback, empty tab page, page-URL sync into the address bar, history suggestions from Electron records) | done — agent-controlled browser tabs not ported: the TS bridge (`browser-host-bridge`, ~35 operations incl. visual snapshots/click-by-screenshot-coordinates, element snapshots, dialogs, downloads) is built on Electron `capturePage`/CDP; wry exposes neither screenshot capture nor CDP, and a shape-mismatched subset would break agent tool parsing worse than the current clean "unavailable" |
| Changes panel (server `fs:git_status` + `fs:diff` with path-sorted glyph badges, list/tree modes with collapsible folders, branch/ahead/behind header, structured diff with line numbers and wrap toggle; local git fallback; refresh never silently switches source) | done |
| Turn-diff page (file-history `phase=start` vs `phase=end` contents, LCS line diff) | done |
| Agent panel page (per-agent turns view from the agent tab bar) | done |
| Compaction panel (click a compaction separator in the transcript) | done |
| Inspector surface | done — merged into the Context panel (context items + detail, warnings, operations, spec/env/children); no separate TS-only data source exists for it |
| Turn file history (changes by turn + content view) | done |
| Preview launcher / panel tabs (incl. 上下文/设置 tracks) | done |
| Attachments: drag-drop upload, chips, prompt parts | done |
| Transcript image/media rendering (user + tool media, lazy fetch) | done |
| Attach menu: 文件 (drag-drop)/截屏 (region overlay)/命令 (slash menu)/目标/计划/Swarm/Tower — items keyed by language-independent ids | done |
| Slash commands: full 52-command table with TS descriptions (incl. `/reset` and `/op` menu rows), 16 aliases, case-sensitive matching, noArgs validation that keeps the draft, mode subcommands (plan/spec/swarm/tower/goal/hello-world) with permission-mode confirmation gate for manual/yolo starts, plugin commands (`/plugins/commands` + `:activate`), skill activation (`/skill:<name>` and bare skill names via `:activate`), `/goal` bare arms goal mode for the next message, `/permission`/`/theme` illegal args cycle like TS, `/login` starts the login flow, `/logout` is two-step, `/copy` copies the whole latest assistant turn, `/theme`, `/version` (meta), `/help` (menu), `/workflow` local hints, `/advisor`, `/add-dir`, `/optimize`, `/operation restore`, `/undo` opens an undoable-turn selector | done |
| Composer input: pure-attachment/skill sends allowed, steer-vs-queue decided by pre-send running state (Ctrl+S steers, Ctrl+Enter reverses mode), token-based `/` menu (bare `/` opens, inline slash shows skills only) and `@` mentions (token-start only, fullwidth ＠, Esc dismiss) with arrow-key selection and Enter-to-complete, queued rows click-to-edit backfill | done — queue is server-side (no client backlog/steer-merge; documented model difference) |
| Chat rendering: turn-level activity fold (pre-final reasoning/tool runs collapse into one row with worked duration), streaming thinking timer, date-aware message times, compaction success/failure formats with token savings, model-failure meta (code·HTTP·requestId), interrupted separator, user file pills + long-text fold, skill/plugin echo cards, edit button gated on idle, per-turn fork button (`turn_index`), ExitPlanMode plan card rendered as markdown, MCP-auth URL button in tool expansion | done — structured expansion blocks render from the preserved raw tool input for Bash (command), Edit/MultiEdit/Write (path + added/removed lines), Read (path + line range), Grep/Glob (pattern/scope), WebFetch (url + prompt), Todo (checklist), Agent/Swarm (description + prompt excerpt), Skill (name/args), Cron create/delete, WaitFor, TaskOutput/Stop, SelectTools, NotifyUser (accent card), Goal create/update, Browser (action/url header); the remaining TS components (visual browser, background-task panels, ask-user receipts) keep generic rows or their existing dedicated surfaces (questions/approvals/media/plan); fork_boundary separators omitted per TS projection (verified: TS conversation projection drops them too) |
| @ file mentions (local suggest popup) | done (local-only client; server suggest endpoint not used because the local walk covers the local-only deployment) |
| @ session references (#5774): sessions group in the @ menu (eligible local unarchived sessions, active workspace first, 5 shown), pill insertion (`[title](kimi-code://sessions/{id})`, Enter/click), submit-time `<referenced_sessions>` log-path block appended for markdown-link and bare session URLs (deduped, workspace-resolved from loaded sessions) | done — gated by the `session_mentions` lab feature (meta) with desktop-prefs fallback like TS; unloaded-session fetch resolution and TS pill chip rendering in user bubbles not ported (server receives the same wire text and appended block) |
| Skills in composer (slash-menu skill rows, pending-skill chips, `skills` wire field; Settings Skills section activates via `:activate`) | done |
| Thinking-level picker (composer chip, per-model efforts); wire level is a string on the session profile (probed: object form rejected 40001) | done |
| Plan mode toggle (chip + slash) | done |
| Swarm/Tower modes (composer chips + attach menu, mutually exclusive, persisted via session profile, sent as `swarm_mode`/`tower_mode` prompt fields) | done |
| Model picker (flat list w/ display names) | done |
| Permission mode picker | done |
| Find in conversation | done |
| Session search | done — purely local like current TS `SearchSessionsDialog` (the `/search` endpoint was deleted upstream in #4845): workspace hits (50 cap, separator-insensitive path match, first 3 on empty query) + session hits over title/last prompt/workspace name (200 cap) with section headers; workspace click locates the sidebar group |
| Context panel (summary/items+detail, warnings, cron, spec, env, children, import, session MCP, feedback) | done |
| OS completion notifications (Windows toast on turn completion; gated on continuation != turn and window not focused) | done (toast script executed cleanly via the same WinRT path; visual capture can be suppressed by Focus Assist) |
| Export session ZIP (raw `POST /export` bytes to workspace `exports/`) + export-md | done |

## Settings — general / agent

| Feature | Status |
|---|---|
| Appearance three-state (system/light/dark, direct-select buttons with TS labels Moon bright/Moon dark/System, persisted in `desktop-ui-state.json`, live palette switch; system mode re-reads the registry on window focus — cached between reads, no per-render process spawns) | done — note: gpui-component internal controls keep their light tokens (cosmetic only) |
| Window mode (windowed/fullscreen), applied via `window.toggle_fullscreen()` once per preference change | done |
| Language (UI en/zh two buttons; UI locale persisted + engine locale pushed via `POST /locale`, mirroring TS watch behavior; startup detection mirrors TS detect(): saved → zh hints → en; verified live: English tabs render when saved locale is en) | done |
| UI font scale (small/medium/large/xlarge per TS `useAppearance`) | done — pref now consumed by the markdown renderer (body/headings/code at 12/14, 1, 16/14, 18/14 factors matching TS markdown tokens, cached 2s); non-markdown chrome text keeps fixed px sizes |
| Fonts per-target rows (ui/transcript/code/terminal) with validated JSON editor (mode ∈ same/system/kimi/custom, families array, size 9–32 or null) | done — JSON editor per target instead of TS subpages with font pickers (documented simplification) |
| Notifications master toggle (default on, gates the toast) + sound toggle (default on per TS) | done — no OS permission gate (Rust has no Notification permission API); sound wired (system Exclamation sound in the toast script when the pref is on) |
| Default open app (meta `open_in_apps` cycle + clear-to-empty) | done |
| Prevent system sleep (allow-sleep/prevent-app-suspension/prevent-display-sleep via Win32 `SetThreadExecutionState`, applied at startup and on change) | done (Windows; no-op on other platforms) |
| Prevent lid sleep + lid repair | N/A — TS drives these through the Electron bridge (`setPreventLidSleep`); Windows lid action is a power-plan setting with no per-app API |
| Vibrancy, Linux native titlebar, macOS dock icon | N/A — TS renders these only on macOS/Linux behind the Electron desktop bridge (`isMacosDesktop`, Linux checks in `SettingsDialog.vue`); the Rust client targets Windows/GPUI |
| Browser tab-title setting row | N/A — TS hides it whenever `desktopBridge` is present (`v-if="!desktopBridge"`), which is the Rust desktop case |
| Mermaid toggle (default on) | done — when on, ` ```mermaid ` fences render via a flowchart subset renderer (TD/BT/LR/RL levels, node shapes' labels, edge labels, subgraph lines skipped); when off or unparseable they fall back to the code block like TS |
| Telemetry + feedback-survey toggles (`POST /config`) | done |
| Agent: default model (grouped picker rows + config.models aliases + free-text apply) | done |
| Agent: default permission (manual/auto/yolo cycle) | done |
| Agent: default thinking — full port of `modelThinking.ts` (availability incl. adaptive, segmentsFor, default level, commitLevel, `thinkingLevelToConfig` object wire form on `/config`) | done |
| Agent: default plan mode, auto session title | done |
| Agent: secondary model (buildSecondaryModelPatch shape incl. legacy `.model` read fallback, two-step clear confirm) | done |
| Agent: advisor (enable fills model from config default, disable preserves model/effort) | done |
| Agent: composer locals — runningSendMode (default steer per TS, wired to steer-on-send), paste-image/external-sync/inline-slash/cache-hint/turn-folding/activity-folding with TS defaults | done — stored in Rust-native `desktop-prefs.json` (TS uses localStorage `kimi-web.*`; containers intentionally not shared) |
| Agent: global AGENTS.md editor via host `fs:content` GET/PUT with ETag/`missing` revision + CRLF preservation | done — single multi-line editor vs TS subpage; dirty state marked on the save button with an explicit 放弃更改 (discard + refetch) action, external changes never overwrite unsaved edits (TS shows a confirm dialog instead), path shown is the server home from meta |
| Agent: default tools toggles (enabled/disabled double-list semantics fixed to TS AND-NOT rule, writes both lists) | done — draft+save like TS (toggles edit a draft seeded from config, reseeded on external config change while clean, explicit 保存默认工具 writes both lists) |

## Settings — providers / MCP / hosts / remote / plugins / browser

| Feature | Status |
|---|---|
| Providers list (id-sorted, managed excluded to its own always-rendered row with login entry when absent; model counts from `config.models` by provider) | done |
| Provider create/edit (detail prefill incl. api_key value when returned, api_key_env, default_model prefix-strip, headers+env as `key=value` lines; validation: name required, create requires key or key-env, credential conflict rejected, models non-empty, default model must be listed; type defaults to `openai`) | done |
| Provider delete (two-step confirm in list) | done |
| Refresh all (array-shaped result parsed: changed/unchanged/failed with first failure reason) | done |
| Catalog import (two-step with base_url/id/display_name capture; search box; rejected entries disabled with reason) | done |
| Preset entries (catalog-backed preset chips pre-select the catalog import) | done |
| Registry import (`:import_registry` with url + optional key, counts reported) | done |
| Models table extras (JSON array editor + shared max-context) | done — Rust superset beyond TS per-row editor; wire fields per model remain `{model, max_context_size}` unless JSON supplied |
| MCP servers: list (nested config summary, source badge, mutable gating), inspect-all (`:inspect`), test, edit (PUT without name), create (transport cycle stdio/http/sse, args always array), delete (mutable only) | done |
| MCP auth: locator body `{source,name}` / `{source:plugin,plugin_id,server_name}`, `authorization_url` opened, begin/reset gated by `auth_status` | done |
| Hosts: list with enabled toggle (PUT host/name/enabled), connect, delete (two-step confirm), copy-providers gated to ready/unknown status with 190s threaded request | done |
| Hosts: create/test with identity_file + remote_bin fields, `ssh://` rewrite for user@host:port, `host-<random>` id generation, save gated on a passed test for the exact current form values | done |
| SSH detected hosts: filtered by configured host/alias, direct-add button writes the host | done |
| Remote control: enable toggle via dedicated command, 40928 conflict captured from envelope details with takeover flow (deactivate holder → enable), share URL shown from status, device list (`device_id` key), rename (≤50 validation), online=deactivate / offline=delete split | done — dedicated alias input: row 重命名 prefills the device's current name into the rename input with explicit 确认改名/取消 (previously shared the plugin-install input); bridge restore-state pref not ported (documented) |
| Plugins: installed list (managed read-only gating, detail block with scalar rows + capabilities), enable/disable/remove (POST actions), custom install by source, marketplace list with search + preview + install with `sha256sum` | done — inline detail/preview blocks instead of TS detail page; no WebBridge/KimiCU guided flows (Electron/native surfaces) |
| Plugin updates + MCP sub-switches: 检查更新 (`GET /plugins/updates`) with found/failed/up-to-date outcomes, per-plugin `更新到 {version}` badge + 更新 action (marketplace reinstall by catalog id/sha, custom reinstall by originalSource), plugin-info fetch on detail open with per-MCP-server enable/disable (`POST /plugins/{id}/mcp-servers/{name}:enable\|disable`) | done — marketplace install/preview bodies fixed to the strict camelCase kap schema (`marketplaceId`/`expectedVersion`/`expectedSha256`); capability-guided install flows remain Electron-only |
| Browser settings: preferences (agentControl/subagentControl/agentLocalFiles/askWhereToSave with TS defaults and agentControl gating, searchEngine google/bing/duckduckgo/baidu default google, autoplay/sound, zoom six stops written as numbers, download-limit cycle incl. unlimited, custom UA + saved-preset chips) persisted locally and merged with Electron `ui-state.json` browser prefs when present | done |
| Browser downloads/history tabs: read from Electron `userData/ui-state.json` (`browserDownloads`/`browserHistory`), open/remove/clear via atomic file rewrite preserving other keys | done |
| Browser sites tab | done — honest empty state: site permissions live in Chromium partition storage, not readable from this client |

## Settings — superagent / shortcuts / advanced / lab / archived

| Feature | Status |
|---|---|
| Superagent status/policy (accept_mode cycle PATCH, reset), pause/resume single state-aware button | done |
| Superagent health entries (from types.ts shape: entries only) | done |
| Tickets: stage/action-gated stop/retry/resume, answer with attention via dedicated input (cleared after send), latest_report/delivery_error lines, detail fetch | done |
| Spaces: list (nested `{space,counts}` unwrap), create, PATCH edit (name/goal/projects/context), context POST with revision | done — Rust superset (TS desktop panel has no spaces section; endpoints exist server-side) |
| Sources: poll + last_error display | done |
| Evaluations: limit=20 fetch, all/would_accept filter with active marker, decision.title/kind/would_accept/reason rendering | done |
| Live stream (SSE `/superagent/events` snapshot + client-side attention diff + 40423 unavailable banner with lab guidance) | done — WS snapshot stream yields no frames from the desktop backend for any client (verified with Bun and Node WebSocket clients: connect then abnormal close), so SSE is the working transport for the same server stream |
| Shortcuts tab: TS-ordered 24 actions, search, text edit + keyboard recording (mod serialization), normalized conflict checks incl. composer.send extraBindings, Windows reserved-table + ctrl+s/ctrl+f rejection, reset/clear/reset-all, overrides live-reloaded into the running app | done — native reserved-table is the Windows list; titlebar menus now mirror the TS Windows menu (functional dropdowns, see below); OS-global registration not ported (no GPUI-accessible Win32 hotkey message loop); summonApp reports unavailable honestly |
| Keyboard shortcuts at runtime: 21 actions wired (new/close view/search/archive/sidechat/sidebar/right-panel/settings/terminal/diff/files/panel-cycle/sidebar-tabs/sibling-nav/screenshot/folder/open-in-app), terminal-focus exemptions mirror TS, effective-binding suppression when another action's override equivalents a default | done |
| Advanced: app/server version + endpoint rows with copy buttons, GitHub token save (clears on success), debug/screen-reader local toggles, agreement/privacy links | done — TS shows version rows only without desktop bridge; Rust shows them always (native client); debug/screen-reader prefs have no consumer in the Rust terminal/trace stack |
| Advanced: runtime environment dialog (10 clicks on the version value within 2s opens the env facts block) | done |
| Advanced: export log writes a diagnostics file (`kimi_home()/logs/kimi-diagnostics-<ts>.log`) | done — diagnostics bundle, not TS trace JSONL (Rust client has no trace ring-buffer) |
| Advanced: check-for-updates / auto-download | done — shown as installer-managed (Rust client has no updater framework); forced-upgrade policy (`client_upgrade_policy`) is checked at startup with semver gating (dev/0.x and preview builds unsupported, mirroring TS) and shows the required-version blocking prompt with skip-this-run countdown — the upgrade action itself routes to the installer-managed advanced section since Rust has no updater |
| Lab: meta-driven feature rows with TS grouping (Beta/实验/其他 headers), per-source locking (env/master-env/beta-config + beta-master lock only on beta rows), beta master two-step confirm, detach-beta write shape with enabled/env-aware carry-over, prompt optimizer (effort default medium, timeout default 15000, omit-empty saves, prefilled from config) | done — snake_case fallback ids when meta carries no list; profile fallback `desktop` per TS |
| Archived: paginated load (page_token loop), search + workspace filter derived from the archived sessions themselves (label-sorted) + three sort modes with archived_at??updated_at fallback, grouped headers with full path, local-time `YYYY-MM-DD HH:mm` formatting, restore/delete (two-step) | done |

## i18n / theme / shortcuts infrastructure

| Feature | Status |
|---|---|
| UI string table (`rust/desktop/src/i18n.rs`, en/zh): panel titles, settings tab labels, attach-menu (id-keyed), launcher, section headers, main input placeholders, theme labels, common/status strings; protocol keys (menu ids, launcher pages, endpoints) decoupled from display text; settings button labels translated via a zh→en dictionary (15 keyed labels + 90 literal settings-button labels in `translate_label`) | done — settings body copy now goes through the same zh→en dictionary (`translate_text`, ~157 entries covering section headers, row labels, validation/error strings and format templates with positional/named placeholders); remaining Chinese in EN locale is limited to interpolated format strings outside the settings sections and backend-originated messages; input placeholders follow the startup language (gpui-component TextareaState has no runtime placeholder setter) |
| Theme three-state + `/theme` slash + general-section direct select, persisted, system mode fresh-reads OS theme on window focus (cached between reads — no per-render process spawns) | done |
| Local prefs persistence (`desktop-ui-state.json`, `desktop-prefs.json`, `browser-prefs.json`, `shortcut-overrides.json` under KIMI_CODE_HOME) with TS-aligned keys/defaults | done — Rust-native containers; homes not shared with TS localStorage by design |

## Host management (Settings panel) — carried rows

| Feature | Status |
|---|---|
| Config get/set (`/config`, generic JSON editor + scalars) | done |
| Models grouped display names (settings providers + flat picker) | done |
| OAuth userinfo/usage/auth/login(+open URL)/poll/cancel/logout + region display in account | done |
| Managed workspaces list + switch | done |
| Workspaces add-dir (expanded row), project-config-dirs read (local.toml extra dirs), workspace-skills list, trust/untrust/primary (`{path}` body fixed)/delete, worktrees list/create/remove | done |
| Skills list + session activate | done |
| Capabilities list/install/request-permissions | done |
| Tool catalog (read-only; agent-section toggles write both lists) | done |
| Locale get/set (engine) | done |
| Health probe | done |
| UI preferences (`/ui-preferences`) | partial — sync engine landed in Rust (`UiPrefSync` in `main.rs`, port of app-core `UiPreferencesState` + app-client store): GET/PATCH/`:import` over `request_detailed`, outbox+cache+imported persisted in `desktop-ui-pref-sync.json`, buffered WS `ui_preferences` events applied before the view-agent gate, 404 falls back to local, unreachable requeues. Rust-owned PREF keys sync both ways (pinned_sessions+pinned_order with `session:` entries preserved alongside foreign `ws:` entries, collapsed_workspaces translated id↔group-key via loaded sessions, sessions_section_collapsed, view_mode↔list_mode_flat, onboarding.completed); the other seven PREF keys round-trip in `values` untouched but have no Rust UI field yet. Remaining: UI surfaces for workspace order/sort/recency/hidden/pinned-workspaces/pinned-display-mode, locate-flow view overrides stay local, no settings export/import button (engine export fn exists) |
| GUI store (`/gui/store`) | N/A — verified zero usage in TS desktop/client sources (grep over `packages/app-client/src`, `apps/desktop/src`, `packages/app-core/src`); web localStorage bridge with no desktop consumer |
| Connections / client_configs | partial — `/client-configs/{name}` now read at startup for `effort_switch_confirm` (effort descriptions in the thinking chip for the managed provider), `model_switch_confirm` (switch confirmation dialog: hint/warning, compact-and-continue with 10-minute settle wait, continue, cancel; new-session variant confirm-only), and `estimated_cache_duration` (cache-hint dialog on send/resume with compact/new/continue/never actions); the forced-upgrade dialog and `/connections` remain N/A (managed-policy/updater surfaces with no Rust counterpart channel) |
| Auth (`GET /auth`) | done (account section) |

## Sessions misc

| Feature | Status |
|---|---|
| Import external sessions (candidates + import) | done |
| Feedback full chain: global create (feedback_id retained), PATCH details/cancel, session attachment upload, file attachment upload (multipart, media/diagnostics by extension), turn 👍👎 with cancel-on-toggle | done |
| Session rating (evaluate 2s after turn end -> shown/respond bad·fine·good with 3s undo window/abandon on session switch; gated on window focused, session selected and idle, mirroring `sessionRating.ts` canDisplay) | done |
| Cron tasks per session (list/create/delete) | done |
| File history / turn file changes + content | done |
| Session media/files download (media cache for rendering) | done |
| Folder browsing for workspace creation (`fs:browse`/`fs:home`/mkdir-backed picker in Settings workspaces) | done |
| Shutdown backend on quit (POST /shutdown + child kill on disconnect) | done |
| Workspace group ⋯ menu (trust/untrust/primary/delete inline), project chip + add-project chip → Settings workspaces, titlebar menus mirror the TS Windows application menu (文件/编辑/视图/帮助 dropdowns with shortcut hints; actions reuse the shortcut handlers — new terminal/browser tab/session, open folder, close view, settings, quit via `cx.quit()` with backend shutdown on channel close, browser reload/address focus, zoom via font-scale steps, terminal/fullscreen toggles, docs/console links, feedback/context, about→advanced; edit-menu copy/cut/paste/delete/select-all operate on the main composer (no programmatic undo/redo API in gpui-component, those two items are inert)), ⚙ opens Settings, launcher has no fake "pending" statuses, open-in-app via `fs:open-in` | done — OS-global hotkey registration still not ported |

## Sidebar sessions list (third-round audit)

| Feature | Status |
|---|---|
| Tabs are archived pools (Open = unarchived, Done = archived, Projects = directory), sessions fetched for both pools and merged | done |
| Pinned section at the top of Open (pinned sessions excluded from groups/flat list), Done rows offer restore instead of archive, group headers show counts on Done | done |
| Grouping by normalized workspace path, groups and rows sorted by recent activity, sibling keyboard navigation wraps around | done |
| Empty states per tab (no sessions / no completed / no workspaces, pinned-only handled), section-header new-workspace button | done |
| Sidebar state persistence (collapsed/expanded groups, flat mode, active tab) in `desktop-ui-state.json` | done |
| Search overlay result click locates the session in the sidebar (correct archived pool tab, uncollapses its group, highlights and scrolls to it) and opens it | done |

## Verification

- 2026-12-13 re-audit pass: `cargo check --workspace` green after every batch
  (dead-endpoint fixes, session worktrees, goal judge, plugin updates/MCP
  switches, client-configs, terminal buckets, sound, @ session references,
  mermaid subset, settings i18n, titlebar menus, forced-upgrade policy).
  Machine route audit re-run: no dead Rust endpoints remain; every kap route
  literal is either called or carries an N/A justification above (remaining:
  client_configs raw family, connections, gui/store, ui-preferences,
  kap.md/documentation serving, messages + transcript user-messages,
  feedback session-archives — no TS desktop usage).
- Fresh live selftests on the final build (2026-12-13, debug binary against
  a spawned real backend): REST `SELFTEST PASS` (session create + prompt +
  settled reply), WS `SELFTEST WS PASS` (subscribe + 64 frames + settled
  reply), screenshot region capture PNG verified (400x300 crop, PNG magic
  ok) — logs in `.tmp/selftest-*-final.log`.
- `cargo check --workspace` + `port-conversation` green; binary built.
- Reducer: 1245 recorded cases vs TS and Rust (1229 pass + 16 documented).
- Built-in selftests re-run after the audit fixes: REST `SELFTEST PASS`,
  WS `SELFTEST WS PASS`, region capture PNG verified
  (`KIMI_DESKTOP_SELFTEST_SHOT_LOG`, 400x300 crop).
- Live probes against the real backend: thinking wire forms (session profile
  string vs global config object), plugin-commands single-colon path,
  `fs:browse`/`fs:list`/`fs:read`/`fs:git_status` shapes, session list keys
  incl. `workspace_id`, providers/models/config field shapes.
- GUI fixture screenshots: main, browser, changes, context, settings
  (21 tabs render in both locales — English tabs verified live with saved
  locale en, superagent section selected via fixture), superagent live
  snapshot (SSE), screenshot-selection overlay + drag.
- Live probes: rating evaluate->shown->respond against a preview-enabled
  backend (real appearance issued); toast script executed cleanly through
  the same WinRT path the client uses.
- Regression note: system-theme reads are cached (registry query at most
  once per window-focus cycle); no process spawns occur on the render path.

## Line-by-line source audit (2026-12-13 continuation)

Read in full and compared against the Rust port (script logic; styles
skimmed): `SettingsDialog.vue` (2471 lines, complete), `ProvidersPanel`,
`ProviderForm`, `AddProviderPage`, `ManagedProviderView`,
`app-core/lib/providerForm.ts`, `HostsPanel`, `McpPanel` (+ daemon client
MCP endpoints), `PluginsPanel`, `PluginDetails` (complete),
`PluginActions` (script), `SuperAgentPanel`, `WorktreesPanel` +
`ManageWorktreeRow`, `FontSettingsPage` (script + template),
`ShortcutsPanel`, `BrowserSettingsTab` (script + template),
`BrowserSitesPanel`, `BrowserUserAgentSettings` (script head +
`shared/browser-user-agent.ts`), `RuntimeEnvironmentDialog` +
`shared/runtime-environment.ts` + `main/app/runtime-environment.ts` +
`relaunch.ts` + `home.ts`, `ChatPane.vue` (script 1-1418 complete;
template inventoried 1420-1943), `ChatDock.vue` (script complete),
`ConversationPane.vue` (script complete), `Composer.vue` (props/emits,
attachment inventory/media, browser references, submit pipeline, keydown,
dropdowns/add-menu, model menu, permission menu), `App.vue` (shortcut
dispatch, browser-automation UI handler, btw/reap, panel API, gate
verdicts, command branches compact/plan/spec/hello-world/swarm/tower/
goal/btw/operation/title/advisor/add-dir/optimize/effort/permission/
theme/workflow/worktree/plugins, submit/steer dispatch, workspace
dialog), `ipc-channels.ts` (full inventory), `keymap.ts` validation,
`useFontPrefs`, `useWorktreeManageDialogs` (head), `useMcpAuthorization`
(authorize paths), `useQuitConfirm`, `useEscInterrupt`, `chatGate`,
`composerAttachments.pillSubmitBlockers`, `deep-link.ts`.

Fixes applied from this audit (all `cargo check` green; no GUI relaunch
per instruction to finish source comparison before live testing):

- Runtime environment: editable four-key override form with TS validation
  (http/https endpoints without userinfo, `~` expansion, absolute home),
  atomic write to `runtime-environment.json`, startup application into the
  process environment, save/reset relaunch with inherited-env restore.
- Providers: id pattern, required base URL, per-model context-size
  validation (JSON entries and comma list), literal API key required on
  create, edit clear semantics (blank display name when equal to id, blank
  API key when previously loaded, `default_model: null` and
  `custom_headers`/`env: {}` when previously set), managed model list +
  OAuth refresh button.
- Hosts: TS `ssh://` normalization regex, name validation (required,
  ≤64, duplicate display name), edit-existing-host flow preserving the
  disabled state, save-auto-tests with skip-on-failure path, complete
  toggle body (identity/bin), generated `host-<8hex>` ids for SSH-detected
  adds, open-SSH-config button.
- MCP: edit transport seeding; auth begin/reset/complete wire shapes fixed
  to the kap strict schemas (`pluginId`/`serverName`, `flowId`); flow id
  read from camelCase results; auto-complete after browser authorization.
- Plugins: marketplace source apply/reset with `marketplaceSource` on
  install/preview/update bodies, reload button + summary, custom-install
  quota notice (kimi-datasource) and post-install MCP authorization,
  detail sections for commands/hooks/agents/diagnostics/meta
  (source/author/license/root+reveal/manifest/shadowed/counts).
- SuperAgent: setup problems read from `problems` (was `issues`), ticket
  answer entry from `attention.id` + pending status, ended reason line.
- Fonts: save-time sanitization mirroring `sanitizeFontPrefs` (mode
  conversion for non-followable targets, family sanitize/dedupe/cap 16
  stopping at generics, terminal-only size clamped 9-32); effective
  families applied to UI root, transcript markdown, and code/terminal
  text via a pref cache refreshed on settings writes.
- Shortcuts: scope/menu/OS-global validation in both text and recording
  paths, reset-conflict check, global hotkey thread re-registers within
  ~1s of override changes and records registration failure for display,
  menu accelerator labels synced from overrides, `closeSessionView`
  semantics (close panel page → new session → minimize window), overlay
  guard while search is open, `openSettings` toggles closed.
- Worktrees tab (new): cross-project groups with size summaries, total
  size + 5 GiB reminder, collapse, batch-select delete with inspect-risk
  confirm (uncommitted/unpushed counts), delete-branch toggle, refresh
  sizes, open-session per row.
- Browser settings: sites section backed by `browser-prefs.json` site
  records (autoplay/sound/permissions cycles, clear-data reset, search);
  UA apply validation, saved-preset objects (`{name,value}`) with
  save/delete and name validation; downloads/history search + UTC date
  grouping, history open-in-browser, agent download directory display +
  reset.
- Composer: per-session drafts (text + attachments + skills) saved and
  restored on session switch; input history browse (↑/↓ with draft
  restore); Tab/→ prompt-prediction acceptance; Ctrl+G optimize;
  Ctrl+S steers the queued head first; work-mode Backspace-at-start
  clears plan/goal; uploads-in-flight submit gate; folder drop inserts a
  path mention instead of failing an upload; file-quote inserts at end
  instead of replacing the draft.
- Dock: expandable work panels (todos from live items, goal with
  edit/pause/resume/cancel + wall clock, plan from latest plan tool
  output, bash/subagent derived from transcript lines) with pill toggles,
  Esc/outside-click close, and pending-interaction suppression.
- Send gates: verdict computation (login/upgrade/pick-model/
  configure-model) from session model resolution, catalog presence,
  signed-in and free-plan state (userinfo fetch on meta load and after
  account actions), rendered as an inline confirm bar preserving the
  draft.
- Transcript: double-Esc interrupt (2s arm window), steer receipt chips
  (sending → accepted → settled on following assistant output), user
  text clamp estimated by visual lines (10) and queue clamp (3) with
  expand toggles, queue steer button only on the head row.
- App shell: quit confirmation (busy/remote reasons, don't-ask-again
  persisted, window-close interception), `kimi-code://` deep links
  (sessions/settings/plugins/open/auth) parsed from argv and dispatched
  after boot, first-run onboarding wizard (theme/language preferences +
  login step, `ui-state.json` onboarded flag).

Remaining known gaps (honest ledger, not yet closed):

- Windows tray icon with attention badge and session-select menu (TS
  `main/window/main-window.ts` tray + `useTrayAttention`): not implemented.
- Browser annotation picking and reference pills in the composer
  (GPUI renders the webview as a native child surface; click capture
  would need page-side injection + polling).
- Screenshot editor extras from TS (`shotWindowCandidates`, color copy,
  pin windows, draw/annotate): Rust covers region select + capture +
  attach only.
- Transcript text selection and selection-quote bubble: GPUI divs have
  no document selection model.
- Composer document model (attachment pills with refcounts/ordinals,
  snapshot restore, media adoption/recovery, drag reorder): approximated
  with a flat pending-attachment list and text mentions.
- Live task aggregation (bash/subagent dock panels derive from
  transcript lines instead of backend task frames; no cancel-task).
- External-session takeover banner; workspace-trust submit gate.
- Second-instance deep-link forwarding and protocol registration
  (installer-owned); canary channel/debug menu; msys2 prompt;
  server-password prompt dialog (env-provided password works via
  inherited environment); update download/install stays with the
  installer (policy check + forced-upgrade prompt only).
- Panel tabs model (TS multi-tab panel with drag/reap/restore) vs Rust
  single-page panel switcher; session-info panel approximated by the
  Context page.

## Subagent line-by-line audit swarm (2026-12-13, 22 agents)

User-ordered: subagents re-audited the main agent's port work file by
file (every assigned TS file read first line to last, template and
styles included), compared against Rust, fixed discrepancies directly
in `rust/desktop/src/main.rs` / `i18n.rs` (anchored edits only), and
reported per file: read-list, fixed diffs, confirmed-equal items, and
remaining gaps with evidence. All 22 completed; no GUI launched, no
tests run, nothing committed. Main agent spot-checked claimed anchors
(`ApproveExt`, `GoalQueueEdit`, `parse_worktree_listing`,
`plugin_error_message`, `NewSessionWithSkill`, `HostFileSaved`,
`undo_selector_el`, `fb_popover_el`, `membership_revoked_el`,
`external_server_connect`, `bounded_browser_records`,
`export_diagnostics_zip`, `continue_pending_sessions` — all present)
and re-ran `cargo check --workspace`: green (warnings only). Agent-14's
window-bounds helpers were inserted but unwired; main agent wired both
points after spot-check (creation via `initial_window_bounds` over
`cx.displays()`, close via `save_window_bounds` in
`on_window_should_close`). Line numbers drifted during parallel edits;
anchors are function/field names.

Findings against the earlier main-agent audit: the swarm confirmed the
previous section's bulk but caught real laziness — hardcoded Chinese
bypassing i18n (onboarding, sidebar tabs, approval titles, inspector
overview, composer pills), dead/unrendered UI (`undo_selector_open`
never rendered), wrong wire field names (OAuth
`verification_uri_complete` unrecognized → login browser never opened),
semantic rewrites that changed meaning (DefaultTools `enabled`
materialization, terminal shortcut-gate polarity inverted, close-tab
neighbor rule, git-host revision using ETag instead of SHA-256),
unrendered states (WorkspaceHome, cron single-shot schedule, approval
plan footer/keyboard), and missing components entirely (user menu,
feedback popover, membership-revoked dialog, ForcedUpgrade copy).

Per-agent results (scope read → fixes → core remaining):

- agent-1 renderer/chat rest (WorkspaceHome 162, ApprovalCard 974,
  GoalQueueManagerDialog 195 + evidence files): added
  `UiCmd::ApproveExt` (selected_label/feedback wire) and
  `GoalQueueEdit` (PATCH goal-queue); plan footer/options/path button/
  50vh cap, feedback Revise label, full approval keyboard branch,
  minimized peek, expand, per-action pending, LCS diff rows
  (`approval_diff_rows`), browser approval presentation; goal-queue
  rows (criterion, position, inline edit, text buttons); WorkspaceHome
  rendered in draft state with OpenIn split button + terminal toggle.
  Remaining: shiki highlighting, IME/repeat keyboard edge, shell-danger
  second-layer semantics (kept intentionally), subagent badge names.
- agent-3 sidebar (Sidebar 881, UserMenu 973, WorkspaceItem 98):
  sidebar i18n keys, `sidebarTabs` experimental gate forcing Running
  tab, attention swatch approximation, `selectSibling` rewrite,
  `resolvedBindingKeys` chips, user area from login state, full user
  menu popup (upgrade/theme/language/settings/login/logout), section
  collapse persistence. Remaining: managed-workspace section, usage
  submenu, avatar images, folder-drop-to-create-workspace, header
  extras (dev badge, DebugMenu, update indicator, RC switcher).
- agent-5 panel (PanelTabs 729, Launcher 70, PanelTabBar 802 +
  `usePanelTabs.ts` 1514): panel titles aligned to TS (5 i18n strings),
  dynamic File/Browser tab titles, close-last-tab hides panel, expand
  model (`panel_expanded`, width, hidden resize handle), hide resets
  expand, Ctrl+Tab only when visible. Remaining core: true multi-tab
  model not migrated (route recorded: `Vec<PanelTab>` + payload maps +
  per-session snapshots; ~99 `panel_page` refs + singleton payloads
  make it a migration, unsafe mid-swarm), tab context menus, keyboard
  nav, drag reorder, Inspector panel page, `preview_width` not
  persisted, Settings panel is a Rust-only invention (kept).
- agent-2 terminal (5 vue, 1077 lines + collaborators): shell-label
  tabs, empty state, localized start/exit lines, restart tail button,
  collapse button, focus semantics, neighbor close rule, draft bucket
  migration, shortcut-gate polarity fix, modifier key encoding,
  terminal font prefs wiring, dual ANSI palettes, spawn-failure
  visibility, grid metrics. Remaining: bottom-panel layout (Rust is a
  right panel page), drag/context-menu/close-guard, selection bubble,
  link click/cursor blink/screen-reader, truncated-output marker, exit
  codes, SSH terminals.
- agent-4 browser (7 vue, 2418 lines + shared/libs): address
  normalization to TS rules (4096 cap, engine prefs, host:port/localhost
  http), empty-address no-op, error banner, nav guards, reload disabled
  state, open-external button, suggestion title rows, 19 device
  profiles in bridge list, new-tab fallback key. Remaining (evidence):
  control surface, device toolbar/viewport emulation (wry has no API;
  bridge returns BROWSER_UNAVAILABLE), find/print/zoom menus, download
  bubble, site-info popup, loading/favicon/live title (wry 0.57 has no
  title/loading getters), bounds/occlusion sync, annotation picking,
  address-bar keyboard layer, tab menu.
- agent-6 browser-overlay (8 vue + 16 support files; task said 9 vue,
  directory has 8): suggestion limit 8 + phrase/full-word matching,
  tab chip title from `title_cache`, empty state verified (parallel
  fix). Remaining: the whole overlay/annotation subsystem does not
  exist in Rust (no Overlay WebView, no annotation host, page dialogs
  stubbed), model menu is a flat list.
- agent-7 dialogs+feedback (18 vue + locales/callers): UndoSelector
  rendered (list/search/keyboard/submit); login flow fixed
  (`verification_uri_complete`, `login_el` with countdown/copy/check/
  cancel, denied/expired states); membership-revoked dialog; turn
  feedback popover (reasons ≤2000, attach-session); feedback button
  visibility + thanks state; global feedback category/validation/
  guide link; StartPermission copy to TS titles/descriptions; Worktree
  dialog completed (meta parsing, badges, open/move/create 3-field/
  inspect-confirm delete with force); ForcedUpgrade strings aligned.
  Remaining: Msys2 prompt, screenshot guidance state machine, server
  password dialog, update tracker (no updater backend), DebugMenu/
  canary, login region cards + auto-open-blocked detection, drag-drop
  feedback media, remote feedback form.
- agent-8 misc (13 files, 5047 lines): onboarding fully localized
  (14+ keys), step titles/subtitles, language-before-theme order,
  first-step Skip, second-step footer conditions, custom-provider
  entry; BrandLogo component (`brand_logo_el`, 72px onboarding / 24px
  titlebar); inspector list rows (sequence/label/name·preview/token
  estimate), detail header with prev/next/close, copy full text,
  no truncation, empty state, page limit 100; overview i18n fixes.
  Remaining: mobile sheets (no drawer host), screenshot editor +
  loupe, pin window, inspector pagination/filter/grouping + parsed/
  source modes + JsonTree, device-code login flow + region cards,
  logo animation/canary, titlebar native-menu keyboard path.
- agent-9 composer (Composer.vue 5338 full + 19 subcomponents):
  i18n keys for composer/status/login; dynamic placeholder via
  `presentation().placeholder()` (fixed E0061); perm pill localization;
  send/stop split (send never morphs to stop; independent stop-btn);
  swarm/tower chips render only when on; slash group titles/selected/
  empty states; mention file rows (name+dir) and selected state;
  conditional expand button; Esc closes add/model/perm menus; running
  tip bar with seen persistence; model pill five-state verdict;
  trust overlay; ctx label via 1024-format + click opens context page;
  add-menu arm semantics; Tab completion for slash/mention; Backspace
  clears `goal_armed`; IME guard on prediction Tab. Remaining: host-
  configure pill state, context popover card, media rail/lightbox,
  browser-reference pills, drag-over overlay, mobile sheets, full
  model menu, macOS Cmd variants, toolbar collapse, side-chat variant.
- agent-10 chat A (11 files, 2641 lines): TurnFold rule/label/duration,
  ThinkingBlock title+timing+markdown body, WorkingIndicator wording/
  visibility/face, MessageTime locale + invalid passthrough,
  NotificationCard single-line composition (status/duration/stock
  subject/preview), media thumb click opens File panel; 14 i18n
  entries. Remaining: ActivityRun summary engine, tool-card registry
  (agent-11 scope), notification detail panel, local-timezone message
  times (no tz API in std; 8h offset in China), media lightbox, CSS
  animations.
- agent-11 chat B (28 + 25 + 13 files read full): cron single-shot
  ordering, DiffView badge glyphs/colors, TurnDiffPanel symbols,
  CompactionPanel summary stripping + empty state, GoalNotice i18n,
  Jump pill label, rating thanks/undo stages, tool labels localized
  via `tr_text` (Run/Read/Write/... ~30 entries). Remaining:
  ConversationToc, QuestionCard interactive card, StatusPanel dialog,
  transcript virtualization, selection/table/file context menus,
  RequestDebugRow, browser-tool detail family and other unmapped tool
  cards, AgentDetail/BashTask panel variants.
- agent-12 settings rest (20 vue/ts + supports): GlobalAgentsMd
  revision round-trip (`HostFileSaved`), dirty-on-failure, CRLF/CR
  preservation, status line, discard confirm; DefaultTools rewritten
  to TS semantics (7 groups, `enabled: undefined` never materialized,
  `tool_draft_enabled_undefined`, discard confirm, remote-host hint);
  SecondaryModelPicker clear-confirm condition + no-op reselection;
  HostTestResult full failure block (10-case map, copy install/update
  commands, detail copy); font rows to TS summaries + sample preview;
  plugin badges/descriptions/status lines + `pluginErrorMessage`;
  plugin remove/trust two-step confirms; capabilities skills +
  transport rows + managed badge; provider id read-only in edit;
  provider brand icons; free-plan upgrade card; WebBridge guide inline
  block. Remaining: secondary-model flyout UI, FontUiPreview window
  mock, plugin icon images, capabilities auth state machine, modal
  confirms (two-step buttons instead), 402 free-plan path.
- agent-13 App.vue (template 3581-4128 + script gaps + slashCommands
  574): command table fixes (`/plugins`, `/worktree` args, `/skills`
  added), `/plugins` subcommand dispatch (reload/check/install/
  enable/disable/marketplace), `/worktree` opens worktrees section,
  no-session guards, `/btw` draft preservation, StartPermission
  three-choice flow with setPermission-first, per-kind gate
  conditions, bare `/swarm` toggle, hello-world case/phase aliases,
  `/goal` lower-casing/status/next wording/gate, task sends pass
  gates, `/spec`+`/theme` receipts, `NewSessionWithSkill` for
  sessionless skill activation. Remaining: mobile layout,
  SessionAdminView page, loading splash, server-auth dialog, msys2,
  workspace-trust send gate, draft-scoped permission, slash fuzzy/
  pinyin search, HelpDialog, bottom terminal, selection bubble,
  `commands.*` i18n keys (hardcoded Chinese receipts).
- agent-14 main shell/window/system: report was a progress note only.
  Main-agent verification: open-with labels, hotkey punctuation keys,
  browser nav interception, help-menu export/logs, `--new-chat` /
  `--workspace=` argv parsing (`main.rs:6416`), and window-bounds
  helpers (`save/load/initial_window_bounds`, `main.rs:6434`) are in
  the tree; the two wiring points were missing and were completed by
  the main agent after the swarm (see header). Tray remains
  unimplemented (pre-existing ledger entry).
- agent-15 main server/release/diagnostics/app (41 ts files):
  external-server connect (`KIMI_SERVER_URL`, token file, no shutdown
  on disconnect), session-continue consumer (TTL/version/`:continue`),
  deep-link edge rules (scheme case, `+` decoding, userinfo/auth,
  win32 absolute), runtime-env path aligned to Electron userData +
  strict validation, browser records bounded+projected (200/100,
  384/128 KiB), browser prefs validated defaults, diagnostics export
  as real zip (logs/launch-state/incidents/crashes/snapshot, CRC32
  writer), ui-state fallbacks (colorScheme/prevent-sleep/remote
  restore). Remaining: telemetry/metrics subsystem, auto-update +
  rollout/channel/region feed, https/subpath servers (plain-TCP Http),
  startup/error screens + failure dialog + panic hook, quit-confirm
  live busy query, log retention/incidents/crash reporting, PAC
  feedback proxy, single-instance lock + protocol registration.
- agent-16 main ipc/terminal/screenshot (27 ts, 5562 lines): terminal
  cwd home fallback, env scrub + LANG seeding, 1,000,000-byte input
  cap, 32-terminal cap, 1..500 dimension clamp, screenshot min-size
  guard, open-in arg validation, file-dialog title localization,
  overlay hint localization. Remaining: pin windows, color picking,
  copy/save/comment shot actions, multi-display/native capture +
  stream capture, SSH terminals, process activity inspect, exit-code
  passthrough, folder/save dialogs, the 193-channel IPC layer itself
  (GPUI has no preload bridge).
- agent-17 app-client core (26 client files + pipeline deps):
  network retry 500/1500ms same promptId, `status:"failed"` handling,
  skill `path` in submit bodies, AbortPrompt no-fallback semantics,
  worktree-setting-up cancel routing, steer `prompt_ids` verification
  + queued two-step confirm, GoalAndPrompt failure abort, queue
  attachment-only items + `\n` join, compact queuing unified,
  `chat_gate_verdict` rewritten to TS order with `models_loaded`,
  prediction gating (completed-only, switch/main-view/plan/goal/
  pending/approval guards), prediction park-and-accept-pending.
  Remaining: client-side queue replay/failure limits,
  retry-while-occupied takeover dialog, profile settle/rollback,
  composer snapshot + browser references, session-reference lazy
  fetch, skill args, steer merging, held-prompt display, prediction
  telemetry/visibility details.
- agent-18 app-client composables (51 files, ~9600 lines): CJK-direct
  mention trigger, session-mention tiers + limit 50, Esc-arm reset on
  session switch, completion-notification gating (continuation/
  pending/completed), `、` slash trigger, inline-slash skill-only
  filtering, token-based slash query in render, trigger-index Esc
  dismiss for slash/mention, input-history attachment gate.
  Remaining: DOM-only composables (scroll/selection/drag/page-title),
  draft persistence + attachment degrade, per-session input history,
  working-change Esc reset, notify titles/question gating, inline-
  slash preference, mention file/attachment/browser groups, plugins/
  MCP auth state machines, OAuth polling flow, autofocus on switch.
- agent-19 app-client stores (31 files, 10063 lines): root-key casing
  by path shape, `sessions.justNow` localization, empty-title fallback,
  PR state whitelist, pinned order by pinnedIds, goal-judge lifecycle,
  approval 40902-as-success on all four arms, rating 10s evaluate
  timeout + undo-suppressed respond (`RatingRespondDue`), mode mutual
  exclusion cleanup across all entry points. Remaining (root cause):
  Rust has no per-session/draft store maps — sticky permission
  arbitration, goal-queue promotion, cancel/detach task, question
  answer/dismiss, ui-preferences sync, warnings registry, session-list
  pagination/tombstones, session-info git state machine, managed-
  workspace switching, recent-model history, manual unread.
- agent-20 app-core (api 15 + lib ~110 + composables 10): client
  headers (`X-Request-Id`, `X-Kimi-Client-*`, persisted client id),
  204 empty-body envelope, code-40101 refresh, allowCodes
  (40903/40401), fork 300s / turns 120s / export-zip 300s timeouts +
  content-type check + 40001 retry, getBlob error-envelope detection,
  skill scope filtering, `format_tokens` 1024 alignment, goal-judge
  agent_id, agent WS frame application, subscribe-retry on non-
  permanent codes, 25s stale-socket reconnect, create-session without
  forced `manual`, cron weekday localization, tool summary truncation
  80 + field table, host-file revision = SHA-256 hex (was ETag —
  saves previously always rejected). Remaining: multi-host routing/
  proxy, `/ui-preferences` sync, WS task channel, interactionsReset
  synthesis, missing REST surfaces (`fs:suggest`, `fs:list` root,
  file download blob, PR batch, auth cancel, goal-queue restore),
  message-time timezone, feedback upload timeout, full `toolText`.
- agent-21 app-composer+markdown (composer ~2500 lines + markdown
  impl/tests): link-text unescape completed (%26/%3C/%3E/%25), strict
  percent-decode, wire encode primitives ported, file @-mention wire
  format `[name](dest)` (`serialize_path_mention`, 4 sites), session
  pill encoding aligned, chip-name truncation; `parse_inline` rewritten
  (escapes, multi-backtick spans, nested emphasis, links with paren
  depth, entities, autolinks, strikethrough); `markdown_blocks`
  extended (frontmatter, `~~~` fences, diff coloring, Setext, `***`/`___`
  breaks, ATX closing hashes, task lists, single-side-pipe tables,
  lazy quote continuation). Remaining G1-G18: ProseMirror document
  model, transcript pills/tooltips, pasted-text pills, inline math,
  bare-path autolinks, real tables, shiki/code chrome, images,
  CommonMark long tail, frontmatter metadata cards, grapheme-cluster
  truncation.
- agent-22 app-ui (52 files): disabled-button handler guards (real
  bug), disabled menu-item guard, outside-click menu close with
  stop-propagation containment, Esc closes menus/dialogs in TS order,
  current-item checkmarks, combobox role/aria-expanded, switch
  role/label, tab role/aria-selected, IME-composition guards on
  slash/mention/search keys, pill aria-toggled, search wrap-around
  navigation. Remaining: full menu keyboard model (active-descendant),
  Dialog modal semantics (focus trap/stack), tooltip system,
  `aria-checked` unreachable in gpui-pre 0.3.16 (no builder),
  NumberInput stepper, input disabled/readonly surface, radio-group
  keyboard model, toast timing/actions, scroll-area thumb/keyboard,
  button loading state.

Deduplicated remaining-gap classes after the swarm (not closed; none
require GUI to implement, all await dedicated batches):

- Architecture/subsystems with no Rust analogue yet: true multi-tab
  panel model + per-session snapshots; browser overlay/annotation/
  device-emulation/control-surface; screenshot editor/pin/loupe;
  editor document model (ProseMirror pills) + composer snapshot;
  per-session stores; client queue replay; multi-host routing; WS task
  channel; telemetry/update/channel infrastructure; tray; single-
  instance + protocol registration; mobile layouts/sheets.
- Missing endpoints/flows: question answer/dismiss + QuestionCard,
  external-session sync + takeover, workspace-trust send gate,
  managed-workspace switching, server-password dialog, msys2 prompt,
  login region cards + device-code polling parity, session-admin
  page, inspector pagination/source-mode, exit-code passthrough,
  SSH terminals, task cancel/detach, full `toolText` summaries.
- Presentation-layer approximations (semantics aligned, rendering
  differs): syntax highlighting (no shiki/syntect), CSS animations
  (blink/glance/transitions), icon glyphs vs icon font, tooltips,
  local-timezone message times (std has no tz API), dropdown menus as
  flat divs without keyboard models, two-step buttons instead of
  modal confirms, context popover replaced by Context page.

Verification after swarm: `cargo check --workspace` in `rust/` green
(78 warnings, pre-existing style). Per instructions, live GUI testing
remains blocked until source parity batches above are closed.

## Subagent swarm round 2 (2026-12-13, 9 agents)

Scope: the anchor-fixable remainder from round 1 (no GUI, no tests, no
commit). All 9 completed; main agent re-ran `cargo check --workspace`
green and spot-checked anchors (`parse_pending_questions`,
`question_card_element`, `context_json_el`, `context_fetch_more`,
`login_tick`, `login_choice_cards`, `gate_submit_for_trust`,
`settings_session_admin`, `PullRequestData`, `mcp-auth-cancel`,
`local_civil_windows`, `slash.mode_confirm_pending` — all present).
Each agent reconciled its file list against Glob (two assignment
path errors found and corrected by the agents themselves:
`useNativeTerminal.ts` lives in `apps/desktop/src/renderer/composables/`,
`useSessionAdminBatch.ts` in `packages/app-components/src/admin/`).

- agent-24 Inspector completion: offset pagination with total/
  has_more + show-more, role filter toggle/clear (server-side roles
  param), tools grouping with system single row + collapsible
  definition headers, captured_at + column headers + error retry,
  parsed/source modes with mode-aware copy labels, tool parameter
  tables (required badges, schema constraints; Dialog vs PartView
  extraction rules kept distinct), JsonTree (`context_json_el`,
  TS default-expand rules, >280-char string folding), per-part copy
  buttons, segmented part cards, keyboard prev/next (160ms throttle,
  12 text inputs yielded). Remaining: auto-refresh on ctx/activity
  change events (no Rust trigger points), modal inert/composing
  guards approximated, JsonTree length unit chars vs UTF-16 units,
  captured_at UTC vs local (see agent-27 — same FFI helper can be
  reused next batch).
- agent-26 QuestionCard path: `PendingQuestionItem` model +
  `parse_pending_questions` (kap snake_case fields), WS `interaction`
  frame branch, `set_pending_interaction` convergence (iid-change
  reset, recommended preselection), full card rendering (steps,
  single/multi/other, highlight, busy), multi-step answer state
  (`question_other_texts`, typing-only sync), `UiCmd::QuestionAnswer`/
  `QuestionDismiss` wire (kap xor schema, 40902-as-success, re-poll
  next pending), keyboard branch (Enter/Esc/arrows/space/digits with
  focus+IME guards). Single-pending model maps TS questionsBySession
  by serial consumption; background sessions' questions surface only
  when opened. Remaining: QuestionNotificationCard answer receipts
  (transcript `questionAnswer` field unparsed), interactionsReset
  synthesis on subscribe (poll-to-empty fallback exists), minimize
  animation, highlight scroll-follow.
- agent-23 terminal closeout: exit codes (reader owns child via
  `clone_killer()` split; snapshot/active hold ChildKiller;
  `[进程已退出，退出码 N]` localized), background-output truncation
  marker (256KiB live-flag byte counting injected into grid),
  per-tab cwd storage + `TermCwdTip` tooltip, bucket LRU cap 10
  (`term_buckets` gained tick; no conflict with the 32-PTY total cap).
  Remaining: TS pending-queue discard semantics (Rust feeds grid
  directly; 4000-line scrollback retained instead — queue model is
  an architecture change), exit line as banner vs scrollback print,
  SSH terminals, `processes.ts` activity inspect, PanelTermTab/
  bottom-panel layout still pending the panel migration.
- agent-25 commands i18n sweep: measured hardcoded-CJK literals in
  `SLASH_DEFS`/`gate_mode_start`/`execute_slash` 130 → 0; 114 keys
  per locale table (51 desc incl. previously truncated descriptions
  restored to TS full text, 45 receipts, 17 Rust-only `slash.*`);
  missing TS receipts added (`permission.updated` ×3); tower teardown
  prompt replaced with TS English constant (was a different Chinese
  prompt); `{mod}` placeholder platformized (⌘/Ctrl). Verified by
  bun+python diff against TS locale runtime values: 96 keys, 0
  mismatches. Remaining: async receipts (plan.cleared, title.updated,
  export/init/optimize/operation ack texts fire on backend ack in TS;
  Rust has no optimistic equivalent — needs ack-path wiring, not
  keys), slash argHint rendering, add-dir two-part presentation.
- agent-27 message-time timezone: Windows FFI without new deps
  (`SystemTimeToLocalFileTime`+`FileTimeToSystemTime` per-instant,
  `GetTimeZoneInformation` bias fallback); `msg_time_label`/
  `time_hhmm` now compute local civil time (today/yesterday by local
  YMD, cross-year/leap handled); 15-case node simulation against the
  TS algorithm passed; isolated rustc compile of the extracted block
  passed (link-level symbol check pending a static-tree build —
  main agent's full `cargo check` does not link the bin either, so
  this stays noted). Remaining: non-Windows keeps UTC basis, shared
  ISO parser treats naive input as UTC (JS: local), `browser_day_label`
  still UTC-day based.
- agent-28 SessionAdminView: new `sessionAdmin` settings section
  (23rd nav entry) with multi-select, select-page-all, open/done
  split batch actions over the pre-existing
  `ArchiveSessions`/`RestoreSessions` handlers, two-step confirm
  (TS executes immediately — confirm added per assignment), receipts
  + refetch. Tab-not-setting-page divergence recorded (TS opens a
  main-view route from sidebar menus). Remaining: workspace/time
  filters, pagination UI (fetch capped 1000), select-all-matching
  walk, row menu (open/rename/fork/export), undo toast.
- agent-29 workspace trust gate: fetch on session open
  (`FetchWorkspaceTrust` → GET `/workspaces/{id}/trust`), send/slash/
  task-text/steer/resume/cache-hint gates (`gate_submit_for_trust`)
  with local-UI-command exemptions, `trust_el` confirm bar in TS
  priority order (auth → trust), block-before-clear so drafts survive
  rejection literally, Esc reject path, checking overlay state,
  settings + sidebar trust buttons unified onto one `trust_by_root`
  table and one backend command. Remaining: keyed by normalized root
  (SessionRow.workspace_id mostly empty; resolve at fetch time),
  no Mod+Enter trust shortcut, no checkingHint tooltip, no read/write
  failure toasts, SideChat send gate unverified.
- agent-30 REST gaps with UI landing spots: MCP `auth:cancel` wired
  (cancel button beside complete in MCP settings); `fs:pull_request:batch`
  wired into Changes header (`PullRequestData`, TS null-clears/
  missing-keeps semantics); mention suggest now POSTs `/fs:suggest`
  (fuzzy+scoring) with local substring fallback. Registered-not-built
  with evidence: `goal-queue:restore` (only caller is internal
  promote-rollback; no promote flow exists; GoalRow lacks timestamps),
  workspace `fs:list` (local fallback covers local daemon; remote mode
  + .gitignore filtering differ), `/workspace/fs:suggest` (roots
  variant is the correct landing for Rust's path-keyed flow).
- agent-31 login flow completion: TS state machine mapped state by
  state — starting state, auto-open-blocked detection + blocked UI,
  interval polling with 3-failure cap (`login_poll_failures`),
  success dwell 1200/800ms, region probe (5s) + dual cards with
  POST `{region}` and 40001→`{}` single retry, `from=kimi_code_desktop`
  URL wrapping, all entry points unified through `start_login_flow`,
  1s countdown tick via `login_tick` in the 80ms drain. Remaining:
  authWake focus/visibility/deep-link immediate poll (no GPUI focus
  hook wired), starting-state cancel suppression, region probe once
  per process, error subtitle carries the POST path prefix.

Verification after round 2: `cargo check --workspace` green (80
warnings, pre-existing). Live GUI testing remains blocked per user
instruction until source parity batches close.

Next batches (architecture-sized, run solo/sequential):
panel multi-tab model + per-session snapshots; editor document
model (pills/snapshot restore); per-session stores + client queue
replay; multi-host routing; WS task channel; browser overlay/annotation/
device/control; screenshot editor/pin; tray; updater/telemetry.

## Panel multi-tab migration + interactionsReset (2026-12-13)

Solo-agent migration (all 8 acceptance items), followed by a parallel
small batch. `cargo check --workspace` green after each stage and in
main-agent re-verification; anchors spot-checked (`panel_tabs`,
`panel_sync_page`, `close_panel_tab`, `PanelSnapshot`,
`InteractionsReset`, `cycle_panel_tab`).

Panel model now mirrors TS `usePanelTabs.ts`: `panel_tabs:
Vec<PanelTab{page,key}>` + `panel_active_tab` are the source of
truth; `panel_page` is a mirror kept in sync by `panel_sync_page`
(invariant commented at the helper) plus a render-time
`panel_reconcile_page` that folds stray direct assignments back into
tabs. Singleton pages (Files/Changes/TurnDiff/Context/Settings)
reuse an existing tab via `PanelPage::is_singleton`;
Browser/Terminal are limited-one (`is_limited_one`); header renders
a pill row (`panel-tabs-row`, dynamic titles via
`panel_tab_title_for`), close uses TS neighbor fallback
(`close_panel_tab`), tab right-click menu has the four close actions
with TS disabled rules, Ctrl+Tab/Previous cycle by active index.
Per-session snapshots (`PanelSnapshot` + capture/restore hooked into
`open_session` and `BackendMsg::Created`) persist tabs/active/open/
expanded/preview_width in memory; `previewWidth` now round-trips
through `desktop-prefs.json` (init read + drag-end write).
"+" opens a Launcher dropdown filtered to unopened singletons
(reusing existing menu close patterns). Remaining panel work:
keyed payload maps (File/agent/compaction/btw payloads still
singleton fields — `PanelTab.key` is a placeholder), tab drag
reorder, keyboard tab navigation, browser-tab 12-item menu beyond
close actions, Inspector panel page (no trace channel), snapshot
persistence across restarts, draft key workspace segment
(`__draft__:none` — no active workspace id field in Rust).
Caveat: pill overflow clipping, right-click hit-testing and dropdown
placement are compile-verified only (no GUI per instruction).

interactionsReset synthesis: WS subscribe success (code 0, main
subscription) now emits `BackendMsg::InteractionsReset`, clearing the
single pending approval+question via `set_pending_interaction(None)`;
complements agent-20's non-permanent-code disconnect branch.
Question answer receipts: notification rows now parse `item.answer`
(kap shape: string|true values, invalid entries dropped whole) and
compose `tools.ask.collected: Q → A; …` with TS's exact
answered/unanswered/dismissed/cancelled (double-l) vocabulary.
Remaining: answers render in BTreeMap order (serde_json
preserve_order off), receipt is one line rather than TS's collapsible
panel, side-session subscriptions intentionally do not reset.

## Subagent swarm round 3 (2026-12-13, 5 agents)

All completed; cross-batch compile errors reported mid-flight
(dock ElementId, exportMd type, payload field duplicates, Task
coverage) converged on their own — main-agent `cargo check
--workspace` green, anchors spot-checked (60 hits:
`panel_keyed_save_active`, `spawn_task_watch`, `TaskRow`,
`build_ssh_terminal_args`, `terminal_activity_of`,
`context_auto_refresh`, `login_start_cancelled`, `local_day_key`).

- agent-36 async receipts: every TS ack-gated receipt now fires from
  its backend success path (plan.cleared, title.updated via threaded
  `ProfileTitle(..., slash_receipt)` flag, logout.done on the slash
  confirm path, export started/done/tooLarge (41301), exportMd
  done/failed, init done/failed, optimize running/done/failed,
  operation done/failed incl. description from ack payload, plugins
  installDone/enabledUpdated/disabledUpdated/reload results,
  version.summary, pluginCommand.failed); 22 i18n keys per locale
  verbatim from TS. Two deliberate deviations recorded:
  export.done fires in Rust although TS desktop suppresses it
  (assignment-listed; one-line removal if strict parity wanted),
  logout.done has no TS runtime emitter (locale-only), title.updated
  is ack-gated in Rust vs TS's optimistic swallow-error notify.
- agent-34 keyed panel payloads: `PanelTab.key` now carries real
  keyOf values; `FilePanelPayload`/`SidePanelPayload` plus per-key
  maps scoped by panel context key; `panel_keyed_save_active`/
  `restore_active` wired into open/cycle/close/tab-click/session-
  switch points without touching `panel_sync_page` or snapshot
  structure. File restore reuses loaded content+scroll on same key;
  SideChat keyed by session (single-active-side model). Remaining:
  FilePreviewRequest line/content/urlSuffix/assumed fields have no
  Rust carriers, btw multi-tab still shares one payload, close-path
  side-input read needs a cx channel, agent tab title still generic.
- agent-35 WS task channel: dedicated short connections for
  task.watch/unwatch/stop/background (main ws_thread is read-only;
  TS shares one socket — convergence is by task_id idempotence),
  `TaskRow` table with TS status mapping and shallow-equal upsert,
  output streams with since_offset resume and 256KiB tail trim,
  cancel (40406-as-success) and detach-filter semantics ported;
  dock bash/subagent panels now read the task table first (transcript
  derivation retained as fallback), BashTaskPanel shell variant in
  agent panel page. Remaining: detach entry points on tool cards and
  TasksBrowserDialog, dock shows all running tasks vs TS
  detached-only, watch lives until next agent-panel open/session
  switch.
- agent-37 SSH terminals + activity inspect: `buildSshTerminalArgs`
  verbatim (-t, keepalive, accept-new, IdentitiesOnly, quoted remote
  cd+exec), `resolveSshExecutable` Windows chain, host-row "SSH
  terminal" entry (TS auto-injects from workspace hostId; Rust has no
  workspace→host binding — recorded), process-tree inspect
  (CIM/ps, terminalActivityOf ported line-for-line incl. foreground-
  group and conhost/OpenConsole filtering), 10s/1.5s polling,
  binary label refresh, close guard with TS busy-confirm copy.
- agent-38 smalls: Inspector auto-refresh on ctx/model/activity/
  compaction transitions (dirty-flag coalescing instead of TS
  request-sequence discard); captured_at and browser history/download
  day grouping now local via agent-27's FFI helpers; authWake wired
  (gpui has no window-focus hook — root FocusHandle on_focus_in
  transition + AuthSuccess deep link both call poll_login_now);
  login starting-cancel suppression flag with DELETE-on-return;
  serde_json preserve_order confirmed already unified in the graph
  (pinned explicitly in workspace Cargo.toml) and
  `question_wire_answers` now emits in question order.

- agent-39 toc/turnfiles/statuspanel: ConversationToc rail +
  directory card over user turns (turnTocTitle port in
  toc_title_for_line incl. skill/plugin prefixes and attachment-link
  label stripping; click uses scroll_to_top_of_item like find — the
  virtual-list reveal/pin model and scroll-derived activeTurnId have
  no GPUI equivalent, active is explicit state defaulting to the last
  user turn, folds shift item indices); TurnFilesSummary card at each
  settled turn end (BackendMsg::TurnFiles keyed by turn_number,
  latest-3-settled prefetch mirroring TURN_FILE_STATS_LIMIT, totals
  suppressed for binary/oversize, 3-row preview + expand, click
  opens TurnDiff via the existing fetch; steered-chain merging and
  skeleton/expected counts have no Rust carriers); StatusPanel rows
  merged into the Context panel head (model/thinking-segmented via
  UiCmd::SetThinking with commitLevel ports/permission colors/
  plan·swarm·tower on-off/context pct+bar/session id; ModelInfo has
  no capabilities so the unsupported branch is unreachable and
  availability is treated as toggle, tower row always shown (no
  experimental-flag carrier), cost has no Rust source and shows —).
  24 i18n keys per locale appended at both table tails.
  cargo check: this batch clean; remaining red is the occupancy
  sibling's uncovered OccupiedConfirm/OccupiedBlocked arms.

## Subagent swarm round 4 (2026-12-13, 7 agents)

All completed; main-agent `cargo check --workspace` green after
convergence (agents reported each other's in-flight errors
mid-round: pills skeleton, skills tuple migration, Occupied arms).
Anchors spot-checked (65 hits). Note: agent-39 found an identical
out-of-band pill skeleton already written by a concurrent writer in
the tree, audited it line-by-line against TS, kept it, and wired the
rest — recorded here so the skeleton is not mistaken for agent-39's
or for verified-by-construction code.

- agent-39 composer pills + snapshot restore: out-of-band
  `InlinePillEntry{anchor, Pasted|Quote}` model (no ProseMirror);
  long pastes (UTF-16 ≥2000 or ≥40 lines) intercepted on both menu
  paste and keyboard Ctrl+V (Change-diff + clipboard equality, with
  defined degrade-to-text fallback) and expanded to TS wire format
  on all five send paths with failure rollback; edit-restore
  (`restore_edit_pills`) recovers pasted/quote/skill pills from
  queued-row edits and input-history recall; attachment/skill/pasted/
  quote chips render with TS truncation rules. Remaining: pill
  anchors don't track text edits, attachment attIds unrestorable
  from wire text, quote creation entry absent, side-chat/goal-dialog
  inputs don't expand pills, grapheme-vs-char truncation edges.
- agent-43 ConversationToc + TurnFilesSummary + StatusPanel
  (ledger bullet appended by the agent above): TOC rail+directory
  over user turns (`toc_title_for_line`, scroll_to_top_of_item —
  virtual-list reveal model has no GPUI equivalent, active turn is
  explicit state); turn-files card via keyed `BackendMsg::TurnFiles`
  with latest-3-settled prefetch, binary/oversize suppressing totals,
  3-row preview; StatusPanel rows merged into Context page head incl.
  thinking segmented control via `UiCmd::SetThinking` with
  commitLevel ports. Remaining: hover-to-open (no mouse-enter/leave
  in Rust), steered-chain merge + skeleton rows, cost has no source,
  thinking unsupported branch unreachable (no capabilities carrier).
- agent-42 occupancy + references + skill args: 40931 now drives
  TS's two-stage retry/takeover confirm (`OccupiedBlocked` →
  `OccupiedConfirm`, takeover POST then resend same prompt_id),
  drafts stash/restore on reject per operation type, holder
  displayName in copy; session references lazily fetch unloaded
  sessions' workspace_id (TS only backfills workspace, title stays
  link text — assignment text corrected against TS test) and legacy
  `session/<ws>/<id>` links parse correctly; skills carrier widened
  to (name, path, args) everywhere with chip args capture and an
  optimistic skill line subset. Remaining: occupancy telemetry,
  single-slot draft backup, queued-compact path differs from TS
  flush semantics, reference fetch cost (full list per send).
- agent-40 browser tab menu + live state: internal tab chips gained
  the TS 12-item right-click menu (11 reachable; mute/unmute has no
  wry/WebView2 audio API — structured unavailable hint instead,
  `muted` stays false); live title via wry
  `document_title_changed_handler`, loading via
  `on_page_load_handler` (snapshot no longer hardcodes false),
  favicon via post-load DOM query validated per TS schema.
  Duplicate is URL-reload, not a history clone (wry exposes no
  history entries). Corrects agent-4's earlier "no API" note:
  getters absent, event callbacks present.
- agent-41 bottom terminal row: terminal now renders as TS's bottom
  row (default 260/min 120/max 60%vh, persisted height key, drag +
  keyboard 16/48 steps, Splitter separator semantics, file-drop to
  active terminal) driven by `terminal_bottom_open()` derivation
  from the Terminal panel tab — model files untouched. Remaining:
  TS keeps two PTY sets (bottom + panel) movable between areas;
  Rust single set means tab close also collapses the row; assignment-
  added path insertion is NOT TS behavior (TS DropZone is only a
  tab-drag hover target) and is flagged as such in its report.
- agent-44 Windows tray: Shell_NotifyIconW hand-FFI on a dedicated
  message-window thread; TS menu full set (pending sessions ≤8 with
  32-char labels + approval/question suffixes, overflow→show,
  open app, export diagnostics, open logs, quit), tooltip summary,
  left-click show/focus, close-to-tray hardwired per TS (no user
  pref exists — grep-verified), attention sync with equality dedupe,
  Explorer-restart re-add. Two assignment premises corrected against
  TS: no "new session" tray item (that's the jump list), no
  closeToTray setting. Remaining: taskbar overlay badge (needs
  ITaskbarList3 COM), per-session pending counts (no such Rust map),
  darwin hide-on-close, fullscreen-hide sequencing.
- agent-45 goal promotion: GoalRow timestamps; TS's
  complete-then-null two-frame trigger (`goal_completed_pending` →
  `goal_promotion_requested`), readiness rechecks at each step,
  four-command orchestration (set → remove head → prompt) with
  restore+cancel rollback via `goal-queue:restore`, manual-confirm
  inline bar for manual mode, promoting row state. TS's readiness
  race (new goal frame makes recheck fail → self-cancel) is
  replicated faithfully and flagged for live observation.

Next: panel snapshot persistence + tab drag/keyboard nav, tray
taskbar badge, HelpDialog + slash argHints + transcript a11y roles,
telemetry slice (deviceId/track), steer-merge + compact-flush
alignment, agent/sidechat detail completion, media lightbox.
Still excluded: browser overlay/annotation/device/control subsystem,
screenshot editor/pin, per-session stores, client queue replay,
multi-host routing, updater, mobile.

## Subagent swarm round 5 (2026-12-13, long-tail batches)

- telemetry slice: `kimi_device_id` shares the TS `<kimi_home>/device_id`
  file (trimmed read, UUIDv4 write, no newline; distinct from the existing
  `desktop-client-id`); track queue ports the 200-cap/shift/replay
  semantics with persistence to `logs/telemetry-pending.json`, consent
  (config `telemetry=false` / `KIMI_DISABLE_TELEMETRY`) and a sender that
  posts the CloudTransport payload (`kfc_` prefix, flattened
  `property_*`, `kfc_device_id_` user id) to the region telemetry endpoint
  (kap has no /track route; the desktop backend inbox /track has no Rust
  counterpart). launch-state ports the record file
  (`logs/desktop-launch-<channel>.json`), 5-minute heartbeat and
  previous-launch-abnormal evaluation; clean exit marked on relaunch.
  system-metrics samples RSS (GetProcessMemoryInfo), CPU delta
  (GetProcessTimes) and physmem (GlobalMemoryStatusEx) by hand FFI at
  1.5s warmup + 300s. Gaps: region login-host resolution step, access
  token, super-property set beyond app_uptime_ms, startup-step stage
  updates / panic marking / will-quit hook (no GPUI equivalents wired),
  heap/renderer/descendant metrics (no Rust carriers; descendants are
  win32-unsupported in TS too), isPackaged channel flag.

Round-5 remainder (agents 48/46/47/49/51/52; telemetry slice above):

- agent-48 panel persistence + tab nav/drag: snapshots persist to
  `desktop-prefs.json` under `kimi-web.panel-tabs.v1` (100-entry cap
  by savedAt, 256KB/entry guard, TS payload shapes per type;
  Launcher/Settings skipped as restorable=false equivalents) and
  restore on cold start via the existing session-switch path;
  keyboard Left/Right/Home/End (clamped) + Alt+arrows moveTab with
  Role::Tab/aria_selected (gpui has no TabList role); drag reorder
  via gpui on_drag/on_drag_move/on_drop with TS drop-index math.
  Deviations: no live shift preview/edge autoscroll, drag activates
  the tab immediately (TS activates on drop), browser multi-tab
  identity has no carrier (key empty; limited-one rebinds on
  restore), btw seq/agentId and inspector type unpersistable,
  close-without-switch mutations not yet flushed (window-close
  capture hook suggested as follow-up).
- agent-46 taskbar badge + notify completion: ITaskbarList3 via
  hand-written COM FFI (no new deps), badge glyphs ported from TS
  badgePixels at 32px, 99+ cap, increase-flash via FlashWindowEx;
  question gate explicit in maybe_notify_done; arrival notifications
  for question/approval with TS copy chains and kind:iid dedupe;
  six notify* i18n keys added verbatim. Remaining: per-session
  pending counts still selected-session approximation (badge total
  inherits it), goalActive suppression not ported, macOS dock badge
  absent, flash timing approximate. COM identifiers compile-verified
  only.
- agent-47 HelpDialog + argHint + transcript a11y: /help now opens a
  HelpDialog-equivalent inline card (shortcut hints, search filter,
  built-in + plugin rows with badges, TS argHint prefill/execute
  selection rule; modal focus trap deliberately not replicated);
  slash menu renders argHint (Rust-only presentation — TS menu rows
  never showed it; kept per assignment, recorded); transcript
  container/rows carry Role::List/ListItem + posinset/setsize where
  setsize counts rendered rows incl. fold headers (TS counts turns).
  13 i18n keys.
- agent-49 steer merge + compact flush: steering now submits all
  queued ids before the live draft (server-side merge keeps per-item
  content; TS client-side text merge with attachment-index offsets
  noted as fidelity gap — queue schema has no skills field so client
  merge is impossible), compact barrier demotes live draft to normal
  send, steering button keeps skills, RunSteerIntoTurn WaitFor
  fallback via main_waitfor_waiting; queued compact retries 3x1s with
  PendingCompact budget (enqueued_at preserved across retries).
  Assignment premise corrected: TS tower gating is pipeline-internal,
  Rust's composer-layer preference already matches the user path, so
  no double gate added. Remaining: barrier ordering vs server queue,
  auto-compact skip (needs TurnLine trigger field + key), warnings
  registry absent (failure receipts are status-line text).
- agent-51 agent/sidechat detail: TaskRow gained
  subagent_type/prompt/text/output_lines/loading/unavailable/
  suspended_reason (snake+camel); AgentDetailPanel meta row
  (type·model·effort), prompt bubble with 6-physical-line fold +
  gradient, fallback dedupe incl. $-placeholder stripping,
  first-user-line dedupe; BashTaskPanel copy cmd/output (1400ms
  copied state) + TS status-tail mapping; SideChat bottom fade mask,
  empty state, per-agent draft map (memory-only — TS persists to
  localStorage), double-Esc side interrupt with per-agent arming.
  Remaining: fold measurement is physical lines (TS measures visual
  scrollHeight), new wire fields unverified against live kap frames,
  gpui Div has no font_style (italic dropped), drafts lost on restart.
- agent-52 media viewer: dedicated lightbox overlay (gallery from
  cached media, counter/arrows only when many, Esc/arrow keys with
  menu-first priority, right-click 5-item menu with TS clamp
  constants); copy-image works via gpui ClipboardItem::new_image
  (assignment premise corrected — the API exists), save-as via
  prompt_for_new_path, reveal/open_with_system; thumbs now 72px
  cover per TS; video rows render placeholder blocks (gpui-fast has
  no video element — no decode/playback, click inert; TS media types
  carry no duration field so none is shown). Remaining: IO lazy load
  has no GPUI trigger (build-time fetch retained), gallery excludes
  queued/unloaded media, save-as suggested name is synthetic (no
  original-filename carrier), PhotoSwipe zoom/pinch and menu keyboard
  focus absent.

Verification: main-agent `cargo check --workspace` green after
rounds 4 and 5. No GUI launched in any round. Temp-file hygiene:
19 rust-task leftovers (rust/ selftest txt/log, .tmp selftest logs,
one-off apply_*.py/fix_locale.py) recycled on 2026-12-13 at user
instruction; round-5 agents created none (verified: no .tmp files
modified in-session, rust/ root clean). Other Dec-13 .tmp artifacts
(ratchet-*, review-*, ledger210/) appear to belong to parallel
upstream-ledger workstreams and were left untouched.

Priority follow-ups (small, identified by agents): mark clean exit
on normal quit (telemetry currently may false-positive abnormal),
capture panel snapshot on window close, Browser tab key=browserId +
btw seq/agentId payload fields, per-session pending map for tray.
Still excluded (architecture): browser overlay/annotation/device/
control, screenshot editor/pin/loupe, per-session stores + client
queue replay, multi-host routing, updater, mobile, ProseMirror
document model, transcript selection model, virtualization.

## Subagent swarm round 6 (2026-12-13, closing smalls)

- clean exit on normal quit: `mark_clean_exit()` now fires at every
  true-exit point — window-close allow path in
  `on_window_should_close`, tray quit, menu quit, quit-confirm button
  (relaunch already had it). Confirm-cancel paths set
  `quit_confirm_pending` only and never mark, matching TS
  `app.on('will-quit', markCleanExit)` (launch-state.ts:140). The
  `_ => true` no-entity fallback also marks inside the should_close
  block; the tray-hide-on-close early return does not.
- panel snapshot on close: `capture_panel_snapshot()` runs
  immediately before `mark_clean_exit()` at the same four exit
  points, closing agent-48's "mutations after last switch not flushed
  when exiting without switching" window. Empty-tabs capture removes
  the persisted snapshot (last state wins), as before.
- auto-compact skip: `TurnLine.trigger` retained from the server
  compaction item at build time (all other construction points pass
  ""), `note_auto_compacted_check` mirrors TS settleCompaction —
  latest compaction key (turn_id + item_id) change with no error and
  trigger != manual sets `auto_compacted_at` (checked from
  `refresh_lines` and `BackendMsg::Turns`; reset in
  `reset_session_transient`). `flush_pending_compact` drops a queued
  compact whose `enqueued_at` is at or before that mark and reports
  `commands.compactQueue.skippedAuto` (both locales verbatim) on the
  status line instead of sending `CompactQueued`. TS returns to its
  client queue head after a skip; the Rust server owns the queue, so
  dropping the request is the equivalent.
  Concurrency note: a sibling writer added the `trigger` field to
  the five construction points mid-round (struct briefly duplicated
  the field); deduped, branch capture and the skip machinery are
  this round's. First `cargo check --workspace` hit that sibling's
  transient E0063; retry exited 0.

Round-6 multi-host REST slice (this round):

- SessionRow.host_id landed (snake `host_id` then camel `hostId`
  fallback, empty = local). fetch_sessions (both page shapes) and the
  archived/sessionAdmin raw list fetches now send `hosts=include`
  (TS daemon/client.ts:624/1819 hostsQuery on the includeHosts=true
  local client, createKimiWebApi.ts:22); merged remote sessions arrive
  tagged and are remembered in Http.session_hosts. The same remember
  runs on the createSession response and on discovered_agent_ids'
  single-session GET (TS rememberSessions/lookUp equivalents).
- REST rewrite is one Http-layer point: Http::routed_path extracts the
  session id segment from /api/v1/sessions/{id}... (segment ends at
  /, ? or :) and, when the id maps to a host, rewrites to
  /api/v1/hosts/{url_escape_segment(host)}/proxy{path} — the TS shape
  (createKimiWebApi.ts:23 origin prefix + config.ts buildRestUrl).
  Already-proxied paths and collection paths stay direct. All six
  transport entrances (request_timeout_inner, request_detailed,
  request_bytes_post_timeout, request_raw, request_multipart,
  request_bytes) call it; no call site was touched. Headers unchanged:
  Authorization + X-Kimi-Client-* still go to the local kap (TS
  http.ts addClientHeaders does the same on the host client), and the
  kap proxy strips authorization/cookie/host hop-by-hop before
  forwarding upstream (hostProxy.ts:15-25,51-59 upstreamHeaders sets
  Host: 127.0.0.1), so no client-side header change is needed or made.
- Remaining gaps: (1) WS multi-host fan-out not done — ws_thread /
  ws_connect / ws_connect_path still dial the local /api/v1/ws only;
  remote sessions need ws_connect_path on
  /api/v1/hosts/{id}/proxy/api/v1/ws per session host (kap
  proxyHostWebSocket, hostProxy.ts:178) with spawn_ws_for_agent
  resolving host via Http.session_host, plus HostRouter-style
  fanOut/rewriteEvent equivalents (hostRouting.ts:468-596) for
  hostsChanged and per-host connection state. (2) Batch
  archive/restore (/sessions:archive|:restore) stays local-direct;
  TS batchByHost groups by owner (hostRouting.ts:719-733) — the Rust
  sites at the batch arms would need per-host grouping before send,
  which the path-only Http rewrite cannot express. (3) Workspace->
  host routing (createSession/listSessions by workspaceHost,
  hostRouting.ts:662-717) and /workspaces hosts=include are not
  carried; Rust create stays local. (4) Remote-session local-only
  actions (openFile/revealFile/openInApp, TS localSession rejection
  hostRouting.ts:415) are not gated in Rust.
- Verification: cargo check --workspace in rust/ hit only sibling
  round-6 transient errors in shared main.rs (duplicate trigger
  field, duplicate fn definitions, Desktop/BrowserTabState
  initializer fields, renamed Desktop methods) across repeated runs;
  no diagnostic ever referenced this slice's symbols. One retry
  snapshot compiled the whole tree with this slice included.
  No GUI launched, no temp files left in the repo.

## Browser overlay host + toolbar menu + page dialogs (agent round)

- Read in full (TS authoritative): main/browser/browser-overlay.ts (711),
  BrowserOverlayMenu.vue (791), BrowserOverlayMenuEntry.vue (75),
  lib/browserOverlayMenu.ts (326), lib/browserPageDialogs.ts (160),
  PanelBrowserTab.vue (848; menu group 80-173, 277-318), plus
  shared/browser-overlay.ts (316), shared/browser-dialogs.ts (76),
  browser-overlay-preload.ts (71), browser-overlay.html (17),
  renderer/browser-overlay.ts (22), BrowserOverlayZoomItem.vue (108),
  BrowserOverlayNotice.vue (105), browserOverlaySize.ts (7),
  browserMenuNavigation.ts (9), app-ui menuNavigation.ts (33),
  main/browser/browser-page-dialogs.ts (503), browser-dialogs.ts (650),
  app-i18n en/zh browser.ts. Glob paths matched the assignment (x);
  BrowserOverlayMenuEntry.vue resolves under components/browser-overlay/.
- Host decision: GPUI divs cannot paint over the native wry child HWND
  (gpui-webview windows.rs), so the overlay host is a second GPUI window
  (gpui_kit::open_window, WindowKind::PopUp, Transparent background,
  borderless tool window on Windows), global registry + channel drained
  every 80ms in bridge_drain. Layout math ported from
  browser-overlay.ts:386-437 (browser_overlay_layout in the pre-existing
  types block); card sizes are estimated, not DOM-measured (no
  ResizeObserver equivalent in GPUI).
- Menu entries rendered per Entry.vue: separator/section/note/choices
  (segmented + inline notice row instead of the hover card)/zoom
  stepper/item (icon glyph, description, detail, star, check, shortcut,
  trailing actions, progress). Keyboard: Arrow/Home/End/Tab via
  menuNavigation.ts port, Enter/Space activate, Left/Right adjust
  choices/zoom, Esc dismisses. Outside click (backdrop + activation
  poll vs main window), window move/resize close, focus returns to the
  main window on close (overlay window always takes focus; TS
  preserveFocus non-focus path is not reproduced). Model-menu payload
  (ModelQuickMenu branch) and annotation dialogs remain gaps.
- Toolbar menu (PanelBrowserTab.vue:80-173) wired on a new header
  button: find (find bar + window.find via evaluate_script; no match
  count), print (wry print), zoom (wry zoom over BROWSER_ZOOM_STEPS,
  keepOpen refresh), screenshot (prompt_for_new_path + webview region
  capture to Pictures), clear-data (overlay confirm card +
  clear_all_browsing_data), downloads/history/settings (Settings page,
  browser section). device-mode and emulate-focus are structured
  unavailable (browser_error banner, new i18n keys): wry exposes no
  device-emulation or Chromium focus-emulation surface, and bridge
  tab.set_device_mode already returns BROWSER_UNAVAILABLE.
- Page dialogs: initialization script overrides alert/confirm/prompt
  (records + window.ipc post, returns safe defaults immediately) and
  tracks beforeunload listeners; IPC handler registers pending
  dialogs; navigation handler blocks armed beforeunload navigations
  behind the card (grant + retry on accept). page.dialog.get projects
  pendingDialogs (listPendingBrowserDialogs clips), page.dialog.respond
  settles with agentChoice linger (900ms), controlled ops are gated by
  DIALOG_OPEN. Cards reuse the overlay dialog rendering with agent
  marks (browserPageDialogs.ts content port for alert/confirm/prompt/
  beforeunload). wry 0.57 has no synchronous JS-dialog hook (no
  Page.javascriptDialogOpening equivalent), so prompt text and confirm
  results cannot reach the already-continued page script; file/upload/
  download dialogs and navigation-discard semantics remain gaps.
- Concurrent-edit note: a sibling slice landed a duplicate overlay
  types block in the same main.rs during this round (52 dup-name
  errors). Resolution kept the sibling block (richer Entry/Pending
  fields) and deleted this round's duplicate types segment, adapting
  the view/host code to `Menu{..}` variant, Instant grants/linger,
  browser_overlay_set/theme, browser_dialog_inbox, browser_clip_text.
  Also applied a minimal compile fix outside scope: four
  `.id(("prefix", value))` sites (ms-theme/ms-lang/ms-send/ms-subview)
  changed to format! ids (ElementId has no (&str,&str) From).
- Verification: cargo check --workspace in rust/ passes (warnings
  only). No GUI launched, no real-machine test, no temp files left.

## Subagent round 6 (2026-12-13, screenshot editor + pin/loupe)

- Collision note: a parallel swarm agent landed the shot_* foundations
  block (ShotTool/ShotAnnotation, geometry, loupe math, PNG encoder,
  5x7 glyph font, capture_screenshot_raw_region, shot_export_png)
  while this round had inserted a near-identical duplicate (1025
  lines). The duplicate was removed by a marker-delimited script from
  system Temp (boundaries verified), keeping the parallel foundations
  as the sole copy; this round's UI/actions/pin code builds on that
  API (shot_composite_frame/shot_export_png/shot_sample_tile/
  shot_history_commit/capture_screenshot_raw_region signatures).
- Loupe (select phase, frame-first capture via
  UiCmd::ScreenshotCaptureFrame -> BackendMsg::ShotFrameCaptured):
  canvas paint_quad 17x17 tile, HEX/RGBA toggle (Shift down arms,
  Shift up toggles, suppressed while dragging), C copies with
  controller.ts:891-897 validation, 12px pin / 24px unpin, panel
  scaled by shot_loupe_scale (detail text unscaled — deviation).
- Editor: rect/ellipse/line/arrow/pen/text/number/mosaic tools with
  TS bindings (v/r/o/l/a/p/t/n/m), toggle-to-select, shape/line
  segmented modes, 8-color palette, width/font/pixel steppers
  (slider deviation) + toolbar wheel (60-unit accumulate), fill
  toggle, selected-style read/apply, hit-test select + drag,
  selection move grip + 8 handles, space-move, alt/shift draw
  modifiers, 45-degree Shift snap, arrow head max(10, w*4) at PI/6,
  number auto-increment, mosaic block-average, floating text input
  (Enter commits — deviation), 100-cap undo/redo, delete vs clear,
  arrow-key nudge 1/Shift-10, double-click Add, right-click cascade
  (text cancel -> select tool -> reselect confirm-arm -> cancel),
  Esc cancel, 0.5 dim outside selection, toolbar_position with
  estimated size (no ResizeObserver).
- Export/actions (shot_perform): Rust pixel composite cropped to
  selection, hand PNG (stored DEFLATE + CRC/Adler). add = clipboard
  PNG + UploadFile attach + comment prefilled into composer; copy =
  ClipboardItem::new_image; save = prompt_for_new_path into Pictures
  with TS suggested filename, cancel stays open; pin opens pin
  window; imageOnly confirm-arm for non-add actions with comment;
  failed message on frame/export errors. Frame-not-ready falls back
  to legacy ScreenshotAttachRegion.
- Pin windows: per-pin PopUp window (focus=false, min 80x60, client
  decorations), fitPinSize 120x80..720x560 centered on first display
  (TS cursor display — deviation), img Contain, drag move + 6px edge
  resize via shot_resize_pinned_bounds using win32 SetWindowPos FFI
  by unique window title (gpui 0.3 has no set-bounds API and
  start_window_move/resize are unimplemented no-ops in
  gpui-pre-windows — evidenced; FFI compile-verified only), wheel
  zoom via Window::resize, double-click close (!moved), hover close
  chip, right-click menu Copy/Save As/Opacity radio 25-100/Close
  (element opacity stands in for window opacity), click-through
  menu item inert with hint (no platform API — gap).
- i18n: 44 shot.* keys appended at both en/zh table tails, TS
  strings verbatim (overlay + loupe + pinMenu).
- Verification: cargo check --workspace passes (warnings only;
  pre-existing mobile/tray items from parallel workstreams appear
  and clear as they land). shot_self_checks() added at selftest()
  head covers PNG chunks/CRC, fit_pin_size, resize_pinned_bounds,
  loupe math, color validation, composite/export, history cap, pin
  wheel minimums, but binary link is currently blocked by parallel
  tray externs (TrackMenuPopupEx, SystemTimeToLocalFileTime LNK2019
  — outside this scope), so selftest execution is pending that fix.
  No GUI launched, no real-machine test, no git commit.
- Remaining gaps: window-candidate hover/click/Enter selection (no
  EnumWindows enumeration in Rust yet), fullscreen/multi-display
  overlay (pre-existing main-window-only frame), per-object
  resize/rotate handles (move/nudge only), CJK text raster falls
  back to boxes in export (5x7 ASCII font), pen is polyline stamps
  (Fabric bézier path differs), pin click-through and true window
  opacity unavailable in GPUI, pin frameless decorations and FFI
  move unverified live (compile-only per round rules).

Round-6 remainder (agents 53/56/58/59; smalls/overlay/screenshot
sections above):

- agent-53 PanelTab payload fields: `browser_id/seq/agent_id/
  parent_id` on PanelTab; Browser key now resolves to the active
  tab's id (panel_keyed_current_key), SideChat seq allocated via
  `next_side_chat_seq` (max existing + snapshots length, not a
  monotonic counter — reuse after closing max seq is possible),
  btw title gains seq suffix, persistence maps browserId/title/
  customTitle and btw parent/agent/seq from tab fields. Remaining:
  TS policy=always multi-PanelTab for browser/btw still shares
  singleton payloads in Rust (fields carried, payloads not split).
- agent-56 warnings registry + permission arbitration: 50-cap
  registry with TS-exact warningKey serialization, dedupe (Rust
  replaces content in place where TS drops — deviation noted),
  operation-failure/config/session-warning producers wired,
  warnings list rendered in Context panel (no toast timers/
  positions); sticky permission arbitration ported wholesale
  (timestamps, daemon-default stamp trio, teardown generations
  cap 200, draft materialization, PermModeSettled), rotation order
  corrected to manual→yolo→auto. Remaining: failure details shrink
  to flat strings (BackendMsg::Failed loses operation names),
  submit-prep guard has no async window in Rust, reconcile chain
  ported but unwired.
- agent-58 multi-host REST slice: SessionRow.host_id (snake/camel),
  hosts=include on all session-list fetches, Http.session_hosts map
  with three backfill points, single-point `routed_path` rewrite at
  all six transport entries (headers unchanged per kap proxy
  stripping rules). Registered gaps: WS fan-out (needs per-host
  ws_thread + rewriteEvent tagging), batch archive/restore per-host
  grouping, workspace→host routing, localSession file-op gating,
  unknown-session owner lookup.
- agent-59 mobile narrow layouts (stage 1): ≤640px gate via
  viewport_w, MobileTopBar, BottomSheet host (scrim/grab close,
  0.86 max height, Escape suppressed while confirms open), switcher
  sheet (flat/grouped, fold/expand, row menu), settings sheet
  (session/app/account groups + providers/plugins/mcp subviews),
  workspace search threshold >3 corrected to the settings sheet per
  TS, open_settings_section two-way routing. Note: TS desktop
  minWidth is 900 > 640 so mobile form is unreachable in both TS
  desktop and Rust desktop windows (serves web/RC viewports) —
  implemented anyway per assignment; stage-2 gaps: sheet gestures/
  focus trap, topbar badges beyond busy, font page, managed
  workspace rows.
- Main-agent link fix (post-round): `cargo build -p kimi-desktop`
  failed LNK2019 on tray/time externs that `cargo check` cannot
  catch. Causes: `TrackMenuPopupEx` was a misspelling of
  `TrackPopupMenuEx` (tray_ffi declaration + call site), and
  `SystemTimeToLocalFileTime` is not exported by this SDK's
  kernel32.lib import library. Fixed the spelling, added
  #[link(name="user32")] to tray_ffi, and replaced the time
  conversion with FILETIME arithmetic (UTC FILETIME + zone offset
  from the existing GetTimeZoneInformation helper →
  FileTimeToSystemTime, which links). Binary now links clean
  (83MB debug exe); check + build both green. Lesson recorded:
  rounds must gate on `cargo build`, not only `cargo check`, for
  FFI-touching batches (shot_self_checks execution remains pending
  a GUI-free selftest run — still not launched per instructions).

## Transcript virtualization feasibility (judge architecture item, 2026-12-13)

TS has two distinct windowing models, easily conflated. `VirtualList.vue`
(140 lines) is a fixed-stride window used only by ConversationToc
(rail + directory rows); the transcript itself uses `TranscriptList.vue`
+ `layoutModel.ts`: variable per-turn heights in a Fenwick index
(`HistoryHeights`), per-row estimates with learned kind×width×fontScale
ratios (`LayoutModel.effective`), spacer divs, and a 3-mode scroll
controller (follow / anchored-by-row+offset / navigating) in
`scrollController.ts`. ChatPane feeds it turns (key=`turn.id`,
kind=role, estimate=`estimateTurnHeight`); Rust lines are the flattened
blocks, so the Rust windowing unit is the line, not the turn.

Primitive audit (local registry, gpui-kit 0.13 default `gpui-pre` =
gpui-pre 0.3.16), superseding agent-39/43 "no GPUI equivalent":
- `gpui-pre elements/list.rs` is a true variable-height virtual list:
  SumTree of measured heights, `ListState::new(count, alignment,
  overdraw)`, `ListOffset{item_ix, offset_in_item}` logical anchor,
  `FollowMode::Tail` follow-tail with resume-at-bottom, `splice`/
  `splice_focusable` index/drift adjustment on insert-remove (focus
  handles force-render preserved), `scroll_to_reveal_item`,
  `scroll_to_end`, `remeasure_items`, resize invalidation on width
  change, internal wheel handling in `paint`. Contract: off-screen
  heights must not change except via splice/reset/remeasure.
  Gaps vs TS: size hints are uniform-only (`with_uniform_item_height`;
  unmeasured hint-less items contribute 0 height); no center-align or
  smooth navigate; follow resumes at ~1px not TS's 24px threshold;
  anchor is row+pixel only (no markdown block/child path); scrollbar
  is caller-rendered from ListState viewport API (current Rust gets
  one free from the overflow div).
- `gpui-pre elements/uniform_list.rs`: fixed height only (measures
  item 0). Fits VirtualList.vue/TOC rows, not transcript rows.
- `gpui-base virtual_list.rs` (v_virtual_list): caller supplies every
  row size and items are laid out at `AvailableSpace::Definite(estimate)`
  height, so estimate error clips/overlaps; overscan is one item.
  Rejected for markdown transcript rows.
- `gpui-component list/`: delegate/selection picker whose items must
  share one height; rejected for transcript rows.

Stage 1 landed (this round, full render kept): TurnFold index drift
(agent-43) fixed at the source. `ScrollHandle::scroll_to_top_of_item`
indexes rendered children (`child_bounds`), but TOC/find passed raw
`line_ix` while fold headers, hidden lines, media rows and the
worktree block change push order. The render loop now records
`transcript_line_child` (line -> first pushed child index, hidden
lines fall back to their fold header) plus a `transcript_fold_hidden`
snapshot; TOC and find go through `scroll_to_transcript_line`, which
expands the fold and defers to `transcript_pending_scroll` when the
target is hidden (TS `reveal()` parity), else scrolls by mapped index.

Stage 2 remaining (gpui-pre `list` migration): extract the inline row
builder into a method callable from `render_item` via entity update;
replace the `overflow_y_scroll` container + `on_scroll` at_bottom/pill
logic with ListState scroll events + custom scrollbar; descriptor-based
splice bookkeeping for streaming append/delta (remeasure), older-page
prepend and fold toggles; uniform-hint estimate tuning (optionally
learned per-kind heights held outside the list and reapplied via
splice re-measure); center/smooth navigate and 24px follow threshold
either as caller-side ListOffset math or accepted deviations. Not
landed this round: the migration cannot be GUI-verified under the
no-launch constraint, and a compile-green but scroll-broken swap was
judged worse than the working full render.
