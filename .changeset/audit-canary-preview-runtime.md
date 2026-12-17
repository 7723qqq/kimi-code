---
"kimi-code-app": patch
"@moonshot-ai/app-i18n": patch
"@moonshot-ai/vite-preset": patch
---

Add Canary PR preview and the test environment switcher (#6054, #6068, #6080). Canary builds can stage, verify and boot a PR preview bundle published to pkg.pr.new, roll back automatically on crash loops, incompatible hosts or missing bundles, and expose PR preview state through the debug menu; the canary entry also adds a `kimi-code-canary://pr-preview` deep link, an isolated Windows protocol registration and an `installer-canary.nsh` include. The desktop environment switcher now stores and edits test-environment overrides as JSON, reports validation errors and switches between Production and the test environment from the debug menu capsule. The pkg.pr.new workflow builds and stages the desktop preview package, native helpers when `apps/desktop/native` changes, and per-platform Bun backend executables for all shipped desktop targets (darwin-arm64, darwin-x64, win32-x64, linux-x64); the build embeds a host-compatibility fingerprint and honors `KIMI_BUILD_COMMIT_SHA`, and active previews resolve the bundled backend executable instead of the host backend.
