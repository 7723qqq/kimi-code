---
"@moonshot-ai/kimi-code": patch
"@moonshot-ai/kap-server": minor
"@moonshot-ai/agent-core-v2": minor
"kimi-code-app": patch
---

Show goal judge reviews while they run: the `goal.updated` event now carries judge phase updates (started/completed, mode, path, verdict), UpdateGoal streams a verification status into its tool card, and the terminal footer badge, desktop goal panel, and VS Code header surface the in-flight review and the latest rejected check-in reason. The KAP goal frame gains an additive optional `judge` field.
