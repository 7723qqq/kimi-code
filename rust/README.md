# rust/ — Rust desktop experiments

Untracked experiment area (not part of the shipped product build). Three crates:

| Path | What |
|---|---|
| `desktop/` | `kimi-desktop` — GPUI native frontend over the KAP backend (`gpui-kit`, `gpui-webview`, `portable-pty`, `alacritty_terminal`). Spawns `apps/desktop/build/backend/kimi-desktop-backend.exe` and talks REST/WS KAP to it. |
| `desktop-spike/` | `kimi-desktop-spike` — disposable GPUI feasibility spikes (virtual list, webview). |
| `port-conversation/` | `conversation-rs` — napi port of `packages/app-core/src/conversation/` (rust-anything generated). Excluded from the workspace; `desktop` depends on it as the single source for the reducer (`desktop/src/conversation.rs` re-exports it). |

Top level also holds migration analyses (`analyze-*.md`), a KAP guide snapshot
(`kap.md`), screenshots, and selftest logs from earlier runs.

## Build & verify

```bat
:: from the repo root; loads the VS toolchain then runs cargo in rust/
rust\build-spike.bat check --workspace
rust\build-spike.bat build -p kimi-desktop
rust\build-spike.bat check --manifest-path port-conversation\Cargo.toml
```

Environment:

- `KIMI_DESKTOP_BACKEND_EXE` — backend binary override (default: found by
  walking up from the exe / cwd to `apps/desktop/build/backend/...`).
- `KIMI_DESKTOP_WORKSPACE` — workspace root for new sessions.
- `KIMI_CODE_HOME` — Kimi home (`server.token` lives there).
- `KIMI_DESKTOP_SELFTEST_LOG` / `KIMI_DESKTOP_SELFTEST_WS_LOG` — run the
  built-in REST / WS selftest against a spawned backend and write the log.
- `KIMI_DESKTOP_FIXTURE_OPEN=1` plus `KIMI_DESKTOP_FIXTURE_{TERMINAL,FILES,BROWSER,CHANGES}=1`
  — open the first session with that panel preselected (screenshot aid).

Reducer parity: `port-conversation/cases.jsonl` (1245 recorded cases) replays
clean against both the TS reducer and the Rust port; the 16 entries in
`known-diffs.jsonl` are the documented unknown-frame-type `$undefined` marker.

## Alignment audit (2026-12-11)

Reviewed against current TS sources and KAP, then aligned:

Fixed: random `msg_<32hex>` prompt ids (was millisecond timestamps, KAP
40927 on collision); session creation resolves `workspace_id` via
`/workspaces` (was `workspace_root`-only, landing in the implicit bucket);
WS reconnect with backoff + resubscribe (was one-shot); transcript history
pagination via `before_ordinal`/`page_size=20` + `prependOlderPage` with
scroll-anchor adjustment (was latest-10-only); `turnResult` wired into the
failure-line projection; hardcoded `D:/kimi/kimi-code` paths removed;
reducer deduplicated to the port crate; Browser panel implemented
(gpui-webview address bar + back/forward); Changes panel implemented
(`git status --porcelain` list + per-file diff).

Second batch (same day): `:undo` of the last undoable turn with composer
refill; queued-prompt steer (`prompts:steer`) and abort
(`prompts/{id}:abort`) actions; attachment upload via `POST /files`
(multipart) with drag-and-drop onto the window, composer chips, and
image/video/file content parts; SideChat panel backed by a real `:btw`
side agent with its own WS subscription, turns view, send and close.

Later batches closed the remaining ledger in `ALIGNMENT.md`: multi-agent
subscribe/demux with agent tabs, direct steer + abort-current, undo
attachment refill, a full Settings panel (account, providers, MCP, plugins,
skills, workspaces/worktrees, hosts, remote control, capabilities, tools,
config, locale, health, superagent status/pause/resume), context panel
(goal queue, cron, spec, environment, children, import, feedback),
transcript media rendering, @ file mentions, slash commands, thinking
picker, plan-mode toggle, cross-session search, export/import, session
warnings, operations undo/redo, takeover, prediction chips, and backend
shutdown on quit. Remaining documented exceptions (see `ALIGNMENT.md`):
OS toast notifications, server-appearance session rating, host screenshot
capture, superagent deep listings (lock-blocking), and TS-web-only storage
bridges (ui-preferences/gui-store/client_configs).
