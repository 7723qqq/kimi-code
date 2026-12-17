---
"@moonshot-ai/agent-core-v2": patch
"@moonshot-ai/kap-server": patch
"@moonshot-ai/kimi-code-sdk": patch
"@moonshot-ai/acp-server": patch
"@moonshot-ai/app-core": patch
"@moonshot-ai/app-client": patch
"@moonshot-ai/kimi-code": patch
---

Enforce the client visibility matrix across session and project lists: sessions and projects record the creating `client_kind` and `visibility` defaults, and each host view (desktop, cli, vscode, acp) filters session lists, workspace lists and session counts, worktree inventories, global WebSocket session/workspace events, SDK and ACP session lists, app sidebar views and CLI print `--continue` selection accordingly. Caller client kinds are forwarded across host fan-out and proxy requests so remote hosts filter and widen visibility for the upstream client, held worktree prompts keep the releasing caller's kind, and submitting a main-agent prompt or steer widens session and project visibility for the requesting client.
