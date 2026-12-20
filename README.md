# mcp-server-box

跨平台单文件二进制 HTTP MCP 服务端（Rust + 嵌入式 React / Ant Design 5 管理控制台 + SQLite 审计与快照存储），让远端与本地 AI 客户端（Google Gemini、Claude Desktop、Claude Code、Cursor、VS Code Copilot 等）在严格安全边界内高效操控本机或服务器。

## 核心架构（v0.20.0）

### 一、核心能力（Core）
- **权限与安全加固（Permissions & Crypto）**
  - **强密钥派生与双因素认证（TOTP 2FA）**：管理员密码采用 **PBKDF2-HMAC-SHA256（600,000 次迭代 + 16 字节随机盐）** 并兼容旧 SHA-256 登录自动无感迁移；支持 RFC 6238 TOTP 2FA（Fail-Closed + 单次时间步防重放 + `.master.key` 认证加密落盘）；`mcp-server-box reset-password` 可一键重置密码与 2FA。
  - **防爆破与限流**：管理员登录与 OAuth 授权入口均接入同 IP 连续失败 5 次自动锁定 15 分钟（HTTP 429）；支持单令牌每分钟请求上限（滑动窗口 RPM 限流，覆盖 `/mcp`、`/mcp/g/{group}` 与 `/api/openapi/*`）。
  - **多凭证与 OAuth 2.1**：支持 Bearer Token（常量时间比对）、OAuth 2.1（PKCE + 令牌轮换宽限期 + TOTP 校验）、LAN IP 白名单、全局只读/读写模式与一键急停（Kill Switch）。
  - **一键同步本机客户端配置**：自动检测 Claude Desktop、Cursor、Claude Code、VS Code 配置文件，写入前自动时间戳备份，安全合并配置项。
  - **运行时出参脱敏（Secret / PII Redaction）**：统一在内置工具、外部插件、上游 MCP、MCP Resources 与 OpenAPI 出口拦截，自动掩码 AWS/GitHub/OpenAI/Anthropic/Slack/Google Key、PEM 私钥、`.env` 凭据与可选 PII，支持自定义正则与白名单。
  - **高危操作实时人工审批（HITL Approval）**：命中高危工具或危险关键词时挂起调用，支持 **Windows 原生桌面托盘弹窗通知**（环境变量隔离传参 + 节流）与 **远端 Webhook 告警**（兼容飞书 / 钉钉 / 企业微信 / Slack），Web 控制台顶部全局横幅一键「放行本次 / 本会话放行 / 拒绝」（超时自动拒绝；只读内置工具免误伤）。
  - **MCP Resources 原生只读上下文**：内置 `mcpbox://workspaces`、`mcpbox://workspace/{name}/tasks`、`mcpbox://audits/recent`（严格按 Token 与工作区白名单隔离并经出参脱敏），客户端可零工具调用开销按需读取。
  - **虚拟工具分组端点（Tool Groups）与 3 元工具懒加载**：通过 `/mcp/g/{group}` 或 `/mcp?group={group}` 按场景拆分工具子集（排除优先）；开启 `lazy_mode` 后仅暴露 `mcp_tool_list` / `mcp_tool_schema` / `mcp_tool_invoke` 三个元工具，大幅节省 LLM 上下文 Token。
  - **外部工具 SHA-256 哈希钉扎（防 Rug-Pull）**：首次加载外部插件与上游 MCP 工具时自动钉扎描述与 Schema 哈希，检测到静默篡改立即隔离阻断并在控制台展示差异供人工复核。
  - **上游 MCP 代理**：支持纳管外部 `stdio` / `Streamable HTTP` MCP Server，空闲 `stdio` 进程 15 分钟自动休眠释放内存。
- **项目与代码操控（Projects）**
  - 工作区路径沙箱（RO/RW 独立授权）、单文件/批量写入自动 SQLite 快照与一键回滚。
  - **二进制文件与图片资产双向传输**：
    - `fs_create_transfer_url`：生成短时效（30~900s）、一次性/限次 HMAC 签名下载/上传 URL（`/api/transfer/download`、`/api/transfer/upload`），零 LLM Token 消耗，不泄露主 Bearer Token，支持单文件体积上限、扩展名白名单、SHA-256 校验与覆盖快照。
    - `fs_write_binary`：纯 MCP 协议分片 base64 二进制原子写入（`.part` 暂存 + `finalize` 时 SHA-256 校验与原子替换）。
    - `fs_extract_zip`：安全解压工作区 `.zip` 压缩包（内置 Zip Slip、符号链接、文件数与解压炸弹总字节防护）。
    - `fs_read_image`：在返回 MCP image 内容块的同时附带 `width`、`height`、`format`、`color_mode`、`size_bytes`、`sha256` 完整元信息。
  - `fs_patch` 支持多 hunk 原子编辑、失败行号+字符级 Diff 诊断及 `fuzzy=true` 高置信度模糊回退。
  - 内置 Git Worktree 并发隔离、持久交互式终端（`term_open`/`term_send`/`term_close`）、受控 Shell 与后台进程池、Windows UIA 桌面自动化（含隐私应用遮罩与密码框保护）。
