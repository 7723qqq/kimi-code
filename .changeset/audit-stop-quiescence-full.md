---
"@moonshot-ai/core": patch
"@moonshot-ai/agent-core-v2": patch
"@moonshot-ai/kap-server": patch
"@moonshot-ai/klient": patch
"@moonshot-ai/kimi-code-sdk": patch
"@moonshot-ai/kimi-code": patch
---

Port the full upstream loop hold contract: quiescence and history holds, scheduling gates, and quiesce-and-close live in the core loop actor, prompt admission and targetless stop route to waiting or starting prompts, and parked task notifications and reminders quiesce immediately for undo, compaction, and session close.
