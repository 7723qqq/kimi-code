---
"kimi-code-app": patch
"@moonshot-ai/kap-server": patch
---

Fix quitting the desktop app while a background command is still running sometimes reporting the command to the model as failed. When the desktop fallback stops the backend, the sidecar first closes its sessions so running tasks settle as killed and their `task.terminated` record is flushed without a task-failed turn, then disposes the engine and kills any tracked child processes; closing the server after the engine is disposed still drains the session index mirror, MCP OAuth and append-log services resolved at startup.
