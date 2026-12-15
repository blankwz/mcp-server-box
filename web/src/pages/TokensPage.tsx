import React, { useEffect, useState } from 'react';
import {
  Alert,
  Badge,
  Button,
  Card,
  Descriptions,
  Form,
  Input,
  InputNumber,
  Modal,
  Popconfirm,
  Select,
  Space,
  Steps,
  Table,
  Tabs,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  ApiOutlined,
  BookOutlined,
  CodeOutlined,
  CopyOutlined,
  DeleteOutlined,
  DownloadOutlined,
  EyeInvisibleOutlined,
  EyeOutlined,
  InfoCircleOutlined,
  KeyOutlined,
  PlusOutlined,
  SafetyOutlined,
  StopOutlined,
} from '@ant-design/icons';
import {
  OAuthClientItem,
  PoliciesOverview,
  PolicyProfile,
  TokenItem,
  WorkspaceItem,
  apiFetch,
} from '../api';

const LEVEL_META: Record<string, { color: string; short: string; label: string }> = {
  low: { color: 'green', short: '低', label: '低权限 · 只读' },
  medium: { color: 'orange', short: '中', label: '中权限 · 开发' },
  full: { color: 'red', short: '全', label: '全权限 · 运维' },
};

function formatDate(iso: string | null): string {
  if (!iso) return '永不过期';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

export const TokensPage: React.FC = () => {
  const [list, setList] = useState<TokenItem[]>([]);
  const [oauthClients, setOAuthClients] = useState<OAuthClientItem[]>([]);
  const [policies, setPolicies] = useState<PolicyProfile[]>([]);
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [activeTab, setActiveTab] = useState<string>('tokens');

  const [revealedIds, setRevealedIds] = useState<Record<string, boolean>>({});
  const [selectedSnippetTokenId, setSelectedSnippetTokenId] = useState<string | undefined>(undefined);

  const [createOpen, setCreateOpen] = useState(false);
  const [newTokenPlain, setNewTokenPlain] = useState<string | null>(null);
  const [form] = Form.useForm();

  const [oauthCreateOpen, setOAuthCreateOpen] = useState(false);
  const [newOAuthCred, setNewOAuthCred] = useState<{
    name: string;
    client_id: string;
    client_secret: string;
  } | null>(null);
  const [oauthForm] = Form.useForm();

  const origin =
    window.location.origin && window.location.origin !== 'null'
      ? window.location.origin
      : 'http://127.0.0.1:8787';
  const mcpUrl = `${origin}/mcp`;

  const load = async () => {
    setLoading(true);
    try {
      const [toks, polOverview, wsList, oClients] = await Promise.all([
        apiFetch<TokenItem[]>('/api/admin/tokens'),
        apiFetch<PoliciesOverview>('/api/admin/policies'),
        apiFetch<WorkspaceItem[]>('/api/admin/workspaces'),
        apiFetch<OAuthClientItem[]>('/api/admin/oauth-clients'),
      ]);
      setList(toks);
      setPolicies(polOverview.policies);
      setWorkspaces(wsList);
      setOAuthClients(oClients);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    load();
  }, []);

  const toggleReveal = (id: string) => {
    setRevealedIds((prev) => ({ ...prev, [id]: !prev[id] }));
  };

  const copyText = (text: string, label: string) => {
    if (navigator.clipboard?.writeText) {
      navigator.clipboard.writeText(text).catch(() => {});
    }
    message.success(`已复制 ${label}`);
  };

  const renderSecretCell = (
    id: string,
    fullValue: string | null | undefined,
    prefix: string | null | undefined,
    label: string
  ) => {
    const isRevealed = !!revealedIds[id];
    if (!fullValue) {
      return prefix ? (
        <Tooltip title="历史版本仅保存了哈希，新创建的凭证均支持随时复制">
          <Typography.Text type="secondary" code style={{ fontSize: 12 }}>
            {prefix}... (仅哈希)
          </Typography.Text>
        </Tooltip>
      ) : (
        <Tag>Public (PKCE)</Tag>
      );
    }

    const masked = prefix ? `${prefix}••••` : `${fullValue.slice(0, 12)}••••`;
    return (
      <Space size={4}>
        <Typography.Text
          code
          style={{
            fontSize: 12,
            maxWidth: 190,
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
            display: 'inline-block',
            verticalAlign: 'middle',
          }}
        >
          {isRevealed ? fullValue : masked}
        </Typography.Text>
        <Tooltip title={isRevealed ? '隐藏' : '显示完整内容'}>
          <Button
            size="small"
            type="text"
            icon={isRevealed ? <EyeInvisibleOutlined /> : <EyeOutlined />}
            onClick={() => toggleReveal(id)}
          />
        </Tooltip>
        <Tooltip title={`复制完整 ${label}`}>
          <Button
            size="small"
            type="text"
            icon={<CopyOutlined />}
            onClick={() => copyText(fullValue, label)}
          />
        </Tooltip>
      </Space>
    );
  };

  const handleCreate = async () => {
    const vals = await form.validateFields();
    try {
      const res = await apiFetch<{ id: string; token: string }>('/api/admin/tokens', {
        method: 'POST',
        body: JSON.stringify({
          name: vals.name,
          policy_id: vals.policy_id || 'low',
          allowed_workspaces: vals.allowed_workspaces || [],
          expires_in_days: vals.expires_in_days || null,
          ip_whitelist: vals.ip_whitelist || [],
        }),
      });
      setNewTokenPlain(res.token);
      setSelectedSnippetTokenId(res.id);
      setCreateOpen(false);
      form.resetFields();
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleCreateOAuthClient = async () => {
    const vals = await oauthForm.validateFields();
    try {
      const res = await apiFetch<{
        name: string;
        client_id: string;
        client_secret: string;
      }>('/api/admin/oauth-clients', {
        method: 'POST',
        body: JSON.stringify({
          name: vals.name,
          default_policy_id: vals.default_policy_id || 'low',
          allowed_workspaces: vals.allowed_workspaces || [],
          redirect_uris: vals.redirect_uris || [],
        }),
      });
      setNewOAuthCred(res);
      setOAuthCreateOpen(false);
      oauthForm.resetFields();
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleDeleteOAuthClient = async (clientId: string) => {
    try {
      await apiFetch(`/api/admin/oauth-clients/${encodeURIComponent(clientId)}`, {
        method: 'DELETE',
      });
      message.success('OAuth 客户端已删除');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleChangeWorkspaces = async (tokenId: string, allowedWorkspaces: string[]) => {
    try {
      await apiFetch(`/api/admin/tokens/${tokenId}/workspaces`, {
        method: 'PUT',
        body: JSON.stringify({ allowed_workspaces: allowedWorkspaces }),
      });
      message.success('已更新工作空间权限');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleChangePolicy = async (tokenId: string, policyId: string) => {
    try {
      await apiFetch(`/api/admin/tokens/${tokenId}/policy`, {
        method: 'PUT',
        body: JSON.stringify({ policy_id: policyId }),
      });
      message.success('已切换安全策略档位');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleRevoke = async (id: string) => {
    try {
      await apiFetch(`/api/admin/tokens/${id}/revoke`, { method: 'POST' });
      message.success('Token 已吊销');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleDelete = async (id: string) => {
    try {
      await apiFetch(`/api/admin/tokens/${id}`, { method: 'DELETE' });
      message.success('Token 已删除');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const copyableTokens = list.filter((t) => !t.revoked && t.token);
  const pickedToken = copyableTokens.find((t) => t.id === selectedSnippetTokenId) || copyableTokens[0];
  const tokenPlaceholder = pickedToken?.token || newTokenPlain || '<YOUR_MCP_BEARER_TOKEN>';

  const cursorSnippet = JSON.stringify(
    {
      mcpServers: {
        'mcp-server-box': {
          url: mcpUrl,
          headers: {
            Authorization: `Bearer ${tokenPlaceholder}`,
          },
        },
      },
    },
    null,
    2
  );

  const claudeCodeSnippet = JSON.stringify(
    {
      mcpServers: {
        'mcp-server-box': {
          type: 'http',
          url: mcpUrl,
          headers: {
            Authorization: `Bearer ${tokenPlaceholder}`,
          },
        },
      },
    },
    null,
    2
  );

  const downloadTextFile = (filename: string, content: string, label: string) => {
    const blob = new Blob([content], { type: 'text/plain;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
    message.success(`已下载 ${label} (${filename})`);
  };

  const wsGuideLines =
    workspaces.length > 0
      ? workspaces
          .map((w) => {
            const aliases = w.aliases && w.aliases.length > 0 ? `（别名：${w.aliases.join(' / ')}）` : '';
            const desc = w.description ? ` — ${w.description}` : '';
            return `- \`${w.name}\` [${w.permission}]${aliases}${desc}`;
          })
          .join('\n')
      : '- `default` [RO] — 默认工作空间';

  const skillMdContent = `---
name: mcp-server-box
description: "Remote/local machine operations via mcp-server-box MCP server (workspaces, batch file search/outline/edits, persistent terminal, desktop screenshot/clipboard)."
---

# mcp-server-box 使用规范

当用户要求操作本机/远端电脑、查看或修改以下任意项目时，优先调用 \`mcp-server-box\` 的 MCP 工具：

## 已配置的工作空间清单
${wsGuideLines}

## 高效调用准则
1. **精准定位空间**：用户提到项目名或别名时，先对照上表或调用 \`workspace_list\` 确认精确的 \`workspace\` 标识。
2. **先结构后读取**：跨多文件调研优先用 \`fs_quick_outline\`（最多 40 文件大纲）和 \`fs_batch_search\`（最多 20 查询并发），读多个文件用 \`fs_read_batch\`（最多 10 文件），减少远程往返。
3. **安全修改**：修改文件优先用 \`fs_patch\` 或 \`fs_apply_edits\`（支持批量原子提交与回滚），覆写已有文件前先读取。
4. **长命令不超时**：\`shell_exec\` 超过 45 秒会自动转入后台返回 \`process_id\`，随后用 \`proc_logs(proc_id, wait_secs=45)\` 继续等待。
5. **只读提示**：若工具返回 \`READONLY_MODE\`，请提醒用户在管理控制台右上角一键切换至「开发写入」后重试（无需重连）。
`;

  const slashCmdContent = `请使用 \`mcp-server-box\` MCP 工具处理以下远程/本机任务：$ARGUMENTS

操作规范：
1. 若任务中提到了项目名或工作空间别名，请对照以下清单传入精确的 \`workspace\` 参数（不确定时先调 \`workspace_list\`）：
${wsGuideLines}
2. 优先使用 \`fs_quick_outline\`、\`fs_batch_search\`、\`fs_read_batch\` 降低往返延迟；多处修改使用 \`fs_apply_edits\`。
3. 若遇到 \`READONLY_MODE\` 拦截，请提示我在控制台右上角切换为「开发写入」后继续（无需重连）。
`;

  const geminiPromptContent = `你已接入我的个人电脑 MCP 工具箱（mcp-server-box）。当我提到以下项目或别名时，请将对应的 workspace 标识传入文件/命令工具：
${wsGuideLines}

高效协作约定：
- 调研代码优先用 workspace_list / fs_quick_outline / fs_batch_search / fs_read_batch；
- 需要看图片或电脑画面时，直接用 fs_read_image 或 desktop_screenshot；
- 修改代码优先用 fs_patch / fs_apply_edits（所有修改均自动留档可回滚）；
- 如果收到 READONLY_MODE 提示，告诉我一声，我在控制台右上角切到「开发写入」即可立即继续，无需重连。`;

  const activeTokenCount = list.filter((t) => !t.revoked).length;

  const tabExtraAction =
    activeTab === 'tokens' ? (
      <Button type="primary" icon={<PlusOutlined />} onClick={() => setCreateOpen(true)}>
        生成 Token
      </Button>
    ) : activeTab === 'oauth' ? (
      <Button type="primary" icon={<PlusOutlined />} onClick={() => setOAuthCreateOpen(true)}>
        创建 OAuth 客户端
      </Button>
    ) : null;

  return (
    <Space direction="vertical" size="middle" style={{ width: '100%' }}>
      {/* 顶部紧凑接入信息条 */}
      <Card size="small" bodyStyle={{ padding: '12px 16px' }}>
        <div
          style={{
            display: 'flex',
            flexWrap: 'wrap',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 12,
          }}
        >
          <Space size={8} wrap>
            <ApiOutlined style={{ color: '#1677ff' }} />
            <Typography.Text strong>MCP 接入端点</Typography.Text>
            <Typography.Text code copyable={{ text: mcpUrl }}>
              {mcpUrl}
            </Typography.Text>
            <Tooltip
              title={
                <div style={{ fontSize: 12 }}>
                  <div>已内置标准 MCP OAuth 2.1 自动发现：</div>
                  <div>• /.well-known/oauth-protected-resource</div>
                  <div>• /.well-known/oauth-authorization-server</div>
                  <div>• /oauth/authorize (PKCE S256) · /oauth/token</div>
                </div>
              }
            >
              <Tag color="blue" icon={<InfoCircleOutlined />} style={{ cursor: 'pointer', margin: 0 }}>
                OAuth 2.1 已就绪
              </Tag>
            </Tooltip>
          </Space>

          <Space size={16}>
            <Typography.Text type="secondary" style={{ fontSize: 13 }}>
              有效 Token：<Typography.Text strong>{activeTokenCount}</Typography.Text>
            </Typography.Text>
            <Typography.Text type="secondary" style={{ fontSize: 13 }}>
              OAuth 客户端：<Typography.Text strong>{oauthClients.length}</Typography.Text>
            </Typography.Text>
          </Space>
        </div>
      </Card>

      {/* 新创建凭证快捷复制提示（同时列表中也可随时复制） */}
      {newOAuthCred && (
        <Alert
          type="success"
          showIcon
          closable
          onClose={() => setNewOAuthCred(null)}
          message={`OAuth 客户端「${newOAuthCred.name}」已创建（后续也可随时在列表中复制）`}
          description={
            <Descriptions size="small" column={1} style={{ marginTop: 6 }}>
              <Descriptions.Item label="Client ID">
                <Typography.Text code copyable>
                  {newOAuthCred.client_id}
                </Typography.Text>
              </Descriptions.Item>
              <Descriptions.Item label="Client Secret">
                <Typography.Text code copyable>
                  {newOAuthCred.client_secret}
                </Typography.Text>
              </Descriptions.Item>
              <Descriptions.Item label="MCP URL">
                <Typography.Text code copyable>
                  {mcpUrl}
                </Typography.Text>
              </Descriptions.Item>
            </Descriptions>
          }
        />
      )}

      {newTokenPlain && (
        <Alert
          type="success"
          showIcon
          closable
          onClose={() => setNewTokenPlain(null)}
          message="新 Bearer Token 已生成（后续也可随时在列表中复制）"
          description={
            <Typography.Text code copyable>
              {newTokenPlain}
            </Typography.Text>
          }
        />
      )}

      {/* 主管理区：单卡片三标签页 */}
      <Card bodyStyle={{ paddingTop: 8 }}>
        <Tabs
          activeKey={activeTab}
          onChange={setActiveTab}
          tabBarExtraContent={tabExtraAction}
          items={[
            {
              key: 'tokens',
              label: (
                <Space size={6}>
                  <KeyOutlined />
                  <span>Bearer Token</span>
                  <Badge count={activeTokenCount} color="#1677ff" size="small" />
                </Space>
              ),
              children: (
                <Table
                  rowKey="id"
                  loading={loading}
                  dataSource={list}
                  pagination={false}
                  size="middle"
                  scroll={{ x: 'max-content' }}
                  columns={[
                    {
                      title: '名称',
                      dataIndex: 'name',
                      width: 160,
                      render: (name: string, rec) => (
                        <Typography.Text strong delete={rec.revoked}>
                          {name}
                        </Typography.Text>
                      ),
                    },
                    {
                      title: 'Bearer Token',
                      dataIndex: 'token',
                      width: 265,
                      render: (_: unknown, rec) =>
                        renderSecretCell(`tok:${rec.id}`, rec.token, rec.token_prefix, 'Bearer Token'),
                    },
                    {
                      title: '策略档位',
                      dataIndex: 'policy_id',
                      width: 205,
                      render: (pid: string, rec) => (
                        <Select
                          size="small"
                          style={{ width: 185 }}
                          value={pid}
                          disabled={rec.revoked}
                          onChange={(next) => handleChangePolicy(rec.id, next)}
                          options={policies.map((p) => {
                            const meta = LEVEL_META[p.level] || {
                              color: 'blue',
                              short: p.level,
                              label: p.name,
                            };
                            return {
                              value: p.id,
                              label: (
                                <Space size={6}>
                                  <Tag color={meta.color} style={{ margin: 0 }}>
                                    {meta.short}
                                  </Tag>
                                  <span>{p.name}</span>
                                </Space>
                              ),
                            };
                          })}
                        />
                      ),
                    },
                    {
                      title: '工作空间范围',
                      dataIndex: 'allowed_workspaces',
                      width: 200,
                      render: (aws: string[], rec) => (
                        <Select
                          mode="multiple"
                          size="small"
                          maxTagCount="responsive"
                          style={{ width: 180 }}
                          placeholder="全部工作空间"
                          value={aws || []}
                          disabled={rec.revoked}
                          onChange={(vals) => handleChangeWorkspaces(rec.id, vals)}
                          options={workspaces.map((w) => ({
                            value: w.name,
                            label: `${w.name} (${w.permission})`,
                          }))}
                        />
                      ),
                    },
                    {
                      title: '有效期',
                      dataIndex: 'expires_at',
                      width: 110,
                      render: (v: string | null) => (
                        <Typography.Text type={v ? undefined : 'secondary'}>
                          {formatDate(v)}
                        </Typography.Text>
                      ),
                    },
                    {
                      title: '状态',
                      dataIndex: 'revoked',
                      width: 80,
                      render: (r: boolean) => (
                        <Badge status={r ? 'error' : 'success'} text={r ? '已吊销' : '有效'} />
                      ),
                    },
                    {
                      title: '操作',
                      width: 110,
                      align: 'right',
                      render: (_, rec) => (
                        <Space size={4}>
                          {!rec.revoked && (
                            <Popconfirm title="确认吊销该 Token？" onConfirm={() => handleRevoke(rec.id)}>
                              <Button size="small" type="text" icon={<StopOutlined />}>
                                吊销
                              </Button>
                            </Popconfirm>
                          )}
                          <Popconfirm title="确认永久删除？" onConfirm={() => handleDelete(rec.id)}>
                            <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                          </Popconfirm>
                        </Space>
                      ),
                    },
                  ]}
                />
              ),
            },
            {
              key: 'oauth',
              label: (
                <Space size={6}>
                  <SafetyOutlined />
                  <span>OAuth 2.1 客户端</span>
                  <Badge count={oauthClients.length} color="#52c41a" size="small" />
                </Space>
              ),
              children: (
                <Table
                  rowKey="client_id"
                  loading={loading}
                  dataSource={oauthClients}
                  pagination={false}
                  size="middle"
                  scroll={{ x: 'max-content' }}
                  locale={{ emptyText: '暂无 OAuth 客户端，点击右上角「创建 OAuth 客户端」以接入 Gemini' }}
                  columns={[
                    {
                      title: '客户端名称',
                      dataIndex: 'name',
                      width: 150,
                      render: (name: string) => <Typography.Text strong>{name}</Typography.Text>,
                    },
                    {
                      title: 'Client ID',
                      dataIndex: 'client_id',
                      width: 220,
                      render: (v: string) => (
                        <Typography.Text code copyable style={{ fontSize: 12 }}>
                          {v}
                        </Typography.Text>
                      ),
                    },
                    {
                      title: 'Client Secret',
                      dataIndex: 'client_secret',
                      width: 265,
                      render: (_: unknown, rec) =>
                        renderSecretCell(
                          `sec:${rec.client_id}`,
                          rec.client_secret,
                          rec.client_secret_prefix,
                          'Client Secret'
                        ),
                    },
                    {
                      title: '默认策略档位',
                      dataIndex: 'default_policy_id',
                      width: 135,
                      render: (pid: string) => {
                        const meta = LEVEL_META[pid] || { color: 'blue', label: pid };
                        return <Tag color={meta.color}>{meta.label}</Tag>;
                      },
                    },
                    {
                      title: '工作空间范围',
                      dataIndex: 'allowed_workspaces',
                      render: (ws: string[]) =>
                        ws?.length ? (
                          <Space size={4} wrap>
                            {ws.map((w) => (
                              <Tag key={w}>{w}</Tag>
                            ))}
                          </Space>
                        ) : (
                          <Typography.Text type="secondary">全部工作空间</Typography.Text>
                        ),
                    },
                    {
                      title: '创建时间',
                      dataIndex: 'created_at',
                      width: 110,
                      render: (v: string) => (
                        <Typography.Text type="secondary">{formatDate(v)}</Typography.Text>
                      ),
                    },
                    {
                      title: '操作',
                      width: 75,
                      align: 'right',
                      render: (_, rec) => (
                        <Popconfirm
                          title="确认删除该 OAuth 客户端？"
                          onConfirm={() => handleDeleteOAuthClient(rec.client_id)}
                        >
                          <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                        </Popconfirm>
                      ),
                    },
                  ]}
                />
              ),
            },
            {
              key: 'setup',
              label: (
                <Space size={6}>
                  <CodeOutlined />
                  <span>客户端接入配置</span>
                </Space>
              ),
              children: (
                <Tabs
                  type="card"
                  size="small"
                  items={[
                    {
                      key: 'gemini',
                      label: 'Gemini (OAuth 2.1)',
                      children: (
                        <Space direction="vertical" size="middle" style={{ width: '100%', paddingTop: 4 }}>
                          <Steps
                            direction="vertical"
                            size="small"
                            current={-1}
                            items={[
                              {
                                title: '通过公网 HTTPS 暴露服务',
                                description: (
                                  <span>
                                    推荐使用可视化隧道工具{' '}
                                    <Typography.Link
                                      href="https://github.com/blankwz/zt-tunnel-gui"
                                      target="_blank"
                                      rel="noreferrer"
                                    >
                                      zt-tunnel-gui
                                    </Typography.Link>
                                    （或 Cloudflare Tunnel / Tailscale Serve）将本机 <code>127.0.0.1:8787</code> 映射为公网 HTTPS 域名（如 <code>https://mcp.example.com</code>）。
                                  </span>
                                ),
                              },
                              {
                                title: '创建 OAuth 客户端并复制 ID 与 Secret',
                                description:
                                  '切换到「OAuth 2.1 客户端」标签页创建一个客户端，随时在列表中点击复制 Client ID 与 Client Secret。',
                              },
                              {
                                title: '在 Gemini 中填写连接信息并授权',
                                description:
                                  'MCP URL 填 https://<公网域名>/mcp，填入 ID 与 Secret 后保存，在弹出的授权页输入管理员密码并选择档位即可。',
                              },
                            ]}
                          />
                        </Space>
                      ),
                    },
                    {
                      key: 'cursor',
                      label: 'Cursor (~/.cursor/mcp.json)',
                      children: (
                        <div>
                          <div
                            style={{
                              marginBottom: 8,
                              display: 'flex',
                              flexWrap: 'wrap',
                              justifyContent: 'space-between',
                              alignItems: 'center',
                              gap: 8,
                            }}
                          >
                            <Space size={8}>
                              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                                填入 Token：
                              </Typography.Text>
                              <Select
                                size="small"
                                style={{ width: 200 }}
                                placeholder="选择有效 Token"
                                value={pickedToken?.id}
                                onChange={(v) => setSelectedSnippetTokenId(v)}
                                options={copyableTokens.map((t) => ({
                                  value: t.id,
                                  label: `${t.name} (${t.policy_id})`,
                                }))}
                              />
                            </Space>
                            <Space size={6}>
                              <Button
                                size="small"
                                icon={<CopyOutlined />}
                                onClick={() => copyText(cursorSnippet, 'Cursor 配置')}
                              >
                                复制 JSON
                              </Button>
                              <Tooltip
                                title={
                                  <div>
                                    <div>
                                      <strong>全局放置位置：</strong>
                                    </div>
                                    <div>Windows: <code>%USERPROFILE%\.cursor\mcp.json</code></div>
                                    <div>macOS / Linux: <code>~/.cursor/mcp.json</code></div>
                                    <div style={{ marginTop: 4 }}>
                                      也可放项目根目录 <code>.cursor/mcp.json</code>（仅当前项目生效）
                                    </div>
                                  </div>
                                }
                              >
                                <Button
                                  size="small"
                                  type="primary"
                                  ghost
                                  icon={<DownloadOutlined />}
                                  onClick={() => downloadTextFile('mcp.json', cursorSnippet, 'Cursor 配置')}
                                >
                                  下载 mcp.json
                                </Button>
                              </Tooltip>
                            </Space>
                          </div>
                          <pre
                            style={{
                              background: '#1e1e1e',
                              color: '#d4d4d4',
                              padding: 12,
                              borderRadius: 6,
                              overflow: 'auto',
                              margin: 0,
                              fontSize: 12,
                            }}
                          >
                            {cursorSnippet}
                          </pre>
                        </div>
                      ),
                    },
                    {
                      key: 'claude',
                      label: 'Claude Code (.mcp.json)',
                      children: (
                        <div>
                          <div
                            style={{
                              marginBottom: 8,
                              display: 'flex',
                              flexWrap: 'wrap',
                              justifyContent: 'space-between',
                              alignItems: 'center',
                              gap: 8,
                            }}
                          >
                            <Space size={8}>
                              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                                填入 Token：
                              </Typography.Text>
                              <Select
                                size="small"
                                style={{ width: 200 }}
                                placeholder="选择有效 Token"
                                value={pickedToken?.id}
                                onChange={(v) => setSelectedSnippetTokenId(v)}
                                options={copyableTokens.map((t) => ({
                                  value: t.id,
                                  label: `${t.name} (${t.policy_id})`,
                                }))}
                              />
                            </Space>
                            <Space size={6}>
                              <Button
                                size="small"
                                icon={<CopyOutlined />}
                                onClick={() => copyText(claudeCodeSnippet, 'Claude Code 配置')}
                              >
                                复制 JSON
                              </Button>
                              <Tooltip
                                title={
                                  <div>
                                    <div>
                                      <strong>项目级放置位置（推荐）：</strong>
                                    </div>
                                    <div>放在项目根目录：<code>.mcp.json</code></div>
                                    <div style={{ marginTop: 4 }}>
                                      <strong>全局配置位置：</strong>
                                    </div>
                                    <div>合并到 <code>~/.claude.json</code> 的 <code>mcpServers</code> 字段中</div>
                                  </div>
                                }
                              >
                                <Button
                                  size="small"
                                  type="primary"
                                  ghost
                                  icon={<DownloadOutlined />}
                                  onClick={() =>
                                    downloadTextFile('.mcp.json', claudeCodeSnippet, 'Claude Code 配置')
                                  }
                                >
                                  下载 .mcp.json
                                </Button>
                              </Tooltip>
                            </Space>
                          </div>
                          <pre
                            style={{
                              background: '#1e1e1e',
                              color: '#d4d4d4',
                              padding: 12,
                              borderRadius: 6,
                              overflow: 'auto',
                              margin: 0,
                              fontSize: 12,
                            }}
                          >
                            {claudeCodeSnippet}
                          </pre>
                        </div>
                      ),
                    },
                    {
                      key: 'ai-guide',
                      label: (
                        <Space size={4}>
                          <BookOutlined />
                          <span>如何告知 AI 使用（Skill / 斜杠命令 / 提示词）</span>
                        </Space>
                      ),
                      children: (
                        <Space direction="vertical" size="middle" style={{ width: '100%', paddingTop: 4 }}>
                          <Alert
                            type="info"
                            showIcon
                            message="3 种让 AI 瞬间精准使用 mcp-server-box 与指定工作空间的方法"
                            description="以下模板已自动带入你当前配置的所有工作空间名称、别名与说明。支持 Skill（Antigravity / Claude Code / Codex 自动感知）、斜杠命令（输入 /box 触发）、以及 Gemini Web 开场自定义指令。"
                          />

                          <Card
                            size="small"
                            title="方式 1：安装为 Agent Skill（推荐：Claude Code / Antigravity / Codex 自动识别）"
                            extra={
                              <Space size={6}>
                                <Button
                                  size="small"
                                  icon={<CopyOutlined />}
                                  onClick={() => copyText(skillMdContent, 'SKILL.md')}
                                >
                                  复制
                                </Button>
                                <Tooltip
                                  title={
                                    <div>
                                      <div><strong>放置位置：</strong></div>
                                      <div>通用 Agents：<code>~/.agents/skills/mcp-server-box/SKILL.md</code></div>
                                      <div>Claude Code：<code>~/.claude/skills/mcp-server-box/SKILL.md</code></div>
                                    </div>
                                  }
                                >
                                  <Button
                                    size="small"
                                    type="primary"
                                    ghost
                                    icon={<DownloadOutlined />}
                                    onClick={() => downloadTextFile('SKILL.md', skillMdContent, 'SKILL.md')}
                                  >
                                    下载 SKILL.md
                                  </Button>
                                </Tooltip>
                              </Space>
                            }
                          >
                            <pre style={{ background: '#f6f8fa', padding: 10, borderRadius: 6, margin: 0, fontSize: 12, maxHeight: 200, overflow: 'auto' }}>
                              {skillMdContent}
                            </pre>
                          </Card>

                          <Card
                            size="small"
                            title="方式 2：斜杠命令 /box（Claude Code / Cursor 输入 /box gTool 帮我排查端口）"
                            extra={
                              <Space size={6}>
                                <Button
                                  size="small"
                                  icon={<CopyOutlined />}
                                  onClick={() => copyText(slashCmdContent, '斜杠命令 box.md')}
                                >
                                  复制
                                </Button>
                                <Tooltip
                                  title={
                                    <div>
                                      <div><strong>放置位置：</strong></div>
                                      <div>Claude Code 全局：<code>~/.claude/commands/box.md</code></div>
                                      <div>项目级：<code>.claude/commands/box.md</code></div>
                                      <div style={{ marginTop: 4 }}>放好后在对话中直接输入 <code>/box &lt;工作空间&gt; &lt;任务&gt;</code></div>
                                    </div>
                                  }
                                >
                                  <Button
                                    size="small"
                                    type="primary"
                                    ghost
                                    icon={<DownloadOutlined />}
                                    onClick={() => downloadTextFile('box.md', slashCmdContent, '斜杠命令 box.md')}
                                  >
                                    下载 box.md
                                  </Button>
                                </Tooltip>
                              </Space>
                            }
                          >
                            <pre style={{ background: '#f6f8fa', padding: 10, borderRadius: 6, margin: 0, fontSize: 12, maxHeight: 160, overflow: 'auto' }}>
                              {slashCmdContent}
                            </pre>
                          </Card>

                          <Card
                            size="small"
                            title="方式 3：Gemini Web / 网页端 AI 开场指令或 Gem 自定义说明"
                            extra={
                              <Button
                                size="small"
                                type="primary"
                                ghost
                                icon={<CopyOutlined />}
                                onClick={() => copyText(geminiPromptContent, 'Gemini 提示词')}
                              >
                                一键复制提示词
                              </Button>
                            }
                          >
                            <pre style={{ background: '#f6f8fa', padding: 10, borderRadius: 6, margin: 0, fontSize: 12, maxHeight: 160, overflow: 'auto', whiteSpace: 'pre-wrap' }}>
                              {geminiPromptContent}
                            </pre>
                          </Card>
                        </Space>
                      ),
                    },
                  ]}
                />
              ),
            },
          ]}
        />
      </Card>

      {/* 创建 OAuth 客户端弹窗 */}
      <Modal
        title="创建 OAuth 2.1 客户端"
        open={oauthCreateOpen}
        onOk={handleCreateOAuthClient}
        onCancel={() => setOAuthCreateOpen(false)}
      >
        <Form form={oauthForm} layout="vertical" initialValues={{ default_policy_id: 'low' }}>
          <Form.Item name="name" label="客户端名称" rules={[{ required: true, message: '请输入名称' }]}>
            <Input placeholder="例如 gemini-web" />
          </Form.Item>
          <Form.Item
            name="default_policy_id"
            label="默认策略档位"
            tooltip="授权弹窗时仍可按需调整"
            rules={[{ required: true }]}
          >
            <Select
              options={policies.map((p) => ({
                value: p.id,
                label: p.name,
              }))}
            />
          </Form.Item>
          <Form.Item name="allowed_workspaces" label="允许访问的工作空间" tooltip="留空表示不限">
            <Select
              mode="multiple"
              placeholder="默认全部工作空间"
              options={workspaces.map((w) => ({
                value: w.name,
                label: `${w.name} (${w.permission})`,
              }))}
            />
          </Form.Item>
          <Form.Item
            name="redirect_uris"
            label="回调地址白名单（可选）"
            tooltip="留空则自动允许所有标准 HTTPS 回调地址"
          >
            <Select mode="tags" placeholder="留空不限，或输入回调 URL 后回车" />
          </Form.Item>
        </Form>
      </Modal>

      {/* 生成静态 Bearer Token 弹窗 */}
      <Modal
        title="生成静态 Bearer Token"
        open={createOpen}
        onOk={handleCreate}
        onCancel={() => setCreateOpen(false)}
      >
        <Form form={form} layout="vertical" initialValues={{ policy_id: 'low' }}>
          <Form.Item name="name" label="凭证名称" rules={[{ required: true, message: '请输入名称' }]}>
            <Input placeholder="例如 cursor-laptop / ops-readonly" />
          </Form.Item>
          <Form.Item
            name="policy_id"
            label="绑定策略档位"
            rules={[{ required: true, message: '请选择策略档位' }]}
          >
            <Select
              options={policies.map((p) => ({
                value: p.id,
                label: `${p.name} — ${p.description.slice(0, 22)}...`,
              }))}
            />
          </Form.Item>
          <Form.Item name="allowed_workspaces" label="允许访问的工作空间" tooltip="留空表示不限">
            <Select
              mode="multiple"
              placeholder="默认全部工作空间"
              options={workspaces.map((w) => ({
                value: w.name,
                label: `${w.name} (${w.permission})`,
              }))}
            />
          </Form.Item>
          <Form.Item name="expires_in_days" label="有效天数（留空永不过期）">
            <InputNumber min={1} max={3650} style={{ width: '100%' }} placeholder="例如 30" />
          </Form.Item>
          <Form.Item name="ip_whitelist" label="IP 白名单（可选）">
            <Select mode="tags" placeholder="例如 127.0.0.1，输入后回车" />
          </Form.Item>
        </Form>
      </Modal>
    </Space>
  );
};
