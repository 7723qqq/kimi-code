---
'@moonshot-ai/core': patch
---

Collect Google GenAI HTTP response headers on streaming, non-streaming, and error paths, including errors raised while reading a stream, and extract `requestId` from the `x-request-id` header.
