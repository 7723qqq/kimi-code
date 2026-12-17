---
"@moonshot-ai/agent-core-v2": patch
"@moonshot-ai/kap-server": patch
---

Keep session counts and pagination around a queued session correct when the session index mirror flushes while a read is in progress, stop the session index mirror from re-arming its flush after disposal, and run the kap-server unit tests against the session index read model by default.
