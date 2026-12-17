---
"@moonshot-ai/agent-core-v2": patch
---

Complete upstream resume parity for tool-result notes and prompt-cache probing (#5868, #6058, #5858): live tool results keep their note as the last text part so restored, forked and compacted histories send byte-identical tool messages; interrupted and errored steps seal their open assistant and tool results into the wire and journal; compaction requests preserve tool-result notes; and the first turn request after a session is loaded reports its prompt cache probe with source `resume` and the gap since the agent's last recorded request. Add the resume-twin fixtures and the sixty-shape resume, btw-fork and compaction tests plus the usage resume probe tests.