- **任务与记录（Tasks & Records）**
  - 项目级 Markdown 任务看板（`<workspace>/.mcp-server-box/tasks/T-NNN.md`）。
  - 实时活动审计流、远端对话归档（`agent_log`）、一键导出 **CSV / JSONL (SIEM)** 审计日志。
- **运维体检（Doctor）**：支持 CLI `mcp-server-box doctor` 与 Web 控制台「系统设置 → 关于」一键环境体检。

### 二、Magpie 兼容插件体系（Plugins Hub）
完全兼容 [`yetone/magpie`](https://github.com/yetone/magpie) 插件规范（`plugins.json`、`plugins/`、`plugin-auth.json`、`magpie.page` 严格沙箱 iframe + `bridge.js`、`magpie-community/plugins` 插件市场及 OpenCode `tool` 钩子桥接），同时支持将本机独立页面插件（`plugins/mcpbox-page-usage`、`plugins/mcpbox-page-quick-phrases`）直接放进 Magpie 使用。

内置 6 个可按需开关的插件：
1. **`builtin:ai-chat`（AI 聊天）**：三栏工作台、SSE 流式对话与工具审批。
2. **`builtin:sessions-usage`（会话与用量）**：多模型调用会话、Token 与缓存命中率统计。
3. **`builtin:magpie-gateway`（Magpie 网关）**：接入本机 Magpie 多模型路由（控制 `model_list` / `model_ask` / `session_list`）。
4. **`builtin:quick-phrases`（常用短语）**：Windows 全局快捷键呼出悬浮短语选择器。
5. **`builtin:tunnel`（内网穿透）**：内嵌 `tunnel-gui` 边车管理公网 HTTPS 隧道。
6. **`builtin:protocol-bridge`（协议桥接网关）**：
   - **MCP → OpenAPI 3.1 REST**：自动映射已授权工具为标准 REST 接口并提供零外部依赖的 `/api/openapi/docs` 交互调试页（支持 Open WebUI / Dify / n8n / 苹果快捷指令）。
   - **REST API → MCP**：零代码声明外部/内网 HTTP 接口，以 `rest__<id>` 暴露给 AI，内置 3 个一键测试案例与在线实时测试器，并带 `? 使用场景流程图` 说明。

## 快速开始

```bash
# 1. 初始化默认配置、管理员密码与首个 MCP Bearer Token
./mcp-server-box init --config config.toml --workspace /path/to/project

# 2. 启动服务端（默认仅监听 127.0.0.1:8787；Windows 可加 --tray --open）
./mcp-server-box run --config config.toml

# 3. 环境健康体检
./mcp-server-box doctor --config config.toml

# 4. 隔离开发/测试实例（独立端口 18787+ 与数据目录，不干扰生产）
./mcp-server-box dev

# 5. 注册/卸载系统服务（Linux systemd / Windows Service）
./mcp-server-box service install --config config.toml
./mcp-server-box service uninstall
```

## 端点说明
- **MCP Streamable HTTP（全量）**：`http://127.0.0.1:8787/mcp`（携带 `Authorization: Bearer <MCP_TOKEN>`）
- **MCP 虚拟工具分组**：`http://127.0.0.1:8787/mcp/g/<group_id>`（或 `/mcp?group=<group_id>`）
- **OpenAPI 3.1 桥接**：`http://127.0.0.1:8787/api/openapi/openapi.json` 与交互调试页 `http://127.0.0.1:8787/api/openapi/docs`
- **嵌入式 Web 控制台**：`http://127.0.0.1:8787/`（使用管理员密码登录，与 MCP Token 严格隔离）
- **短时签名资产传输**：`GET /api/transfer/download` 与 `PUT|POST /api/transfer/upload`（通过 `fs_create_transfer_url` 签发，无需主 Bearer Token）
- **标准探针与离线预检**：`GET /healthz`、`GET /readyz` 及 `mcp-server-box check-config`

## 跨平台构建
- Linux 静态编译（musl）：`bash scripts/build-linux-musl.sh`
- Windows 独立可执行文件（MSVC）：`powershell -File scripts/build-windows.ps1`
- macOS 构建：`bash scripts/build-macos.sh`
- CI 自动构建：`.github/workflows/release.yml`
