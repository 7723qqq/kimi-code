---
"@moonshot-ai/kimi-code": patch
---

Converge the Anthropic requester onto the core protocol pipeline: encoding (thinking profiles, budget clamping, thinking-keep, cache breakpoints), stream decode, replay, and error conversion now run through the single core implementation, with engine trait hooks applied as pipeline patches (mergeHistory runs as a merge-turns pattern so cache annotation sees the final history). Core gains the OAuth bearer header branch and an accepted-image-mimes option; tool results now carry is_error through the core encoder.
