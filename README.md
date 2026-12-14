# mcp-server-box

跨平台单文件二进制 HTTP MCP 服务端（内置 React + Ant Design 管理控制台与 SQLite 审计/快照存储），实现“智能在本地（Cursor / Claude Code），执行在远端”。

## 快速开始

```bash
# 1. 初始化默认配置、管理员密码与首个 MCP Bearer Token
./mcp-server-box init --config config.toml --workspace /path/to/project

# 2. 启动服务端（默认仅监听 127.0.0.1:8787）
./mcp-server-box run --config config.toml

# 3. 注册为系统服务（Linux systemd / Windows Service）
./mcp-server-box service install --config config.toml
./mcp-server-box service uninstall
```

## 端点说明
- **MCP Streamable HTTP**: `http://127.0.0.1:8787/mcp`（需携带 `Authorization: Bearer <MCP_TOKEN>`）
- **嵌入式 Web UI**: `http://127.0.0.1:8787/`（使用 `init` 生成的管理员密码登录，与 MCP Token 严格隔离）
- **实时审计 WebSocket**: `ws://127.0.0.1:8787/api/admin/ws?token=<ADMIN_SESSION_TOKEN>`

## 跨平台构建
- Linux 静态编译（musl）：`bash scripts/build-linux-musl.sh`
- Windows 独立可执行文件（MSVC）：`powershell -File scripts/build-windows.ps1`
- CI 自动构建：`.github/workflows/release.yml`
