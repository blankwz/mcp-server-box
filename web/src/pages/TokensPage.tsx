import React, { useEffect, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Form,
  Input,
  InputNumber,
  Modal,
  Popconfirm,
  Select,
  Space,
  Table,
  Tabs,
  Tag,
  Typography,
  message,
} from 'antd';
import { CopyOutlined, DeleteOutlined, PlusOutlined, StopOutlined } from '@ant-design/icons';
import { PoliciesOverview, PolicyProfile, TokenItem, WorkspaceItem, apiFetch } from '../api';

const LEVEL_COLOR: Record<string, string> = {
  low: 'green',
  medium: 'orange',
  full: 'red',
};

export const TokensPage: React.FC = () => {
  const [list, setList] = useState<TokenItem[]>([]);
  const [policies, setPolicies] = useState<PolicyProfile[]>([]);
  const [workspaces, setWorkspaces] = useState<WorkspaceItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [createOpen, setCreateOpen] = useState(false);
  const [newTokenPlain, setNewTokenPlain] = useState<string | null>(null);
  const [form] = Form.useForm();

  const origin = window.location.origin && window.location.origin !== 'null'
    ? window.location.origin
    : 'http://127.0.0.1:8787';
  const mcpUrl = `${origin}/mcp`;

  const load = async () => {
    setLoading(true);
    try {
      const [toks, polOverview, wsList] = await Promise.all([
        apiFetch<TokenItem[]>('/api/admin/tokens'),
        apiFetch<PoliciesOverview>('/api/admin/policies'),
        apiFetch<WorkspaceItem[]>('/api/admin/workspaces'),
      ]);
      setList(toks);
      setPolicies(polOverview.policies);
      setWorkspaces(wsList);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    load();
  }, []);

  const handleCreate = async () => {
    const vals = await form.validateFields();
    try {
      const res = await apiFetch<{ token: string }>('/api/admin/tokens', {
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
      setCreateOpen(false);
      form.resetFields();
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
      message.success('已更新该 Token 允许访问的工作空间范围');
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
      message.success('已切换该 Token 绑定的安全策略档位');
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

  const tokenPlaceholder = newTokenPlain || '<YOUR_MCP_BEARER_TOKEN>';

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

  const copyText = (text: string, label: string) => {
    navigator.clipboard?.writeText(text);
    message.success(`已复制 ${label}`);
  };

  return (
    <Space direction="vertical" size="large" style={{ width: '100%' }}>
      {newTokenPlain && (
        <Alert
          type="success"
          showIcon
          closable
          onClose={() => setNewTokenPlain(null)}
          message="新 MCP Bearer Token 已生成（仅展示一次，请立即保存）"
          description={
            <Typography.Text code copyable>
              {newTokenPlain}
            </Typography.Text>
          }
        />
      )}

      <Card
        title="MCP 客户端 Bearer Token 管理（按凭据独立绑定安全策略档位）"
        extra={
          <Button type="primary" icon={<PlusOutlined />} onClick={() => setCreateOpen(true)}>
            生成新 Token
          </Button>
        }
      >
        <Table
          rowKey="id"
          loading={loading}
          dataSource={list}
          pagination={false}
          columns={[
            { title: '名称', dataIndex: 'name', width: 150 },
            {
              title: '前缀',
              dataIndex: 'token_prefix',
              width: 150,
              render: (v: string) => <code>{v}...</code>,
            },
            {
              title: '绑定安全策略档位',
              dataIndex: 'policy_id',
              width: 220,
              render: (pid: string, rec) => (
                <Select
                  size="small"
                  style={{ width: 195 }}
                  value={pid}
                  disabled={rec.revoked}
                  onChange={(next) => handleChangePolicy(rec.id, next)}
                  options={policies.map((p) => ({
                    value: p.id,
                    label: (
                      <Space size={4}>
                        <Tag color={LEVEL_COLOR[p.level] || 'blue'} style={{ margin: 0 }}>
                          {p.level === 'low' ? '低' : p.level === 'medium' ? '中' : '全'}
                        </Tag>
                        <span>{p.name}</span>
                      </Space>
                    ),
                  }))}
                />
              ),
            },
            {
              title: '授权工作空间',
              dataIndex: 'allowed_workspaces',
              width: 200,
              render: (aws: string[], rec) => (
                <Select
                  mode="multiple"
                  size="small"
                  style={{ width: 185 }}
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
              title: '过期时间',
              dataIndex: 'expires_at',
              render: (v: string | null) => v || '永不过期',
            },
            {
              title: 'IP 白名单',
              dataIndex: 'ip_whitelist',
              render: (ips: string[]) => (ips.length ? ips.join(', ') : '不限'),
            },
            {
              title: '状态',
              dataIndex: 'revoked',
              width: 85,
              render: (r: boolean) => <Tag color={r ? 'red' : 'green'}>{r ? '已吊销' : '有效'}</Tag>,
            },
            {
              title: '操作',
              width: 150,
              render: (_, rec) => (
                <Space>
                  {!rec.revoked && (
                    <Popconfirm title="确认吊销该 Token？" onConfirm={() => handleRevoke(rec.id)}>
                      <Button size="small" icon={<StopOutlined />}>
                        吊销
                      </Button>
                    </Popconfirm>
                  )}
                  <Popconfirm title="确认永久删除？" onConfirm={() => handleDelete(rec.id)}>
                    <Button size="small" danger icon={<DeleteOutlined />} />
                  </Popconfirm>
                </Space>
              ),
            },
          ]}
        />
      </Card>

      <Card title="一键生成客户端 MCP 接入配置">
        <Tabs
          items={[
            {
              key: 'cursor',
              label: 'Cursor (~/.cursor/mcp.json)',
              children: (
                <div>
                  <Button
                    icon={<CopyOutlined />}
                    style={{ marginBottom: 8 }}
                    onClick={() => copyText(cursorSnippet, 'Cursor 配置')}
                  >
                    复制 Cursor JSON
                  </Button>
                  <pre
                    style={{
                      background: '#1e1e1e',
                      color: '#d4d4d4',
                      padding: 12,
                      borderRadius: 6,
                      overflow: 'auto',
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
                  <Button
                    icon={<CopyOutlined />}
                    style={{ marginBottom: 8 }}
                    onClick={() => copyText(claudeCodeSnippet, 'Claude Code 配置')}
                  >
                    复制 Claude Code JSON
                  </Button>
                  <pre
                    style={{
                      background: '#1e1e1e',
                      color: '#d4d4d4',
                      padding: 12,
                      borderRadius: 6,
                      overflow: 'auto',
                    }}
                  >
                    {claudeCodeSnippet}
                  </pre>
                </div>
              ),
            },
          ]}
        />
      </Card>

      <Modal
        title="生成 MCP Bearer Token"
        open={createOpen}
        onOk={handleCreate}
        onCancel={() => setCreateOpen(false)}
      >
        <Form form={form} layout="vertical" initialValues={{ policy_id: 'low' }}>
          <Form.Item name="name" label="凭证名称" rules={[{ required: true }]}>
            <Input placeholder="例如 cursor-laptop / ops-readonly" />
          </Form.Item>
          <Form.Item
            name="policy_id"
            label="绑定安全策略档位"
            rules={[{ required: true, message: '请选择策略档位' }]}
          >
            <Select
              options={policies.map((p) => ({
                value: p.id,
                label: `${p.name} — ${p.description.slice(0, 24)}...`,
              }))}
            />
          </Form.Item>
          <Form.Item name="allowed_workspaces" label="允许访问的工作空间（留空表示全部）">
            <Select
              mode="multiple"
              placeholder="默认不限，可指定 1 个或多个工作空间"
              options={workspaces.map((w) => ({
                value: w.name,
                label: `${w.name} (${w.permission})`,
              }))}
            />
          </Form.Item>
          <Form.Item name="expires_in_days" label="有效天数（留空表示永不过期）">
            <InputNumber min={1} max={3650} style={{ width: '100%' }} />
          </Form.Item>
          <Form.Item name="ip_whitelist" label="IP 白名单（可选，输入后回车）">
            <Select mode="tags" placeholder="例如 127.0.0.1" />
          </Form.Item>
        </Form>
      </Modal>
    </Space>
  );
};
