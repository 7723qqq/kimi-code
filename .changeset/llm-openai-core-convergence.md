---
"@moonshot-ai/kimi-code": patch
---

Converge the OpenAI chat requester onto the core protocol pipeline: encoding, streaming decode, non-streaming replay, and error conversion now run through the single core implementation, with the engine trait hooks (thinking strategy, tool/message conversion, cache key, completion-token cap, params shaping) applied as pipeline patches. Think-history replay now falls back to medium effort for models without a family default, matching core.
