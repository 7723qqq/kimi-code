---
'@moonshot-ai/agent-core-v2': patch
---

Import existing associative memory entries from the legacy MiniDb snapshot and WAL on first open, and close the shared SQLite store when the last session holding it is disposed.
