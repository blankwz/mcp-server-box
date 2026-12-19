import React, { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Empty,
  Form,
  Input,
  InputNumber,
  Modal,
  Popconfirm,
  Select,
  Space,
  Switch,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  ApiOutlined,
  CopyOutlined,
  DeleteOutlined,
  EditOutlined,
  ExperimentOutlined,
  ExportOutlined,
  PlayCircleOutlined,
  PlusOutlined,
  QuestionCircleOutlined,
} from '@ant-design/icons';
import { TokenItem, apiFetch } from '../api';

interface RestBridgeItem {
  id: string;
  description: string;
  method: string;
  url_template: string;
  headers: Record<string, string>;
  params: string[];
  body_template: string;
  enabled: boolean;
  read_only_hint: boolean;
  timeout_secs: number;
}

interface PresetExample {
  label: string;
  item: RestBridgeItem;
  sampleArgs: Record<string, string>;
}

function buildPresets(origin: string): PresetExample[] {
  return [
    {
      label: '本地离线测试（OAuth 元数据）',
      item: {
        id: 'local_oauth_meta',
        description: '查询本机 mcp-server-box 的 OAuth 元数据（100% 离线必通测试案例）',
        method: 'GET',
        url_template: `${origin}/.well-known/oauth-protected-resource`,
        headers: {},
        params: [],
        body_template: '',
        enabled: true,
        read_only_hint: true,
        timeout_secs: 10,
      },
      sampleArgs: {},
    },
    {
      label: '公网 GET 路径参数测试（Todo）',
      item: {
        id: 'demo_todo_get',
        description: '查询 JSONPlaceholder 待办条目，验证 {id} 路径参数替换',
        method: 'GET',
        url_template: 'https://jsonplaceholder.typicode.com/todos/{id}',
        headers: {},
        params: ['id'],
        body_template: '',
        enabled: true,
        read_only_hint: true,
        timeout_secs: 15,
      },
      sampleArgs: { id: '1' },
    },
    {
      label: '公网 POST JSON 模板测试（Httpbin）',
      item: {
        id: 'demo_httpbin_post',
        description: '向 httpbin.org 发送 POST JSON 请求，验证 {msg} 请求体模板替换',
        method: 'POST',
        url_template: 'https://httpbin.org/post',
        headers: {},
        params: ['msg'],
        body_template: '{"message": "{msg}", "source": "mcp-server-box"}',
        enabled: true,
        read_only_hint: true,
        timeout_secs: 20,
      },
      sampleArgs: { msg: 'hello from mcp-server-box' },
    },
  ];
}

function extractPlaceholders(item: RestBridgeItem): string[] {
  const set = new Set<string>(item.params || []);
  const re = /\{([a-zA-Z0-9_]+)\}/g;
  for (const src of [item.url_template, item.body_template]) {
    let m: RegExpExecArray | null;
    while ((m = re.exec(src || '')) !== null) {
      set.add(m[1]);
    }
  }
  return Array.from(set);
}

