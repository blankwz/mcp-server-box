import React, { useMemo, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Checkbox,
  Col,
  Input,
  Radio,
  Row,
  Select,
  Space,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  CheckCircleOutlined,
  CopyOutlined,
  DownloadOutlined,
  FolderAddOutlined,
  RocketOutlined,
} from '@ant-design/icons';
import { TokenItem, WorkspaceItem, apiFetch } from '../api';
import { buildZipBlob } from '../utils/simpleZip';

interface Props {
  mcpUrl: string;
  tokens: TokenItem[];
  workspaces: WorkspaceItem[];
}

type AgentType = 'claude_code' | 'cursor' | 'agents' | 'gemini_web';

const AGENT_META: Record<
  AgentType,
  {
    name: string;
    mcpPath: string;
    skillPath: string;
    cmdPath: string;
    hint: string;
  }
> = {
  claude_code: {
    name: 'Claude Code',
    mcpPath: '.mcp.json',
    skillPath: '.claude/skills/mcp-server-box/SKILL.md',
    cmdPath: '.claude/commands/box.md',
    hint: '项目根目录或用户主目录（~）；放好后重启 Claude Code 即可使用 /box 与 Skill。',
  },
  cursor: {
    name: 'Cursor',
    mcpPath: '.cursor/mcp.json',
    skillPath: '.cursor/rules/mcp-server-box.mdc',
    cmdPath: '.cursor/commands/box.md',
    hint: '项目根目录或用户主目录（~）；Cursor 自动识别 .cursor/mcp.json 与 .cursor/rules/*.mdc。',
  },
  agents: {
    name: 'Antigravity / Codex / OpenCode（通用）',
    mcpPath: '.mcp.json',
    skillPath: '.agents/skills/mcp-server-box/SKILL.md',
    cmdPath: '.agents/workflows/box.md',
    hint: '遵循通用 .agents 规范，推荐导出到用户主目录（~）或具体项目根目录。',
  },
  gemini_web: {
    name: 'Gemini Web（OAuth 2.1 网页端）',
    mcpPath: '网页端 Custom Connector 填写 HTTPS URL + OAuth Client ID/Secret',
    skillPath: '粘贴到 Gemini Gem 自定义指令或对话开场',
    cmdPath: '无本地命令文件（直接自然语言指代工作空间别名）',
    hint: 'Gemini Web 无需本地 JSON，只需通过 OAuth 2.1 连接公网 HTTPS（推荐 zt-tunnel-gui）。',
  },
};

