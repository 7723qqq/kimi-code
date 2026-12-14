---
"@moonshot-ai/kimi-code": patch
---

Converge the duplicated LLM capability tables and reasoning-details normalization onto single implementations in `@moonshot-ai/core`: Gemini generation 3+ and the GPT-5 family now resolve identically in both stacks (including `pdf_in` and provider-qualified model names), and the engine delegates to the core tables instead of keeping its own copies. Antigravity requests with `stream: false` now fail explicitly with a syntax error instead of silently streaming through the CLI bridge, and the unreachable misplaced core copy of the antigravity protocol is removed.
