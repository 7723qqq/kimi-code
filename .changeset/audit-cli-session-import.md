---
"kimi-code-app": patch
"@moonshot-ai/agent-core-v2": patch
"@moonshot-ai/kap-server": patch
---

Import Kimi Code CLI sessions into Desktop from the sidebar Projects list options menu, with directory-grouped search and cursor pagination over the session index. Desktop shows a one-time startup notice when CLI-created sessions are hidden, remembers its dismissal in server UI preferences, and offers `GET /api/v1/sessions:importable` plus `POST /api/v1/sessions:import` on the server; sessions without a prompt are excluded and the import widens only the selected sessions and their project visibility. The fork's existing Claude Code / Codex import endpoints move to `GET /api/v1/sessions:import-candidates` plus `POST /api/v1/sessions:import-external` (`KimiWebApi.importExternalSessions`) so `POST /api/v1/sessions:import` belongs to the upstream CLI session import API.
