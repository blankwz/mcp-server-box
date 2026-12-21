# Security Policy and Trust Model

`mcp-server-box` runs locally on your machine and exposes selected tools to AI assistants over HTTP (Streamable HTTP / Legacy SSE) or stdio. Understanding the trust boundary helps you operate it safely.

## Trust Model

1. **User-account permissions**: Tools execute locally under your current OS user account. The server can perform actions that your OS account is permitted to perform within configured workspace and command rules.
2. **Connected AI accounts are trusted callers**: Anyone who can drive a connected AI assistant (or holds an active Bearer / OAuth token) can invoke the tools granted to that token's policy profile. Protect both your AI assistant accounts and your `mcp-server-box` admin login with strong passwords and MFA/TOTP.
3. **Built-in restrictions are guardrails, not an OS sandbox**: Workspace roots, `.mcpignore`, command whitelists/blocklists, and sensitive window/site keyword blocklists significantly reduce accidental or unintended actions, but they are not a hard OS-level isolation boundary against a compromised client. For untrusted or experimental workloads, run inside a dedicated VM or container.
4. **Local-first, zero third-party relay**: Unlike hosted SaaS relays, `mcp-server-box` runs as a single local binary and connects directly via your own Cloudflare Tunnel or reverse proxy. Tool payloads and file contents do not pass through any third-party MCP relay server.
5. **You control exposure at all times**:
   - Toggle **Kill Switch (暂停所有 AI)** from the Web UI top bar or the Windows system tray to immediately block all MCP tool execution and terminate active processes/terminals.
   - Use **Revoke All Sessions (吊销全部活跃会话)** from the Web UI or Windows system tray to cancel all in-flight requests, clear active MCP/OAuth sessions, and disconnect all paired remote nodes.
   - Exit the `mcp-server-box` tray process to stop all access immediately.
6. **Verified device pairing and credential binding**: Remote multi-node agents (`mcp-server-box agent`) authenticate using OAuth 2.0 Device Authorization Flow (confirming the short pairing code in your browser matches your terminal). Saved credentials are bound to the exact Hub URL (refusing reuse across different hubs) and protected with Windows DPAPI (`CryptProtectData`) on Windows or `0600` permissions on POSIX systems.

## Reporting a Vulnerability

If you discover a security issue, please report it privately to the repository maintainer with reproduction steps rather than opening a public issue with exploit details.
