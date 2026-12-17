---
"@moonshot-ai/agent-core-v2": patch
"@moonshot-ai/kimi-code-sdk": patch
---

Define the `experimental` config section's schema and TOML mapping, the beta master switch config key and its environment variable name in a module that registers nothing, so they can be imported without registering the config section or the flag service. The root entry still exports them, and the section and the service register at the same point as before. Legacy flat `[experimental]` keys normalize into both profile buckets, except the CLI-only `notify_user` key, which stays in the `cli` bucket.

The workspace-only `@moonshot-ai/kimi-code-sdk/lite` entry now loads without the agent engine: its error classes, image helpers, flags, config schema and event constants come from agent-core-v2 subpaths that register nothing, and `resolveConfigPath` / `resolveKimiHome` come from the side-effect-free home module. CLI and TUI modules that only need errors, logging, config or catalogs import from `/lite`, and the main entry still re-exports it, so its export surface is unchanged.
