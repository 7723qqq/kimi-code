---
"@moonshot-ai/kimi-code": patch
---

Converge the Google GenAI requester onto the core protocol pipeline: encoding, stream decode, abort racing, and error conversion now run through the single core implementation (with its listener-cleanup fix for aborted requests), with engine trait hooks applied as pipeline patches and Vertex project/location passed through core client options.
