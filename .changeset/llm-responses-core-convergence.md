---
"@moonshot-ai/kimi-code": patch
---

Converge the OpenAI Responses requester onto the core protocol pipeline: encoding, stream decode with done-event reconciliation, non-streaming replay, and error conversion now run through the single core implementation, with engine trait hooks applied as pipeline patches and usage normalized to the engine token shape at the adapter boundary.
