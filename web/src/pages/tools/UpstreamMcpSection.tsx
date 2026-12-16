import React, { useCallback, useEffect, useState } from 'react';
import {
  Button,
  Card,
  Col,
  Form,
  Input,
  InputNumber,
  Modal,
  Popconfirm,
  Row,
  Select,
  Space,
  Switch,
  Tag,
  Tooltip,
  message,
} from 'antd';
import {
  ApiOutlined,
  DeleteOutlined,
  EditOutlined,
  PlusOutlined,
  ReloadOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import {
  PolicyProfile,
  UpstreamMcpItem,
  UpstreamPolicyMode,
  UpstreamPolicyRule,
  apiFetch,
} from '../../api';

interface UpstreamMcpSectionProps {
  activePolicy: PolicyProfile;
  onUpdatePolicy: (updater: (p: PolicyProfile) => PolicyProfile) => void;
}

const UPSTREAM_MODE_OPTIONS: { value: UpstreamPolicyMode; label: string }[] = [
  { value: 'deny_all', label: '全部禁止（最安全）' },
  { value: 'readonly_only', label: '仅只读工具（readOnlyHint）' },
  { value: 'allowlist', label: '按白名单放行' },
  { value: 'allow_all', label: '全部放行（仍受黑名单与全局只读约束）' },
];

export const UpstreamMcpSection: React.FC<UpstreamMcpSectionProps> = ({
  activePolicy,
  onUpdatePolicy,
}) => {
  const [upstreams, setUpstreams] = useState<UpstreamMcpItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [refreshingId, setRefreshingId] = useState<string | null>(null);
  const [modalOpen, setModalOpen] = useState(false);
  const [editing, setEditing] = useState<UpstreamMcpItem | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [form] = Form.useForm();
  const transportWatch = Form.useWatch('transport', form) || 'http';

  const loadUpstreams = useCallback(async () => {
    setLoading(true);
    try {
      const list = await apiFetch<UpstreamMcpItem[]>('/api/admin/upstreams');
      setUpstreams(list);
    } catch (e: any) {
      message.error(`加载上游 MCP 失败：${e.message}`);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    loadUpstreams();
  }, [loadUpstreams]);

  const openCreateModal = (preset?: 'freefall') => {
    setEditing(null);
    form.resetFields();
    if (preset === 'freefall') {
      form.setFieldsValue({
        id: 'freefall',
        name: 'Freefall 桌面代理',
        tool_prefix: 'freefall',
        transport: 'http',
        url: 'http://127.0.0.1:8766/mcp',
        auth_token: '',
        timeout_secs: 30,
        enabled: true,
      });
    } else {
      form.setFieldsValue({
        transport: 'http',
        timeout_secs: 30,
        enabled: true,
      });
    }
    setModalOpen(true);
  };

  const openEditModal = (u: UpstreamMcpItem) => {
    setEditing(u);
    form.setFieldsValue({
      id: u.id,
      name: u.name,
      tool_prefix: u.tool_prefix,
      transport: u.transport,
      url: u.url || '',
      auth_token: '',
      clear_auth_token: false,
      command: u.command || '',
      args_text: (u.args || []).join(' '),
      timeout_secs: u.timeout_secs || 30,
      enabled: u.enabled,
    });
    setModalOpen(true);
  };

  const handleSaveModal = async () => {
    try {
      const vals = await form.validateFields();
      setSubmitting(true);
      const args = (vals.args_text || '')
        .trim()
        .split(/\s+/)
        .filter((s: string) => s.length > 0);

      const payload: Record<string, any> = {
        id: vals.id,
        name: vals.name,
        tool_prefix: vals.tool_prefix,
        transport: vals.transport,
        url: vals.transport === 'http' ? vals.url : undefined,
        auth_token: vals.transport === 'http' && vals.auth_token ? vals.auth_token : undefined,
        clear_auth_token: !!vals.clear_auth_token,
        command: vals.transport === 'stdio' ? vals.command : undefined,
        args: vals.transport === 'stdio' ? args : [],
        timeout_secs: vals.timeout_secs || 30,
        enabled: vals.enabled !== false,
      };

      if (editing) {
        await apiFetch(`/api/admin/upstreams/${encodeURIComponent(editing.id)}`, {
          method: 'PUT',
          body: JSON.stringify(payload),
        });
        message.success(`已更新上游 MCP「${vals.name}」`);
      } else {
        await apiFetch('/api/admin/upstreams', {
          method: 'POST',
          body: JSON.stringify(payload),
        });
        message.success(`已添加上游 MCP「${vals.name}」`);
      }
      setModalOpen(false);
      await loadUpstreams();
    } catch (e: any) {
      if (e?.errorFields) return;
      message.error(e.message);
    } finally {
      setSubmitting(false);
    }
  };

  const handleRefresh = async (id: string) => {
    setRefreshingId(id);
    try {
      const res = await apiFetch<{ ok: boolean; upstream: UpstreamMcpItem }>(
        `/api/admin/upstreams/${encodeURIComponent(id)}/refresh`,
        { method: 'POST' },
      );
      message.success(`连接成功，已发现 ${res.upstream.runtime.tools.length} 个工具`);
      await loadUpstreams();
    } catch (e: any) {
      message.warning(`探测失败：${e.message}`);
      await loadUpstreams();
    } finally {
      setRefreshingId(null);
    }
  };

  const handleDelete = async (id: string) => {
    try {
      await apiFetch(`/api/admin/upstreams/${encodeURIComponent(id)}`, { method: 'DELETE' });
      message.success(`已删除上游 MCP「${id}」`);
      await loadUpstreams();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const defaultMode: UpstreamPolicyMode = activePolicy.default_upstream_mode || 'deny_all';
  const rules = activePolicy.upstream_rules || {};

  const updateUpstreamRule = (upstreamId: string, patch: Partial<UpstreamPolicyRule>) => {
    onUpdatePolicy((p) => {
      const prevRules = p.upstream_rules || {};
      const cur: UpstreamPolicyRule = prevRules[upstreamId] || {
        mode: p.default_upstream_mode || 'deny_all',
        allowed_tools: [],
        denied_tools: [],
      };
      return {
        ...p,
        upstream_rules: {
          ...prevRules,
          [upstreamId]: { ...cur, ...patch },
        },
      };
    });
  };

  const renderStatusTag = (status: string, latency?: number | null) => {
    if (status === 'connected') {
      return (
        <Tag color="success" style={{ margin: 0 }}>
          已连接{latency != null ? ` (${latency}ms)` : ''}
        </Tag>
      );
    }
    if (status === 'error') {
      return (
        <Tag color="error" style={{ margin: 0 }}>
          连接异常
        </Tag>
      );
    }
    if (status === 'disabled') {
      return <Tag style={{ margin: 0 }}>已停用</Tag>;
    }
    return (
      <Tag color="default" style={{ margin: 0 }}>
        未探测
      </Tag>
    );
  };

  return (
    <Card
      size="small"
      title={
        <Space size={8}>
          <ApiOutlined />
          <span>上游 MCP 聚合代理 &amp; 当前方案授权</span>
          <Tag color="blue" style={{ margin: 0 }}>
            {upstreams.length} 个上游
          </Tag>
        </Space>
      }
      extra={
        <Space size={8}>
          <Button
            size="small"
            icon={<ThunderboltOutlined />}
            onClick={() => openCreateModal('freefall')}
          >
            快速接入 Freefall
          </Button>
          <Button
            size="small"
            type="primary"
            icon={<PlusOutlined />}
            onClick={() => openCreateModal()}
          >
            添加上游 MCP
          </Button>
        </Space>
      }
    >
      <Space direction="vertical" size={14} style={{ width: '100%' }}>
        <Row gutter={[16, 12]} align="middle">
          <Col xs={24} md={12}>
            <div className="text-13 fw-500 text-primary" style={{ marginBottom: 4 }}>
              当前权限方案默认上游策略
            </div>
            <div className="text-12 text-secondary">
              当某个上游 MCP 未单独配置规则时生效（修改后点击页面底部「保存方案」生效）。
            </div>
          </Col>
          <Col xs={24} md={12}>
            <Select
              style={{ width: '100%' }}
              value={defaultMode}
              options={UPSTREAM_MODE_OPTIONS}
              onChange={(val: UpstreamPolicyMode) =>
                onUpdatePolicy((p) => ({ ...p, default_upstream_mode: val }))
              }
            />
          </Col>
        </Row>

        {upstreams.length === 0 ? (
          <div
            className="surface-subtle text-12 text-secondary"
            style={{ padding: 14, borderRadius: 8 }}
          >
            尚未挂载任何上游 MCP Server。你可以点击右上角「快速接入 Freefall」或「添加上游 MCP」，将本机
            <code className="font-mono"> freefall mcp --http 127.0.0.1:8766 </code>
            或其他 HTTP / Stdio MCP 工具聚合进来，并统一受本后台权限策略、审计日志和紧急熔断管控。
          </div>
        ) : (
          <Space direction="vertical" size={10} style={{ width: '100%' }}>
            {upstreams.map((u) => {
              const rule: UpstreamPolicyRule = rules[u.id] || {
                mode: defaultMode,
                allowed_tools: [],
                denied_tools: [],
              };
              const discoveredToolOptions = u.runtime.tools.map((t) => ({
                label: `${t.name}${t.read_only_hint ? ' [只读]' : ' [可写]'}`,
                value: t.name,
              }));

              return (
                <div
                  key={u.id}
                  className="surface-subtle"
                  style={{ padding: 12, borderRadius: 8, display: 'flex', flexDirection: 'column', gap: 10 }}
                >
                  <div
                    style={{
                      display: 'flex',
                      justifyContent: 'space-between',
                      alignItems: 'center',
                      flexWrap: 'wrap',
                      gap: 8,
                    }}
                  >
                    <Space size={8} wrap>
                      <span className="text-14 fw-600 text-primary">{u.name}</span>
                      <Tag style={{ margin: 0 }} className="font-mono">
                        {u.tool_prefix}__*
                      </Tag>
                      <Tag color="geekblue" style={{ margin: 0 }}>
                        {u.transport.toUpperCase()}
                      </Tag>
                      {renderStatusTag(u.runtime.status, u.runtime.latency_ms)}
                      <span className="text-12 text-secondary font-mono">
                        {u.transport === 'http'
                          ? u.url
                          : `${u.command || ''} ${(u.args || []).join(' ')}`.trim()}
                      </span>
                    </Space>
                    <Space size={4}>
                      <Tooltip title="立即探测连接并拉取工具列表">
                        <Button
                          size="small"
                          icon={<ReloadOutlined />}
                          loading={refreshingId === u.id}
                          onClick={() => handleRefresh(u.id)}
                        >
                          探测
                        </Button>
                      </Tooltip>
                      <Button
                        size="small"
                        icon={<EditOutlined />}
                        onClick={() => openEditModal(u)}
                      >
                        编辑
                      </Button>
                      <Popconfirm
                        title={`确认删除上游 MCP「${u.name}」？`}
                        okText="确认删除"
                        okButtonProps={{ danger: true }}
                        cancelText="取消"
                        onConfirm={() => handleDelete(u.id)}
                      >
                        <Button size="small" danger icon={<DeleteOutlined />} />
                      </Popconfirm>
                    </Space>
                  </div>

                  {u.runtime.last_error && (
                    <div className="text-12 text-danger">最近错误：{u.runtime.last_error}</div>
                  )}

                  {u.runtime.tools.length > 0 && (
                    <Space size={6} wrap>
                      <span className="text-12 text-secondary">
                        已发现 {u.runtime.tools.length} 个工具：
                      </span>
                      {u.runtime.tools.map((t) => (
                        <Tooltip key={t.name} title={t.description || t.prefixed_name}>
                          <Tag
                            color={t.read_only_hint ? 'default' : 'orange'}
                            style={{ margin: 0 }}
                            className="font-mono"
                          >
                            {t.name}
                          </Tag>
                        </Tooltip>
                      ))}
                    </Space>
                  )}

                  <Row gutter={[12, 8]}>
                    <Col xs={24} md={8}>
                      <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                        本方案对该上游的授权模式
                      </div>
                      <Select
                        size="small"
                        style={{ width: '100%' }}
                        value={rule.mode}
                        options={UPSTREAM_MODE_OPTIONS}
                        onChange={(val: UpstreamPolicyMode) =>
                          updateUpstreamRule(u.id, { mode: val })
                        }
                      />
                    </Col>
                    <Col xs={24} md={8}>
                      <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                        白名单工具（仅“按白名单放行”生效，支持前缀*）
                      </div>
                      <Select
                        size="small"
                        mode="tags"
                        style={{ width: '100%' }}
                        disabled={rule.mode !== 'allowlist'}
                        value={rule.allowed_tools}
                        options={discoveredToolOptions}
                        placeholder="选择或输入远端工具名"
                        onChange={(vals) => updateUpstreamRule(u.id, { allowed_tools: vals })}
                      />
                    </Col>
                    <Col xs={24} md={8}>
                      <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                        黑名单工具（最高优先级禁止）
                      </div>
                      <Select
                        size="small"
                        mode="tags"
                        style={{ width: '100%' }}
                        value={rule.denied_tools}
                        options={discoveredToolOptions}
                        placeholder="例如 freefall_act"
                        onChange={(vals) => updateUpstreamRule(u.id, { denied_tools: vals })}
                      />
                    </Col>
                  </Row>
                </div>
              );
            })}
          </Space>
        )}
      </Space>

      <Modal
        title={editing ? `编辑上游 MCP：${editing.name}` : '添加上游 MCP Server'}
        open={modalOpen}
        onCancel={() => setModalOpen(false)}
        onOk={handleSaveModal}
        confirmLoading={submitting}
        okText="保存并探测"
        cancelText="取消"
        width={560}
      >
        <Form form={form} layout="vertical">
          <Row gutter={12}>
            <Col span={12}>
              <Form.Item
                name="name"
                label="显示名称"
                rules={[{ required: true, message: '请输入显示名称' }]}
              >
                <Input placeholder="例如 Freefall 桌面代理" />
              </Form.Item>
            </Col>
            <Col span={12}>
              <Form.Item
                name="tool_prefix"
                label="工具前缀（暴露为 前缀__工具名）"
                rules={[{ required: true, message: '请输入英文前缀' }]}
              >
                <Input placeholder="例如 freefall" />
              </Form.Item>
            </Col>
          </Row>

          {!editing && (
            <Form.Item name="id" label="唯一 ID（留空自动根据名称生成）">
              <Input placeholder="例如 freefall" />
            </Form.Item>
          )}

          <Row gutter={12}>
            <Col span={12}>
              <Form.Item name="transport" label="传输方式">
                <Select
                  options={[
                    { value: 'http', label: 'Streamable HTTP（推荐）' },
                    { value: 'stdio', label: '本地 Stdio 子进程' },
                  ]}
                />
              </Form.Item>
            </Col>
            <Col span={6}>
              <Form.Item name="timeout_secs" label="超时 (秒)">
                <InputNumber min={5} max={180} style={{ width: '100%' }} />
              </Form.Item>
            </Col>
            <Col span={6}>
              <Form.Item name="enabled" label="启用" valuePropName="checked">
                <Switch />
              </Form.Item>
            </Col>
          </Row>

          {transportWatch === 'http' ? (
            <>
              <Form.Item
                name="url"
                label="HTTP MCP 端点 URL"
                rules={[{ required: true, message: '请输入 http:// 或 https:// 地址' }]}
              >
                <Input placeholder="http://127.0.0.1:8766/mcp" />
              </Form.Item>
              <Form.Item
                name="auth_token"
                label={
                  editing?.has_auth_token
                    ? `Bearer Token（已配置 ${editing.auth_token_preview}，留空保持不变）`
                    : 'Bearer Token（可选，如 FREEFALL_MCP_TOKEN）'
                }
              >
                <Input.Password placeholder="留空表示无鉴权或保持原 Token" />
              </Form.Item>
              {editing?.has_auth_token && (
                <Form.Item name="clear_auth_token" valuePropName="checked">
                  <Switch checkedChildren="清除原 Token" unCheckedChildren="保留原 Token" />
                </Form.Item>
              )}
            </>
          ) : (
            <>
              <Form.Item
                name="command"
                label="可执行命令"
                rules={[{ required: true, message: '请输入命令，如 freefall 或 npx' }]}
              >
                <Input placeholder="例如 freefall" />
              </Form.Item>
              <Form.Item name="args_text" label="命令行参数（空格分隔）">
                <Input placeholder="例如 mcp" />
              </Form.Item>
            </>
          )}
        </Form>
      </Modal>
    </Card>
  );
};
