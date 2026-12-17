---
"@moonshot-ai/kimi-code": patch
---

Run oxlint once in `bun run lint`. The standalone type-aware oxlint run is gone; `scripts/checks/ratchet.mjs` now runs the single oxlint pass with `.oxlintrc.ratchet.json`, fails on any finding from a rule `.oxlintrc.json` enforces (and on an exit status that contradicts the report), and still compares frozen-rule findings per file with the ratchet baseline. It also rejects a ratchet config that weakens or disables a rule the main config enforces, sets a frozen rule to error, or leaves a nested oxlint config unread.
