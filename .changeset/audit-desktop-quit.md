---
"kimi-code-app": patch
---

Fix quitting the desktop app leaving MCP servers and background commands spawned by the engine running. Desktop quit now waits up to 5 seconds for the backend to close and then force-kills the backend process tree (a synchronous `taskkill /T /F` on Windows, or a process-tree walk plus `SIGKILL` on POSIX), and the same sweep runs if the desktop process exits while the backend is still open.