export const ProtocolBridgePage: React.FC = () => {
  const [bridges, setBridges] = useState<RestBridgeItem[]>([]);
  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [selectedTokenId, setSelectedTokenId] = useState<string>('');
  const [openApiTestOutput, setOpenApiTestOutput] = useState<string>('');
  const [openApiTesting, setOpenApiTesting] = useState(false);

  const [modalOpen, setModalOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [addingPresets, setAddingPresets] = useState(false);
  const [form] = Form.useForm();

  const [testTarget, setTestTarget] = useState<RestBridgeItem | null>(null);
  const [testArgsJson, setTestArgsJson] = useState<string>('{}');
  const [testRunning, setTestRunning] = useState(false);
  const [flowOpen, setFlowOpen] = useState(false);
  const [testResult, setTestResult] = useState<{
    ok: boolean;
    status?: number;
    rendered_url?: string;
    duration_ms?: number;
    result?: string;
    error?: string;
  } | null>(null);

  const origin = window.location.origin;
  const openApiUrl = `${origin}/api/openapi/openapi.json`;
  const docsUrl = `${origin}/api/openapi/docs`;
  const presets = buildPresets(origin);

  const activeTokens = tokens.filter((t) => !t.revoked && t.token);
  const selectedToken = activeTokens.find((t) => t.id === selectedTokenId)?.token || '';

  const load = useCallback(async () => {
    try {
      const [list, tokList] = await Promise.all([
        apiFetch<RestBridgeItem[]>('/api/admin/protocol-bridge/rest-tools'),
        apiFetch<TokenItem[]>('/api/admin/tokens'),
      ]);
      setBridges(list || []);
      setTokens(tokList || []);
      const valid = (tokList || []).filter((t) => !t.revoked && t.token);
      if (valid.length > 0) {
        setSelectedTokenId((prev) => prev || valid[0].id);
      }
    } catch (e: any) {
      message.error(e.message);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const handleQuickOpenApiTest = async () => {
    if (!selectedToken) {
      message.warning('请先在「权限 → 连接」创建一个有效的 MCP 令牌');
      return;
    }
    setOpenApiTesting(true);
    setOpenApiTestOutput('');
    try {
      const res = await fetch('/api/openapi/tools/workspace_list', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Authorization: `Bearer ${selectedToken}`,
        },
        body: '{}',
      });
      const data = await res.json();
      setOpenApiTestOutput(JSON.stringify(data, null, 2));
      if (res.ok) {
        message.success('OpenAPI 桥接测试成功（已调用 workspace_list）');
      } else {
        message.error(data.error || `HTTP ${res.status}`);
      }
    } catch (e: any) {
      setOpenApiTestOutput(String(e?.message || e));
      message.error('调用失败');
    } finally {
      setOpenApiTesting(false);
    }
  };

  const handleOpenDocsWithToken = () => {
    const target = selectedToken
      ? `${docsUrl}#token=${encodeURIComponent(selectedToken)}`
      : docsUrl;
    window.open(target, '_blank', 'noopener,noreferrer');
  };

  const handleInstallPresets = async () => {
    setAddingPresets(true);
    let added = 0;
    try {
      for (const p of presets) {
        if (bridges.some((b) => b.id === p.item.id)) continue;
        await apiFetch('/api/admin/protocol-bridge/rest-tools', {
          method: 'POST',
          body: JSON.stringify(p.item),
        });
        added += 1;
      }
      if (added > 0) {
        message.success(`已添加 ${added} 个可直接运行的测试案例，点击右侧「测试」即可验证`);
      } else {
        message.info('3 个内置测试案例均已存在');
      }
      load();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setAddingPresets(false);
    }
  };

  const openCreate = () => {
    setEditingId(null);
    form.setFieldsValue({
      id: '',
      description: '',
      method: 'GET',
      url_template: 'https://jsonplaceholder.typicode.com/todos/{id}',
      body_template: '',
      enabled: true,
      read_only_hint: true,
      timeout_secs: 20,
    });
    setModalOpen(true);
  };

  const openEdit = (item: RestBridgeItem) => {
    setEditingId(item.id);
    form.setFieldsValue(item);
    setModalOpen(true);
  };

  const openTestModal = (item: RestBridgeItem) => {
    setTestTarget(item);
    setTestResult(null);
    const preset = presets.find((p) => p.item.id === item.id);
    if (preset) {
      setTestArgsJson(JSON.stringify(preset.sampleArgs, null, 2));
    } else {
      const ph = extractPlaceholders(item);
      const initObj: Record<string, string> = {};
      ph.forEach((k) => {
        initObj[k] = '';
      });
      setTestArgsJson(JSON.stringify(initObj, null, 2));
    }
  };

  const handleRunRestTest = async () => {
    if (!testTarget) return;
    let parsedArgs: Record<string, any> = {};
    try {
      parsedArgs = JSON.parse(testArgsJson || '{}');
    } catch {
      message.error('参数必须是合法的 JSON 对象');
      return;
    }
    setTestRunning(true);
    setTestResult(null);
    try {
      const res = await apiFetch<any>(
        `/api/admin/protocol-bridge/rest-tools/${encodeURIComponent(testTarget.id)}/test`,
        {
          method: 'POST',
          body: JSON.stringify({ arguments: parsedArgs }),
        }
      );
      setTestResult(res);
      message.success(`请求成功 (HTTP ${res.status}, ${res.duration_ms} ms)`);
    } catch (e: any) {
      setTestResult({ ok: false, error: e.message });
      message.error(e.message);
    } finally {
      setTestRunning(false);
    }
  };

  const handleSave = async () => {
    try {
      const vals = await form.validateFields();
      setSaving(true);
      const payload = {
        ...vals,
        headers: vals.headers || {},
        params: vals.params || [],
      };
      if (editingId) {
        await apiFetch(`/api/admin/protocol-bridge/rest-tools/${encodeURIComponent(editingId)}`, {
          method: 'PUT',
          body: JSON.stringify(payload),
        });
        message.success('REST 桥接工具已更新');
      } else {
        await apiFetch('/api/admin/protocol-bridge/rest-tools', {
          method: 'POST',
          body: JSON.stringify(payload),
        });
        message.success('REST 桥接工具已创建（将自动作为 rest__<id> 暴露给 MCP）');
      }
      setModalOpen(false);
      load();
    } catch (e: any) {
      if (e?.message) message.error(e.message);
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async (id: string) => {
    try {
      await apiFetch(`/api/admin/protocol-bridge/rest-tools/${encodeURIComponent(id)}`, {
        method: 'DELETE',
      });
      message.success('已删除 REST 桥接工具');
      load();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  return (
    <Space direction="vertical" size={16} style={{ width: '100%' }}>
      <Card
        size="small"
        title={
          <Space size={8}>
            <ApiOutlined />
            <span>方向一：MCP → OpenAPI 3.1 REST 接口（适配 Open WebUI / Dify / 快捷指令）</span>
          </Space>
        }
        extra={
          <Button
            size="small"
            shape="round"
            icon={<QuestionCircleOutlined />}
            onClick={() => setFlowOpen(true)}
          >
            使用场景流程图
          </Button>
        }
      >
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          <div className="text-12 text-secondary">
            自动将当前 MCP 令牌权限允许的所有工具映射为标准 OpenAPI 3.1 POST 接口（注意：需要用「权限 → 连接」里的 <strong>MCP 令牌</strong>，不是管理员登录密码）。
          </div>
          <Space wrap size={10}>
            <Select
              size="small"
              style={{ minWidth: 180 }}
              value={selectedTokenId || undefined}
              placeholder="选择测试用 MCP 令牌"
              options={activeTokens.map((t) => ({ label: t.name, value: t.id }))}
              onChange={setSelectedTokenId}
            />
            <Button
              size="small"
              type="primary"
              icon={<PlayCircleOutlined />}
              loading={openApiTesting}
              onClick={handleQuickOpenApiTest}
            >
              一键实测调用 (workspace_list)
            </Button>
            <Button
              size="small"
              icon={<ExportOutlined />}
              onClick={handleOpenDocsWithToken}
            >
              打开调试页并自动填入令牌
            </Button>
            <Button
              size="small"
              icon={<CopyOutlined />}
              onClick={() => {
                navigator.clipboard?.writeText(openApiUrl);
                message.success('已复制 OpenAPI JSON 地址');
              }}
            >
              复制 Schema URL
            </Button>
          </Space>
          {openApiTestOutput && (
            <pre
              style={{
                margin: 0,
                padding: 10,
                borderRadius: 6,
                background: 'var(--bg-subtle, rgba(0,0,0,0.04))',
                maxHeight: 220,
                overflow: 'auto',
                fontSize: 12,
              }}
            >
              {openApiTestOutput}
            </pre>
          )}
        </Space>
      </Card>

      <Card
        size="small"
        title="方向二：REST API → MCP 工具（零代码将外部/内部 HTTP 接口包装为 rest__<id>）"
        extra={
          <Space size={8}>
            <Button
              size="small"
              icon={<ExperimentOutlined />}
              loading={addingPresets}
              onClick={handleInstallPresets}
            >
              一键添加 3 个测试案例
            </Button>
            <Button type="primary" size="small" icon={<PlusOutlined />} onClick={openCreate}>
              新增 REST 工具
            </Button>
          </Space>
        }
      >
        {bridges.length === 0 ? (
          <Empty
            image={Empty.PRESENTED_IMAGE_SIMPLE}
            description="暂无声明式 REST 工具。可点击右上角「一键添加 3 个测试案例」立即体验本地离线与公网 GET/POST 桥接。"
          />
        ) : (
          <Space direction="vertical" size={10} style={{ width: '100%' }}>
            {bridges.map((b) => (
              <div
                key={b.id}
                style={{
                  padding: '10px 12px',
                  borderRadius: 8,
                  border: '1px solid var(--border-subtle, #f0f0f0)',
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  gap: 12,
                  flexWrap: 'wrap',
                }}
              >
                <Space direction="vertical" size={3}>
                  <Space size={6} wrap>
                    <Typography.Text code strong>
                      rest__{b.id}
                    </Typography.Text>
                    <Tag color="geekblue">{b.method.toUpperCase()}</Tag>
                    <Tag color={b.enabled ? 'green' : 'default'}>
                      {b.enabled ? '已启用' : '已停用'}
                    </Tag>
                    {b.read_only_hint ? <Tag color="cyan">只读安全</Tag> : <Tag color="orange">写操作</Tag>}
                  </Space>
                  <div className="text-12 text-secondary font-mono">{b.url_template}</div>
                  {b.description && <div className="text-12 text-secondary">{b.description}</div>}
                </Space>
                <Space size={6}>
                  <Button
                    size="small"
                    type="primary"
                    ghost
                    icon={<PlayCircleOutlined />}
                    onClick={() => openTestModal(b)}
                  >
                    在线测试
                  </Button>
                  <Button size="small" icon={<EditOutlined />} onClick={() => openEdit(b)}>
                    编辑
                  </Button>
                  <Popconfirm
                    title={`确定删除 REST 桥接工具 rest__${b.id} 吗？`}
                    onConfirm={() => handleDelete(b.id)}
                  >
                    <Button size="small" danger icon={<DeleteOutlined />} />
                  </Popconfirm>
                </Space>
              </div>
            ))}
          </Space>
        )}
      </Card>

      <Modal
        title={testTarget ? `在线测试 REST 桥接：rest__${testTarget.id}` : '在线测试'}
        open={!!testTarget}
        onCancel={() => setTestTarget(null)}
        footer={[
          <Button key="close" onClick={() => setTestTarget(null)}>
            关闭
          </Button>,
          <Button
            key="run"
            type="primary"
            icon={<PlayCircleOutlined />}
            loading={testRunning}
            onClick={handleRunRestTest}
          >
            发送测试请求
          </Button>,
        ]}
        width={640}
      >
        {testTarget && (
          <Space direction="vertical" size={12} style={{ width: '100%' }}>
            <div className="text-12 text-secondary font-mono">
              {testTarget.method.toUpperCase()} {testTarget.url_template}
            </div>
            <div>
              <div className="text-12 text-secondary" style={{ marginBottom: 4 }}>
                调用参数（JSON 对象，对应 URL / Body 中的 {'{param}'} 占位符）：
              </div>
              <Input.TextArea
                rows={4}
                style={{ fontFamily: 'monospace' }}
                value={testArgsJson}
                onChange={(e) => setTestArgsJson(e.target.value)}
              />
            </div>
            {testResult && (
              <>
                <Alert
                  type={testResult.ok ? 'success' : 'error'}
                  showIcon
                  message={
                    testResult.ok
                      ? `HTTP ${testResult.status} · 耗时 ${testResult.duration_ms} ms`
                      : `调用失败：${testResult.error}`
                  }
                  description={testResult.rendered_url && <code>{testResult.rendered_url}</code>}
                />
                {testResult.result && (
                  <pre
                    style={{
                      margin: 0,
                      padding: 10,
                      borderRadius: 6,
                      background: 'var(--bg-subtle, rgba(0,0,0,0.04))',
                      maxHeight: 260,
                      overflow: 'auto',
                      fontSize: 12,
                    }}
                  >
                    {testResult.result}
                  </pre>
                )}
              </>
            )}
          </Space>
        )}
      </Modal>

      <Modal
        title={editingId ? `编辑 REST 工具 (rest__${editingId})` : '新增声明式 REST → MCP 工具'}
        open={modalOpen}
        onCancel={() => setModalOpen(false)}
        onOk={handleSave}
        confirmLoading={saving}
        destroyOnClose
      >
        <Form form={form} layout="vertical" size="small">
          <Form.Item
            name="id"
            label="工具 ID（暴露为 rest__<id>）"
            rules={[{ required: true, message: '请输入英文 ID，如 demo_todo_get' }]}
          >
            <Input disabled={!!editingId} placeholder="例如 demo_todo_get" />
          </Form.Item>
          <Form.Item name="description" label="工具描述（展示给 AI）">
            <Input placeholder="例如 查询待办条目详情" />
          </Form.Item>
          <Space size={12} style={{ width: '100%' }}>
            <Form.Item name="method" label="HTTP 方法" style={{ width: 120 }}>
              <Select
                options={['GET', 'POST', 'PUT', 'PATCH', 'DELETE'].map((m) => ({
                  label: m,
                  value: m,
                }))}
              />
            </Form.Item>
            <Form.Item name="timeout_secs" label="超时 (秒)" style={{ width: 120 }}>
              <InputNumber min={3} max={120} style={{ width: '100%' }} />
            </Form.Item>
          </Space>
          <Form.Item
            name="url_template"
            label="URL 模板（支持 {param} 自动提取为 MCP 参数）"
            rules={[{ required: true, message: '请输入目标 URL' }]}
          >
            <Input placeholder="https://jsonplaceholder.typicode.com/todos/{id}" />
          </Form.Item>
          <Form.Item name="body_template" label="JSON 请求体模板（可选，支持 {param} 替换）">
            <Input.TextArea rows={3} placeholder='{"message": "{msg}", "source": "mcp-server-box"}' />
          </Form.Item>
          <Space size={24}>
            <Form.Item name="enabled" label="启用" valuePropName="checked">
              <Switch />
            </Form.Item>
            <Form.Item name="read_only_hint" label="标记为只读安全（允许在全局只读模式下调用）" valuePropName="checked">
              <Switch />
            </Form.Item>
          </Space>
        </Form>
      </Modal>

      <Modal
        title={
          <Space size={8}>
            <QuestionCircleOutlined style={{ color: '#1677ff' }} />
            <span>协议桥接网关 · 双向使用场景与数据流程图</span>
          </Space>
        }
        open={flowOpen}
        onCancel={() => setFlowOpen(false)}
        footer={
          <Button type="primary" onClick={() => setFlowOpen(false)}>
            知道了
          </Button>
        }
        width={880}
      >
        <div style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
          {/* Direction 1 Flowchart */}
          <div
            style={{
              padding: 16,
              borderRadius: 10,
              border: '1px solid var(--border-secondary, #e5e7eb)',
              background: 'var(--bg-subtle, rgba(22, 119, 255, 0.03))',
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 12 }}>
              <Tag color="blue" style={{ margin: 0, fontWeight: 600 }}>方向一</Tag>
              <strong>MCP → OpenAPI 3.1 REST（把本机 MCP 能力“外放”给不支持 MCP 的工具）</strong>
            </div>

            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: 8,
                flexWrap: 'wrap',
              }}
            >
              <div
                style={{
                  flex: '1 1 180px',
                  padding: '10px 12px',
                  borderRadius: 8,
                  border: '1px solid #91caff',
                  background: 'rgba(22, 119, 255, 0.08)',
                }}
              >
                <div style={{ fontWeight: 600, fontSize: 13 }}>外部 HTTP 客户端</div>
                <div className="text-12 text-secondary" style={{ marginTop: 4 }}>
                  Open WebUI · Dify · n8n · 苹果快捷指令 · 业务脚本
                </div>
              </div>

              <div style={{ textAlign: 'center', minWidth: 96, fontSize: 11 }} className="text-secondary">
                <div>POST /api/openapi/tools</div>
                <div style={{ fontSize: 16, lineHeight: '14px', color: '#1677ff' }}>━━━▶</div>
                <div>Bearer MCP Token</div>
              </div>

              <div
                style={{
                  flex: '1 1 200px',
                  padding: '10px 12px',
                  borderRadius: 8,
                  border: '1px solid #b7eb8f',
                  background: 'rgba(82, 196, 26, 0.08)',
                }}
              >
                <div style={{ fontWeight: 600, fontSize: 13 }}>mcp-server-box 协议桥接</div>
                <div className="text-12 text-secondary" style={{ marginTop: 4 }}>
                  策略门禁 → HITL 实时审批 → 自动出参脱敏 → 审计记录
                </div>
              </div>

              <div style={{ textAlign: 'center', minWidth: 64, fontSize: 11 }} className="text-secondary">
                <div>受控执行</div>
                <div style={{ fontSize: 16, lineHeight: '14px', color: '#52c41a' }}>━━▶</div>
                <div>JSON 返回</div>
              </div>

              <div
                style={{
                  flex: '1 1 170px',
                  padding: '10px 12px',
                  borderRadius: 8,
                  border: '1px solid #d3adf7',
                  background: 'rgba(114, 46, 209, 0.08)',
                }}
              >
                <div style={{ fontWeight: 600, fontSize: 13 }}>本机与扩展工具</div>
                <div className="text-12 text-secondary" style={{ marginTop: 4 }}>
                  文件读写 · Shell · 任务 · 桌面自动化 · 上游 MCP
                </div>
              </div>
            </div>

            <div
              style={{
                display: 'grid',
                gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))',
                gap: 8,
                marginTop: 12,
                fontSize: 12,
              }}
            >
              <div style={{ padding: '6px 10px', borderRadius: 6, background: 'rgba(0,0,0,0.03)' }}>
                <strong>场景 1 · Open WebUI / Dify：</strong> 导入 <code>/api/openapi/openapi.json</code>，秒级接入本机工具。
              </div>
              <div style={{ padding: '6px 10px', borderRadius: 6, background: 'rgba(0,0,0,0.03)' }}>
                <strong>场景 2 · 手机快捷指令：</strong> 用普通 HTTP POST 远程触发本机脚本或查任务进度。
              </div>
              <div style={{ padding: '6px 10px', borderRadius: 6, background: 'rgba(0,0,0,0.03)' }}>
                <strong>场景 3 · 自动化编排：</strong> n8n / Webhook 无需适配 MCP SDK，直接调用。
              </div>
            </div>
          </div>

          {/* Direction 2 Flowchart */}
          <div
            style={{
              padding: 16,
              borderRadius: 10,
              border: '1px solid var(--border-secondary, #e5e7eb)',
              background: 'var(--bg-subtle, rgba(114, 46, 209, 0.03))',
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 12 }}>
              <Tag color="purple" style={{ margin: 0, fontWeight: 600 }}>方向二</Tag>
              <strong>REST API → MCP 工具（零代码把现有 HTTP 接口“收编”给 AI 调用）</strong>
            </div>

            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: 8,
                flexWrap: 'wrap',
              }}
            >
              <div
                style={{
                  flex: '1 1 170px',
                  padding: '10px 12px',
                  borderRadius: 8,
                  border: '1px solid #d3adf7',
                  background: 'rgba(114, 46, 209, 0.08)',
                }}
              >
                <div style={{ fontWeight: 600, fontSize: 13 }}>MCP AI 客户端</div>
                <div className="text-12 text-secondary" style={{ marginTop: 4 }}>
                  Gemini · Claude · Cursor · VS Code Copilot
                </div>
              </div>

              <div style={{ textAlign: 'center', minWidth: 86, fontSize: 11 }} className="text-secondary">
                <div>调用 MCP 工具</div>
                <div style={{ fontSize: 16, lineHeight: '14px', color: '#722ed1' }}>━━━▶</div>
                <div><code>rest__&lt;id&gt;</code></div>
              </div>

              <div
                style={{
                  flex: '1 1 210px',
                  padding: '10px 12px',
                  borderRadius: 8,
                  border: '1px solid #ffd591',
                  background: 'rgba(250, 140, 22, 0.08)',
                }}
              >
                <div style={{ fontWeight: 600, fontSize: 13 }}>声明式模板渲染与安全闸门</div>
                <div className="text-12 text-secondary" style={{ marginTop: 4 }}>
                  {'{param}'} URL 编码防注入 → 只读检查 → HITL 审批 → 出参脱敏
                </div>
              </div>

              <div style={{ textAlign: 'center', minWidth: 68, fontSize: 11 }} className="text-secondary">
                <div>HTTP 请求</div>
                <div style={{ fontSize: 16, lineHeight: '14px', color: '#fa8c16' }}>━━▶</div>
                <div>GET / POST</div>
              </div>

              <div
                style={{
                  flex: '1 1 170px',
                  padding: '10px 12px',
                  borderRadius: 8,
                  border: '1px solid #87e8de',
                  background: 'rgba(19, 194, 194, 0.08)',
                }}
              >
                <div style={{ fontWeight: 600, fontSize: 13 }}>目标 REST 服务</div>
                <div className="text-12 text-secondary" style={{ marginTop: 4 }}>
                  公司内网 ERP · 监控告警 · 飞书/钉钉 Webhook · 公网 API
                </div>
              </div>
            </div>

            <div
              style={{
                display: 'grid',
                gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))',
                gap: 8,
                marginTop: 12,
                fontSize: 12,
              }}
            >
              <div style={{ padding: '6px 10px', borderRadius: 6, background: 'rgba(0,0,0,0.03)' }}>
                <strong>场景 1 · 内网老系统：</strong> 不用写 MCP Server 代码，填个 URL 模板就让 AI 查订单/查日志。
              </div>
              <div style={{ padding: '6px 10px', borderRadius: 6, background: 'rgba(0,0,0,0.03)' }}>
                <strong>场景 2 · 消息通知：</strong> 配置 POST + JSON 模板，让 AI 任务完工后自动发群机器人通知。
              </div>
              <div style={{ padding: '6px 10px', borderRadius: 6, background: 'rgba(0,0,0,0.03)' }}>
                <strong>场景 3 · 统一安全脱敏：</strong> 外部 API 返回的敏感 Token/手机号会自动打码后再交给大模型。
              </div>
            </div>
          </div>

          <Alert
            type="info"
            showIcon
            message="一句话选型速记"
            description={
              <div style={{ fontSize: 12 }}>
                想让 <strong>非 MCP 工具（Dify / Open WebUI / 快捷指令 / 脚本）</strong> 调本机 → 用 <strong>方向一（MCP → OpenAPI）</strong>；
                想让 <strong>AI（Gemini / Claude / Cursor）</strong> 零代码调现有 HTTP 接口 → 用 <strong>方向二（REST → MCP）</strong>。
              </div>
            }
          />
        </div>
      </Modal>
    </Space>
  );
};
