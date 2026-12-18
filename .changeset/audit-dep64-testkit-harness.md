---
'@moonshot-ai/agent-core-v2': patch
'@moonshot-ai/core': patch
---

Port the upstream 2.10.0 prompt-cache ledger and provider request-acceptance checks into the testkit fake model, the resume-twin harness comparison (with auto close check, `expectResumeBreak` and `skipResumeCheck`), and the cache-check-optouts lint gate, adapted to this fork's bun:test harness. Stop rendering empty `tool_lifecycle` metadata parts as blank text in the OpenAI-compatible message lowerer while keeping them available to the Kimi `unload_tools` conversion.
