import { buildZipBlob } from '../../utils/simpleZip';

export type ClientKind = 'claude_code' | 'cursor' | 'agents' | 'gemini_web' | 'other';

export const CLIENT_OPTIONS: {
  key: ClientKind;
  name: string;
  desc: string;
  defaultConnName: string;
  defaultAppName: string;
  mcpPath: string;
  skillPath: string;
  cmdPath: string;
}[] = [
  {
    key: 'claude_code',
    name: 'Claude Code',
    desc: '命令行 AI 编程助手（.mcp.json）',
    defaultConnName: 'Claude Code · 本机',
    defaultAppName: 'Claude Code',
    mcpPath: '.mcp.json',
    skillPath: '.claude/skills/mcp-server-box/SKILL.md',
    cmdPath: '.claude/commands/box.md',
  },
  {
    key: 'cursor',
    name: 'Cursor',
    desc: 'AI 代码编辑器（.cursor/mcp.json）',
    defaultConnName: 'Cursor · 我的电脑',
    defaultAppName: 'Cursor',
    mcpPath: '.cursor/mcp.json',
    skillPath: '.cursor/rules/mcp-server-box.mdc',
    cmdPath: '.cursor/commands/box.md',
  },
  {
    key: 'agents',
    name: 'Antigravity / Codex',
    desc: '遵循通用 .agents / HTTP MCP 规范的客户端',
    defaultConnName: 'Codex · 本机',
    defaultAppName: 'Codex',
    mcpPath: '.mcp.json',
    skillPath: '.agents/skills/mcp-server-box/SKILL.md',
    cmdPath: '.agents/workflows/box.md',
  },
  {
    key: 'gemini_web',
    name: 'Gemini 网页版',
    desc: '浏览器中的 AI，使用网页版连接（OAuth 2.1）',
    defaultConnName: 'Gemini 网页版',
    defaultAppName: 'Gemini 网页版',
    mcpPath: 'Custom Connector',
    skillPath: 'gemini-instructions.md',
    cmdPath: '',
  },
  {
    key: 'other',
    name: '其他客户端',
    desc: '自定义 App 与账号，支持通用 Streamable HTTP 或 OAuth 接入',
    defaultConnName: '自定义 AI 客户端',
    defaultAppName: '',
    mcpPath: '.mcp.json',
    skillPath: '.agents/skills/mcp-server-box/SKILL.md',
    cmdPath: '.agents/workflows/box.md',
  },
];

export function getClientMeta(kind: ClientKind) {
  return CLIENT_OPTIONS.find((c) => c.key === kind) || CLIENT_OPTIONS[0];
}

export function buildMcpConfigJson(kind: ClientKind, mcpUrl: string, tokenStr: string): string {
  const serverEntry =
    kind === 'cursor'
      ? {
          url: mcpUrl,
          headers: { Authorization: `Bearer ${tokenStr}` },
        }
      : {
          type: 'http',
          url: mcpUrl,
          headers: { Authorization: `Bearer ${tokenStr}` },
        };
  return JSON.stringify({ mcpServers: { 'mcp-server-box': serverEntry } }, null, 2);
}

export function buildSkillMarkdown(kind: ClientKind): string {
  const header =
    kind === 'cursor'
      ? `---\ndescription: "使用 MCP Box 访问本机项目文件夹、代码搜索、网络排查与桌面能力"\nalwaysApply: false\n---\n\n`
      : `---\nname: mcp-server-box\ndescription: "Operate authorized local/remote project folders, batch search/edits, and diagnostics via MCP Box."\n---\n\n`;
  return (
    header +
    `# MCP Box 协作规范

当用户要求查看、修改或排查本机项目时，优先调用 \`mcp-server-box\` 工具。

1. 先调用 \`workspace_list\` 获取最新的项目文件夹名称、别名、说明和读写状态。
2. 多文件调研优先使用 \`fs_quick_outline\`、\`fs_batch_search\` 与 \`fs_read_batch\`。
3. 修改代码优先使用 \`fs_patch\` 或 \`fs_apply_edits\`，每次改动均自动留档可撤销。
4. 若返回只读提示，提醒用户在侧栏底部打开「允许 AI 修改」开关后立即重试（无需重连）。
`
  );
}

export function buildCommandMarkdown(): string {
  return `使用 \`mcp-server-box\` 处理以下任务：$ARGUMENTS

1. 若提到具体项目名，先调用 \`workspace_list\` 确认最新文件夹标识与别名。
2. 优先使用批量搜索、批量读取与原子编辑工具。
3. 若被只读保护拦截，提醒用户打开侧栏底部的「允许 AI 修改」开关后重试。
`;
}

export function downloadAgentZip(kind: ClientKind, mcpUrl: string, tokenStr: string) {
  const meta = getClientMeta(kind);
  const entries: { path: string; content: string }[] = [];
  if (kind !== 'gemini_web') {
    entries.push({ path: meta.mcpPath, content: buildMcpConfigJson(kind, mcpUrl, tokenStr) });
  }
  entries.push({
    path: kind === 'gemini_web' ? 'gemini-instructions.md' : meta.skillPath,
    content: buildSkillMarkdown(kind),
  });
  if (kind !== 'gemini_web' && meta.cmdPath) {
    entries.push({ path: meta.cmdPath, content: buildCommandMarkdown() });
  }
  const blob = buildZipBlob(entries);
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `mcp-box-${kind}.zip`;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  URL.revokeObjectURL(url);
}
