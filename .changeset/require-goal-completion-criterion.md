---
"@moonshot-ai/kimi-code": minor
"@moonshot-ai/agent-core-v2": minor
"@moonshot-ai/kap-server": minor
"@moonshot-ai/kimi-code-sdk": minor
---

Judge every goal ending independently. The runtime now evaluates the completion condition after every goal turn — using the goal's completion criterion when one was provided and the objective otherwise — so goals started from `/goal`, the desktop, headless runs, and the SDKs are judged too, not only model-created goals with a criterion. `UpdateGoal complete` and `UpdateGoal blocked` both submit to the judge first: a plain rejection keeps the goal active with the judge's reason, an impossible verdict blocks it, and an accepted completion verifies against the workspace through the independent `goal-verifier` subagent by default (disable with `KIMI_CODE_EXPERIMENTAL_GOAL_SUBAGENT_VERIFIER=0`). The optional `completionCriterion` is now also accepted by the SDK `createGoal` input, the KAP prompt/agent-config `goal_completion_criterion` fields, and a trailing `--done <criterion>` clause on `/goal` (including queued `next` goals) in the TUI, desktop, and headless runs.
