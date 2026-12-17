---
"kimi-code-app": patch
"@moonshot-ai/agent-core-v2": patch
"@moonshot-ai/kap-server": patch
"@moonshot-ai/klient": patch
---

Rename the session index project identifier across its types, checkpoint, and SQLite schema (rebuilding as a new schema-versioned `session-index-v5.sqlite` database while leaving older index files untouched) and rename the global sessions list, get, and active-count project fields in the klient contracts. Serve a previously published session index immediately at startup without waiting for database write locks or background reconciliation, warn when the server session index is not ready within its startup budget, retry transient I/O errors when opening the database, and add telemetry and logs for session index preparation, fallback reads, reconciliation, slow synchronous calls, lock contention, quarantine, and mirror overflow.