export const AgentExporterPanel: React.FC<Props> = ({ mcpUrl, tokens, workspaces }) => {
  const [agent, setAgent] = useState<AgentType>('claude_code');
  const [selectedTokenId, setSelectedTokenId] = useState<string | undefined>(undefined);
  const [targetDir, setTargetDir] = useState<string>('');
  const [includeMcp, setIncludeMcp] = useState(true);
  const [includeSkills, setIncludeSkills] = useState(true);
  const [includeCommand, setIncludeCommand] = useState(true);
  const [conflictMode, setConflictMode] = useState<'merge' | 'overwrite' | 'skip'>('merge');
  const [previewFiles, setPreviewFiles] = useState<{ kind: string; path: string; exists: boolean }[] | null>(
    null
  );
  const [exporting, setExporting] = useState(false);

  const usableTokens = tokens.filter((t) => !t.revoked && t.token);
  const pickedToken = usableTokens.find((t) => t.id === selectedTokenId) || usableTokens[0];
  const tokenStr = pickedToken?.token || '<YOUR_MCP_BEARER_TOKEN>';
  const meta = AGENT_META[agent];

  const mcpJsonContent = useMemo(() => {
    const serverEntry =
      agent === 'cursor'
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
  }, [agent, mcpUrl, tokenStr]);

  // Dynamic, workspace-agnostic SKILL.md / .mdc so it NEVER goes stale when workspaces change!
  const skillContent = useMemo(() => {
    const header =
      agent === 'cursor'
        ? `---\ndescription: "使用 mcp-server-box 远程/本机安全工具箱操作电脑、代码仓库、网络诊断与桌面控制"\nalwaysApply: false\n---\n\n`
        : `---\nname: mcp-server-box\ndescription: "Operate remote/local workspaces, batch file search/outline/edits, native net_probe, persistent terminal, and desktop control via mcp-server-box."\n---\n\n`;
    return (
      header +
      `# mcp-server-box 动态协作规范

当用户要求查看、修改、排查本机/远端项目，或诊断端口/网络/桌面状态时，优先调用 \`mcp-server-box\` MCP 工具。

## 1. 动态发现工作空间（不要硬编码猜测！）
- 工作空间会随时增删改。每当用户提到某个项目名或代称（如“XXX项目”），**必须先调用 \`workspace_list\`**（或参考 \`initialize\` 的实时说明）获取最新的工作空间标识 \`name\`、别名 \`aliases\`、项目说明 \`description\` 及 \`RO/RW\` 权限。
- 将匹配到的规范 \`name\`（或任意别名）传入 \`workspace\` 参数。

## 2. 高吞吐、低延迟工具链
- **摸清结构**：多文件调研优先 \`fs_quick_outline\`（最多 40 文件行号大纲）+ \`fs_batch_search\`（最多 20 查询并发）+ \`fs_read_batch\`（最多 10 文件）。
- **网络与端口排障**：优先使用原生只读 \`net_probe\`（DNS + 多端口 TCP 并发探测）与 \`env_ports\` / \`local_http_probe\`，无需手写临时脚本。
- **精准传参执行命令**：调用 \`shell_exec\` 时优先传 \`args: string[]\` 数组（避免 PowerShell 逗号拆词和引号转义坑）；超过 45 秒的长命令会自动转后台并返回 \`process_id\`，用 \`proc_logs(proc_id, wait_secs=45)\` 继续等待。
- **安全改文件**：优先用 \`fs_patch\` 或 \`fs_apply_edits\`（自动 EOL 归一化、单文件写锁、共享批次快照可回滚）。

## 3. 遇到只读模式拦截时的处理
- 若工具返回 \`READONLY_MODE\`，请直接提醒用户在控制台右上角将总闸一键切换至 **「开发写入」** 后立即重试（无需重连会话）。
`
    );
  }, [agent]);

  const commandContent = useMemo(
    () => `使用 \`mcp-server-box\` 处理以下任务：$ARGUMENTS

执行原则：
1. **先动态确认工作空间**：若任务提到项目/目录名称，先调用 \`workspace_list\` 匹配最新的工作空间标识、别名与说明，不要猜测或使用过时名称。
2. **优先批量与原生工具**：代码调研用 \`fs_quick_outline\` / \`fs_batch_search\` / \`fs_read_batch\`；网络连通性排查用 \`net_probe\`；多处代码修改用 \`fs_apply_edits\`；命令行执行优先使用 \`shell_exec(command, args=[...])\`。
3. **只读总闸提示**：若返回 \`READONLY_MODE\`，请提示我在管理控制台右上角切到「开发写入」后立即继续（无需重连）。
`,
    []
  );

  const handleCheckConflicts = async () => {
    if (!targetDir.trim()) {
      setPreviewFiles(null);
      return;
    }
    try {
      const res = await apiFetch<{ files: { kind: string; path: string; exists: boolean }[] }>(
        '/api/admin/export-agent-bundle',
        {
          method: 'POST',
          body: JSON.stringify({
            agent,
            target_dir: targetDir.trim(),
            include_mcp: includeMcp,
            include_skills: includeSkills,
            include_command: includeCommand,
            dry_run: true,
          }),
        }
      );
      setPreviewFiles(res.files);
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleDirectExport = async () => {
    if (!targetDir.trim()) {
      handleDownloadZip();
      return;
    }
    setExporting(true);
    try {
      const res = await apiFetch<{ files: { kind: string; path: string; action: string }[] }>(
        '/api/admin/export-agent-bundle',
        {
          method: 'POST',
          body: JSON.stringify({
            agent,
            target_dir: targetDir.trim(),
            mcp_json_content: mcpJsonContent,
            skill_content: skillContent,
            command_content: commandContent,
            include_mcp: includeMcp,
            include_skills: includeSkills,
            include_command: includeCommand,
            mcp_conflict_mode: conflictMode,
            dry_run: false,
          }),
        }
      );
      const summary = res.files.map((f) => `${f.path} [${f.action}]`).join('；');
      message.success(`导出成功：${summary}`);
      handleCheckConflicts();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setExporting(false);
    }
  };

  const handleDownloadZip = () => {
    const entries: { path: string; content: string }[] = [];
    if (includeMcp && agent !== 'gemini_web') {
      entries.push({ path: meta.mcpPath, content: mcpJsonContent });
    }
    if (includeSkills) {
      entries.push({
        path: agent === 'gemini_web' ? 'gemini-instructions.md' : meta.skillPath,
        content: skillContent,
      });
    }
    if (includeCommand && agent !== 'gemini_web') {
      entries.push({ path: meta.cmdPath, content: commandContent });
    }
    if (entries.length === 0) {
      message.warning('请至少勾选一项要导出的内容');
      return;
    }
    const blob = buildZipBlob(entries);
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `mcp-server-box-${agent}.zip`;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
    message.success(`已打包下载 mcp-server-box-${agent}.zip（解压到对应目录即可）`);
  };

  const hasExistingMcp = previewFiles?.some((f) => f.kind === 'mcp' && f.exists);

  return (
    <Space direction="vertical" size="middle" style={{ width: '100%', paddingTop: 4 }}>
      <Alert
        type="info"
        showIcon
        message="智能导出到目标 AI Agent（不硬编码工作空间，永久有效）"
        description="生成的 Skill 与 /box 斜杠命令会引导 AI 每次通过 workspace_list 动态获取最新工作空间，不会因你增删项目而过时。填写目录可直接生成/智能合并配置；留空则自动打包下载 ZIP。"
      />

      <Card size="small">
        <Row gutter={[16, 12]}>
          <Col xs={24} md={12}>
            <Typography.Text strong>1. 选择目标 AI Agent：</Typography.Text>
            <Select
              style={{ width: '100%', marginTop: 6 }}
              value={agent}
              onChange={(v) => {
                setAgent(v);
                setPreviewFiles(null);
              }}
              options={[
                { value: 'claude_code', label: 'Claude Code (.mcp.json + .claude/skills + /box)' },
                { value: 'cursor', label: 'Cursor (.cursor/mcp.json + .cursor/rules + /box)' },
                { value: 'agents', label: 'Antigravity / Codex / OpenCode (.agents/skills)' },
                { value: 'gemini_web', label: 'Gemini Web（网页端 OAuth 2.1 + 开场指令）' },
              ]}
            />
            <Typography.Text type="secondary" style={{ fontSize: 12, display: 'block', marginTop: 4 }}>
              {meta.hint}
            </Typography.Text>
          </Col>

          <Col xs={24} md={12}>
            <Typography.Text strong>2. 选择写入配置的凭证（决定工具权限上限）：</Typography.Text>
            <Select
              style={{ width: '100%', marginTop: 6 }}
              value={pickedToken?.id}
              onChange={setSelectedTokenId}
              placeholder="选择一个有效的 MCP Token"
              disabled={agent === 'gemini_web'}
              options={usableTokens.map((t) => ({
                value: t.id,
                label: `${t.name} [策略: ${t.policy_id}]`,
              }))}
            />
            <Typography.Text type="secondary" style={{ fontSize: 12, display: 'block', marginTop: 4 }}>
              权限公式：最终生效 = 右上角全局总闸 ∩ Token 策略档位 ∩ 工作空间 RO/RW 锁
            </Typography.Text>
          </Col>

          <Col xs={24}>
            <Typography.Text strong>3. 勾选要生成的内容：</Typography.Text>
            <div style={{ marginTop: 8 }}>
              <Space size="large" wrap>
                {agent !== 'gemini_web' && (
                  <Tooltip title={`生成路径：${meta.mcpPath}`}>
                    <Checkbox checked={includeMcp} onChange={(e) => setIncludeMcp(e.target.checked)}>
                      MCP 接入配置 (<code>{meta.mcpPath}</code>)
                    </Checkbox>
                  </Tooltip>
                )}
                <Tooltip title={`生成路径：${meta.skillPath}`}>
                  <Checkbox
                    checked={includeSkills}
                    onChange={(e) => setIncludeSkills(e.target.checked)}
                  >
                    Agent Skill / 规则 (<code>{meta.skillPath}</code>)
                  </Checkbox>
                </Tooltip>
                {agent !== 'gemini_web' && (
                  <Tooltip title={`生成路径：${meta.cmdPath}`}>
                    <Checkbox
                      checked={includeCommand}
                      onChange={(e) => setIncludeCommand(e.target.checked)}
                    >
                      斜杠命令 /box (<code>{meta.cmdPath}</code>)
                    </Checkbox>
                  </Tooltip>
                )}
              </Space>
            </div>
          </Col>

          {agent !== 'gemini_web' && (
            <Col xs={24}>
              <Typography.Text strong>
                4. 目标目录（留空则打包下载 ZIP；填写目录则直接生成文件夹与文件）：
              </Typography.Text>
              <Space.Compact style={{ width: '100%', marginTop: 6 }}>
                <Input
                  value={targetDir}
                  onChange={(e) => {
                    setTargetDir(e.target.value);
                    setPreviewFiles(null);
                  }}
                  onBlur={handleCheckConflicts}
                  placeholder="留空下载 ZIP；或输入 ~（用户主目录）/ 某个项目绝对路径"
                />
                <Button onClick={handleCheckConflicts} disabled={!targetDir.trim()}>
                  检测已有文件
                </Button>
              </Space.Compact>
              <Space size={6} wrap style={{ marginTop: 6 }}>
                <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                  快捷填入：
                </Typography.Text>
                <Button size="small" onClick={() => setTargetDir('~')}>
                  用户主目录 (~)
                </Button>
                {workspaces.map((w) => (
                  <Button key={w.name} size="small" onClick={() => setTargetDir(w.path)}>
                    工作空间：{w.name}
                  </Button>
                ))}
              </Space>

              {previewFiles && (
                <div
                  style={{
                    marginTop: 10,
                    padding: '8px 12px',
                    background: '#fafafa',
                    border: '1px solid #f0f0f0',
                    borderRadius: 6,
                  }}
                >
                  <Space direction="vertical" size={4} style={{ width: '100%' }}>
                    {previewFiles.map((f) => (
                      <div key={f.path} style={{ fontSize: 12 }}>
                        <Tag color={f.exists ? 'orange' : 'green'} style={{ marginRight: 6 }}>
                          {f.exists ? '已存在' : '将新建'}
                        </Tag>
                        <code>{f.path}</code>
                      </div>
                    ))}
                  </Space>
                </div>
              )}

              {(hasExistingMcp || targetDir.trim()) && includeMcp && (
                <div style={{ marginTop: 10 }}>
                  <Typography.Text type="secondary" style={{ fontSize: 12, marginRight: 8 }}>
                    若目标 MCP JSON 已存在：
                  </Typography.Text>
                  <Radio.Group
                    size="small"
                    value={conflictMode}
                    onChange={(e) => setConflictMode(e.target.value)}
                  >
                    <Radio value="merge">智能合并（推荐，保留其他 MCP）</Radio>
                    <Radio value="overwrite">整文件覆盖</Radio>
                    <Radio value="skip">跳过不修改</Radio>
                  </Radio.Group>
                </div>
              )}
            </Col>
          )}
        </Row>

        <div style={{ marginTop: 16, display: 'flex', gap: 10, flexWrap: 'wrap' }}>
          {agent !== 'gemini_web' && targetDir.trim() ? (
            <Button
              type="primary"
              icon={<FolderAddOutlined />}
              loading={exporting}
              onClick={handleDirectExport}
            >
              直接导出并写入目标目录
            </Button>
          ) : null}
          <Button
            type={agent === 'gemini_web' || !targetDir.trim() ? 'primary' : 'default'}
            icon={<DownloadOutlined />}
            onClick={handleDownloadZip}
          >
            打包下载 ZIP（含目录结构）
          </Button>
          <Button
            icon={<CopyOutlined />}
            onClick={() => {
              navigator.clipboard?.writeText(skillContent);
              message.success('已复制动态 Skill / 提示词内容');
            }}
          >
            复制 Skill / 提示词
          </Button>
        </div>
      </Card>

      <Card
        size="small"
        title={
          <Space size={6}>
            <RocketOutlined style={{ color: '#1677ff' }} />
            <span>预览：动态 Skill 提示词（自动调用 workspace_list，永不过时）</span>
            <Tag color="green" icon={<CheckCircleOutlined />}>
              动态发现
            </Tag>
          </Space>
        }
      >
        <pre
          style={{
            background: '#f6f8fa',
            padding: 10,
            borderRadius: 6,
            margin: 0,
            fontSize: 12,
            maxHeight: 220,
            overflow: 'auto',
            whiteSpace: 'pre-wrap',
          }}
        >
          {skillContent}
        </pre>
      </Card>
    </Space>
  );
};
