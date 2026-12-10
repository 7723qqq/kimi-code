---
'@moonshot-ai/agent-core-v2': patch
---

Limit full-resolution image reads by the provider's per-image inline limit (3.75 MB by default, 5 MB for Kimi), or by `[image] read_byte_budget` when that is configured higher, instead of by the read budget alone (256 KB by default). Default reads still compress to the read budget, and images over the limit still fail with the same error.
