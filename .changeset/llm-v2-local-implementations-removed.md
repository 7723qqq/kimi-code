---
"@moonshot-ai/kimi-code": patch
---

Remove the engine's local per-protocol format/lower/contract implementations now that every base delegates to the core protocol pipeline: capability tables, wire contracts, extra-params types, reasoning-details normalization, and anthropic profile parsing all resolve to their single core counterparts. Core gains the responses stream-error classification (embedded status codes, auth and invalid-request non-retryable mapping) and malformed-event surfacing through onError; adapters normalize usage cache-read defaults at the sink boundary.
