---
"@moonshot-ai/kimi-code": patch
---

Fix Google AI Plan login failing out of the box with "GOOGLE_AI_PLAN_CLIENT_ID is not configured" by giving it the same published installed-client credential default as regular Google login (still overridable via GOOGLE_AI_PLAN_CLIENT_ID and GOOGLE_AI_PLAN_CLIENT_SECRET).
