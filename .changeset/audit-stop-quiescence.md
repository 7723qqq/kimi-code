---
"@moonshot-ai/core": patch
"@moonshot-ai/agent-core-v2": patch
"@moonshot-ai/kap-server": patch
"@moonshot-ai/klient": patch
"@moonshot-ai/kimi-code-sdk": patch
"@moonshot-ai/kimi-code": patch
---

Fix stop and quiescence semantics: parked task notifications and pending reminders no longer block `/undo`, `/compact`, `:continue` or closing a side chat; a stop without a target cancels a prompt still waiting or starting; and a stop pressed right after sending cancels that prompt before its turn starts (TUI/ACP/SDK), with `session.cancel({ promptId })` and `prompt.submitted` / `prompt.aborted` visible to hosts.
