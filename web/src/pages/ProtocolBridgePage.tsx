import React, { useCallback, useEffect, useMemo, useState } from 'react';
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
  Switch,
  Tag,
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
import {
  CodeBlock,
  CopyText,
  EmptyState,
  FilterBar,
  MetricInline,
  MetricRow,
  PageHeader,
  StatusChip,
} from '../components/ui';
import styles from './devPages.module.css';
import wbStyles from './plugins/pluginWorkbench.module.css';

function methodPillClass(method: string): string {
  const m = (method || 'GET').toUpperCase();
  if (m === 'POST') return `${wbStyles.methodPill} ${wbStyles.methodPost}`;
  if (m === 'PUT' || m === 'PATCH') return `${wbStyles.methodPill} ${wbStyles.methodPut}`;
  if (m === 'DELETE') return `${wbStyles.methodPill} ${wbStyles.methodDelete}`;
  return `${wbStyles.methodPill} ${wbStyles.methodGet}`;
}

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

export function ProtocolBridgePage() {
  const [bridges, setBridges] = useState<RestBridgeItem[]>([]);
  const [bridgeSearch, setBridgeSearch] = useState('');
  const [bridgeMethodFilter, setBridgeMethodFilter] = useState<string>('ALL');
  const [tokens, setTokens] = useState<TokenItem[]>([]);
  const [selectedTokenId, setSelectedTokenId] = useState<string>('');
  const [openApiTestOutput, setOpenApiTestOutput] = useState<string>('');
  const [openApiTesting, setOpenApiTesting] = useState(false);

  const [toolGroups, setToolGroups] = useState<{ id: string; name: string }[]>([]);
  const [jsonlGroup, setJsonlGroup] = useState<string>('');
  const [jsonlProfile, setJsonlProfile] = useState<string>('coding-core');
  const [jsonlLoading, setJsonlLoading] = useState(false);
  const [jsonlData, setJsonlData] = useState<{
    prompt: string;
    tool_count: number;
    char_count: number;
    estimated_tokens: number;
  } | null>(null);

  const [modalOpen, setModalOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [addingPresets, setAddingPresets] = useState(false);
  const [form] = Form.useForm();
  const watchedId = Form.useWatch('id', form) as string | undefined;
  const watchedUrlTpl = Form.useWatch('url_template', form) as string | undefined;
  const watchedBodyTpl = Form.useWatch('body_template', form) as string | undefined;
  const liveExtractedParams = useMemo(() => {
    const set = new Set<string>();
    const re = /\{([a-zA-Z0-9_]+)\}/g;
    for (const src of [watchedUrlTpl || '', watchedBodyTpl || '']) {
      let m: RegExpExecArray | null;
      while ((m = re.exec(src)) !== null) {
        set.add(m[1]);
      }
    }
    return Array.from(set);
  }, [watchedUrlTpl, watchedBodyTpl]);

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
  const sseUrl = jsonlGroup ? `${origin}/sse/g/${jsonlGroup}` : `${origin}/sse`;
  const presets = buildPresets(origin);

  const activeTokens = tokens.filter((t) => !t.revoked && t.token);
  const selectedToken = activeTokens.find((t) => t.id === selectedTokenId)?.token || '';

  const loadJsonlPrompt = useCallback(async (group: string, profile: string) => {
    setJsonlLoading(true);
    try {
      const params = new URLSearchParams();
      if (group) params.set('group', group);
      if (profile) params.set('profile', profile);
      const res = await apiFetch<{
        prompt: string;
        tool_count: number;
        char_count: number;
        estimated_tokens: number;
      }>(`/api/admin/protocol-bridge/jsonl-prompt?${params.toString()}`);
      setJsonlData(res);
    } catch {
      // ignore
    } finally {
      setJsonlLoading(false);
    }
  }, []);

  const load = useCallback(async () => {
    try {
      const [list, tokList, groupsList] = await Promise.all([
        apiFetch<RestBridgeItem[]>('/api/admin/protocol-bridge/rest-tools'),
        apiFetch<TokenItem[]>('/api/admin/tokens'),
        apiFetch<{ id: string; name: string }[]>('/api/admin/tool-groups').catch(() => []),
      ]);
      setBridges(list || []);
      setTokens(tokList || []);
      setToolGroups(groupsList || []);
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

  useEffect(() => {
    void loadJsonlPrompt(jsonlGroup, jsonlProfile);
  }, [jsonlGroup, jsonlProfile, loadJsonlPrompt]);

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

  const handleToggleBridge = async (item: RestBridgeItem, nextEnabled: boolean) => {
    try {
      await apiFetch(`/api/admin/protocol-bridge/rest-tools/${encodeURIComponent(item.id)}`, {
        method: 'PUT',
        body: JSON.stringify({ ...item, enabled: nextEnabled }),
      });
      message.success(nextEnabled ? `已启用 rest__${item.id}` : `已停用 rest__${item.id}`);
      load();
    } catch (e: any) {
      message.error(e.message || '切换失败');
    }
  };

  const filteredBridges = useMemo(() => {
    const q = bridgeSearch.trim().toLowerCase();
    return bridges.filter((b) => {
      if (bridgeMethodFilter !== 'ALL' && b.method.toUpperCase() !== bridgeMethodFilter) {
        return false;
      }
      if (!q) return true;
      return (
        b.id.toLowerCase().includes(q) ||
        b.url_template.toLowerCase().includes(q) ||
        (b.description || '').toLowerCase().includes(q)
      );
    });
  }, [bridges, bridgeSearch, bridgeMethodFilter]);

  const enabledBridgeCount = useMemo(() => bridges.filter((b) => b.enabled).length, [bridges]);

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="协议桥接网关"
        description="提供 Legacy SSE 兼容端点、JSONL Prompt 导出、MCP → OpenAPI 3.1 映射，以及声明式 REST → MCP 零代码包装。"
        actions={
          <Button
            size="small"
            icon={<QuestionCircleOutlined />}
            onClick={() => setFlowOpen(true)}
          >
            使用场景流程图
          </Button>
        }
      />

      <div className={wbStyles.telemetryStrip}>
        <MetricRow>
          <MetricInline label="REST 桥接工具" value={bridges.length} />
          <MetricInline label="已启用" value={enabledBridgeCount} />
          <MetricInline label="可用 MCP 令牌" value={activeTokens.length} />
        </MetricRow>
        <CopyText text={sseUrl} mono />
      </div>

      <Card
        size="small"
        title={
          <Space size={8}>
            <ApiOutlined />
            <span>网页 AI 兼容桥接：Legacy SSE 端点（直连 MCP-SuperAssistant）与 JSONL Prompt 导出</span>
          </Space>
        }
      >
        <div className="mb-stack-12">
          <div className="mb-text-xs mb-muted">
            原生提供标准 <strong>Legacy SSE</strong> 兼容端点（<code>/sse</code> 与{' '}
            <code>/sse/g/&lt;分组&gt;</code>），支持 MCP-SuperAssistant 等浏览器扩展直接连接，无需额外运行 Node.js Proxy；同时支持一键导出紧凑的 <strong>JSONL 工具调用 Prompt</strong> 供无原生 MCP 的网页聊天降级使用。
          </div>
          <Space wrap size={10}>
            <Tag color="blue">SSE 端点：{sseUrl}</Tag>
            <Button
              size="small"
              icon={<CopyOutlined />}
              onClick={() => {
                const full = selectedToken ? `${sseUrl}?token=${selectedToken}` : sseUrl;
                void navigator.clipboard?.writeText(full);
                message.success('已复制 Legacy SSE 端点地址');
              }}
            >
              复制 SSE 地址{selectedToken ? '（含令牌）' : ''}
            </Button>
            <Select
              size="small"
              className={styles.w180Min}
              value={jsonlProfile}
              onChange={setJsonlProfile}
              options={[
                { label: 'Profile: daily-office (日常办公)', value: 'daily-office' },
                { label: 'Profile: coding-core', value: 'coding-core' },
                { label: 'Profile: ops-readonly', value: 'ops-readonly' },
                { label: 'Profile: patrol-only', value: 'patrol-only' },
                { label: 'Profile: desktop-rpa', value: 'desktop-rpa' },
                { label: 'Profile: full (全部)', value: 'full' },
              ]}
            />
            <Select
              size="small"
              className={styles.w180Min}
              allowClear
              placeholder="按虚拟分组筛选（可选）"
              value={jsonlGroup || undefined}
              onChange={(v) => setJsonlGroup(v || '')}
              options={toolGroups.map((g) => ({ label: `分组: ${g.name}`, value: g.id }))}
            />
            <Button
              size="small"
              type="primary"
              loading={jsonlLoading}
              icon={<CopyOutlined />}
              onClick={() => {
                if (!jsonlData?.prompt) return;
                void navigator.clipboard?.writeText(jsonlData.prompt);
                message.success(
                  `已复制 JSONL Prompt（${jsonlData.tool_count} 工具，约 ${jsonlData.estimated_tokens} tokens）`
                );
              }}
            >
              一键复制 JSONL Prompt
            </Button>
          </Space>
          {jsonlData && (
            <div className="mb-stack-4">
              <div className="mb-text-xs mb-muted">
                当前范围包含 <strong>{jsonlData.tool_count}</strong> 个工具，共{' '}
                <strong>{jsonlData.char_count.toLocaleString()}</strong> 字符，约{' '}
                <strong>{jsonlData.estimated_tokens.toLocaleString()}</strong> tokens。
              </div>
              <CodeBlock code={jsonlData.prompt} language="json" />
            </div>
          )}
        </div>
      </Card>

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
            icon={<QuestionCircleOutlined />}
            onClick={() => setFlowOpen(true)}
          >
            使用场景流程图
          </Button>
        }
      >
        <div className="mb-stack-12">
          <div className="mb-text-xs mb-muted">
            自动将当前 MCP 令牌权限允许的所有工具映射为标准 OpenAPI 3.1 POST 接口（注意：需要用「权限 → 连接」里的 <strong>MCP 令牌</strong>，不是管理员登录密码）。
          </div>
          <Space wrap size={10}>
            <Select
              size="small"
              className={styles.w180Min}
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
          {openApiTestOutput && <CodeBlock code={openApiTestOutput} language="json" />}
        </div>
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
            <Button size="small" type="primary" icon={<PlusOutlined />} onClick={openCreate}>
              新增 REST 工具
            </Button>
          </Space>
        }
      >
        {bridges.length === 0 ? (
          <EmptyState
            title="暂无声明式 REST 工具"
            description="点击「一键添加 3 个测试案例」即可体验本地离线与公网 GET/POST 零代码桥接。"
            action={
              <Button
                type="primary"
                icon={<ExperimentOutlined />}
                loading={addingPresets}
                onClick={handleInstallPresets}
              >
                一键添加 3 个测试案例
              </Button>
            }
          />
        ) : (
          <div className="mb-stack-12">
            <FilterBar
              searchValue={bridgeSearch}
              searchPlaceholder="搜索工具 ID、URL 模板或描述…"
              onSearchChange={setBridgeSearch}
              chips={[
                { key: 'ALL', label: '全部', count: bridges.length },
                {
                  key: 'GET',
                  label: 'GET',
                  count: bridges.filter((b) => b.method.toUpperCase() === 'GET').length,
                },
                {
                  key: 'POST',
                  label: 'POST',
                  count: bridges.filter((b) => b.method.toUpperCase() === 'POST').length,
                },
                {
                  key: 'PUT',
                  label: 'PUT',
                  count: bridges.filter((b) => b.method.toUpperCase() === 'PUT').length,
                },
                {
                  key: 'DELETE',
                  label: 'DELETE',
                  count: bridges.filter((b) => b.method.toUpperCase() === 'DELETE').length,
                },
              ]}
              activeChip={bridgeMethodFilter}
              onChipChange={setBridgeMethodFilter}
              hasActiveFilter={bridgeMethodFilter !== 'ALL' || Boolean(bridgeSearch.trim())}
              onClear={() => {
                setBridgeMethodFilter('ALL');
                setBridgeSearch('');
              }}
              resultCount={filteredBridges.length}
              resultUnit="个工具"
            />

            {filteredBridges.length === 0 ? (
              <EmptyState
                title="没有匹配的 REST 工具"
                description="试试清空筛选条件或调整搜索关键词。"
              />
            ) : (
              <div className="mb-stack-8">
                {filteredBridges.map((b) => (
                  <div
                    key={b.id}
                    className={`${wbStyles.bridgeCard} ${!b.enabled ? wbStyles.bridgeCardDisabled : ''}`}
                  >
                    <div className={wbStyles.bridgeHead}>
                      <div className="mb-row-wrap">
                        <span className={methodPillClass(b.method)}>{b.method.toUpperCase()}</span>
                        <CopyText text={`rest__${b.id}`} mono />
                        <StatusChip tone={b.enabled ? 'success' : 'neutral'}>
                          {b.enabled ? '已启用' : '已停用'}
                        </StatusChip>
                        <StatusChip tone={b.read_only_hint ? 'accent' : 'warning'}>
                          {b.read_only_hint ? '只读安全' : '写操作'}
                        </StatusChip>
                        <StatusChip tone="neutral">{b.timeout_secs}s 超时</StatusChip>
                      </div>
                      <div className="mb-row">
                        <Switch
                          size="small"
                          checked={b.enabled}
                          onChange={(checked) => void handleToggleBridge(b, checked)}
                        />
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
                          okText="确认删除"
                          cancelText="取消"
                          okButtonProps={{ danger: true }}
                          onConfirm={() => handleDelete(b.id)}
                        >
                          <Button size="small" danger icon={<DeleteOutlined />} />
                        </Popconfirm>
                      </div>
                    </div>
                    <div className={wbStyles.bridgeUrl}>{b.url_template}</div>
                    {b.description && <div className="mb-text-xs mb-muted">{b.description}</div>}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </Card>

      <Modal
        title={testTarget ? `在线测试 REST 桥接：rest__${testTarget.id}` : '在线测试'}
        open={!!testTarget}
        onCancel={() => setTestTarget(null)}
        footer={[
          <Button
            key="curl"
            icon={<CopyOutlined />}
            onClick={() => {
              if (!testTarget) return;
              let parsed: Record<string, string> = {};
              try {
                parsed = JSON.parse(testArgsJson || '{}');
              } catch {
                // fallback to raw template
              }
              const renderTpl = (tpl: string) =>
                tpl.replace(/\{([a-zA-Z0-9_]+)\}/g, (m, k) =>
                  parsed[k] !== undefined ? String(parsed[k]) : m
                );
              const finalUrl = renderTpl(testTarget.url_template);
              const method = testTarget.method.toUpperCase();
              const parts = [`curl -X ${method}`, `'${finalUrl}'`];
              if (testTarget.body_template && method !== 'GET') {
                const body = renderTpl(testTarget.body_template).replace(/'/g, "'\\''");
                parts.push(`-H 'Content-Type: application/json'`, `-d '${body}'`);
              }
              void navigator.clipboard?.writeText(parts.join(' '));
              message.success('已复制 cURL 命令');
            }}
          >
            复制 cURL
          </Button>,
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
          <div className="mb-stack-12">
            <div className="mb-text-xs mb-muted mb-mono">
              {testTarget.method.toUpperCase()} {testTarget.url_template}
            </div>
            <div>
              <div className="mb-row-between">
                <div className={`mb-text-xs mb-muted ${styles.mb4}`}>
                  调用参数（JSON 对象，对应 URL / Body 中的 {'{param}'} 占位符，Ctrl/Cmd+Enter 发送）：
                </div>
                <Space size={4}>
                  <Button
                    size="small"
                    type="text"
                    onClick={() => {
                      try {
                        setTestArgsJson(JSON.stringify(JSON.parse(testArgsJson || '{}'), null, 2));
                      } catch {
                        message.error('JSON 语法错误，无法格式化');
                      }
                    }}
                  >
                    格式化
                  </Button>
                  <Button size="small" type="text" onClick={() => setTestArgsJson('{}')}>
                    重置
                  </Button>
                </Space>
              </div>
              <Input.TextArea
                rows={4}
                className={styles.monoTextarea}
                value={testArgsJson}
                onChange={(e) => setTestArgsJson(e.target.value)}
                onKeyDown={(e) => {
                  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
                    e.preventDefault();
                    void handleRunRestTest();
                  }
                }}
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
                {testResult.result && <CodeBlock code={testResult.result} language="json" />}
              </>
            )}
          </div>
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
          <Space size={12} className={styles.fullWidth}>
            <Form.Item name="method" label="HTTP 方法" className={styles.w120}>
              <Select
                options={['GET', 'POST', 'PUT', 'PATCH', 'DELETE'].map((m) => ({
                  label: m,
                  value: m,
                }))}
              />
            </Form.Item>
            <Form.Item name="timeout_secs" label="超时 (秒)" className={styles.w120}>
              <InputNumber min={3} max={120} className={styles.fullWidth} />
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
          {(watchedId || liveExtractedParams.length > 0) && (
            <div className={wbStyles.previewPillBox}>
              <div className="mb-row-wrap">
                {watchedId && <StatusChip tone="accent">MCP 工具名: rest__{watchedId}</StatusChip>}
                {liveExtractedParams.length > 0 ? (
                  <>
                    <span className="mb-text-xs mb-muted">自动提取参数：</span>
                    {liveExtractedParams.map((p) => (
                      <StatusChip key={p} tone="neutral">
                        {p}
                      </StatusChip>
                    ))}
                  </>
                ) : (
                  <span className="mb-text-xs mb-muted">无路径/请求体占位符参数</span>
                )}
              </div>
            </div>
          )}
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
            <QuestionCircleOutlined className="mb-accent" />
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
        <div className="mb-stack-16">
          <div className={styles.flowBox}>
            <div className={`mb-row ${styles.mb12}`}>
              <Tag color="blue" className={styles.m0}>方向一</Tag>
              <strong>MCP → OpenAPI 3.1 REST（把本机 MCP 能力“外放”给不支持 MCP 的工具）</strong>
            </div>

            <div className={styles.flowRow}>
              <div className={`${styles.flowNode} ${styles.flowNodeAccent}`}>
                <div className="mb-text-sm mb-fw-600">外部 HTTP 客户端</div>
                <div className={`mb-text-xs mb-muted ${styles.mt4}`}>
                  Open WebUI · Dify · n8n · 苹果快捷指令 · 业务脚本
                </div>
              </div>

              <div className={styles.flowArrowCol}>
                <div>POST /api/openapi/tools</div>
                <div className={styles.flowArrowGlyph}>━━━▶</div>
                <div>Bearer MCP Token</div>
              </div>

              <div className={`${styles.flowNode} ${styles.flowNodeSuccess}`}>
                <div className="mb-text-sm mb-fw-600">mcp-server-box 协议桥接</div>
                <div className={`mb-text-xs mb-muted ${styles.mt4}`}>
                  策略门禁 → HITL 实时审批 → 自动出参脱敏 → 审计记录
                </div>
              </div>

              <div className={styles.flowArrowCol}>
                <div>受控执行</div>
                <div className={styles.flowArrowGlyph}>━━▶</div>
                <div>JSON 返回</div>
              </div>

              <div className={styles.flowNode}>
                <div className="mb-text-sm mb-fw-600">本机与扩展工具</div>
                <div className={`mb-text-xs mb-muted ${styles.mt4}`}>
                  文件读写 · Shell · 任务 · 桌面自动化 · 上游 MCP
                </div>
              </div>
            </div>

            <div className={styles.flowScenesGrid}>
              <div className={styles.flowSceneCard}>
                <strong>场景 1 · Open WebUI / Dify：</strong> 导入 <code>/api/openapi/openapi.json</code>，秒级接入本机工具。
              </div>
              <div className={styles.flowSceneCard}>
                <strong>场景 2 · 手机快捷指令：</strong> 用普通 HTTP POST 远程触发本机脚本或查任务进度。
              </div>
              <div className={styles.flowSceneCard}>
                <strong>场景 3 · 自动化编排：</strong> n8n / Webhook 无需适配 MCP SDK，直接调用。
              </div>
            </div>
          </div>

          <div className={styles.flowBox}>
            <div className={`mb-row ${styles.mb12}`}>
              <Tag color="purple" className={styles.m0}>方向二</Tag>
              <strong>REST API → MCP 工具（零代码把现有 HTTP 接口“收编”给 AI 调用）</strong>
            </div>

            <div className={styles.flowRow}>
              <div className={styles.flowNode}>
                <div className="mb-text-sm mb-fw-600">MCP AI 客户端</div>
                <div className={`mb-text-xs mb-muted ${styles.mt4}`}>
                  Gemini · Claude · Cursor · VS Code Copilot
                </div>
              </div>

              <div className={styles.flowArrowCol}>
                <div>调用 MCP 工具</div>
                <div className={styles.flowArrowGlyph}>━━━▶</div>
                <div><code>rest__&lt;id&gt;</code></div>
              </div>

              <div className={`${styles.flowNode} ${styles.flowNodeWarning}`}>
                <div className="mb-text-sm mb-fw-600">声明式模板渲染与安全闸门</div>
                <div className={`mb-text-xs mb-muted ${styles.mt4}`}>
                  {'{param}'} URL 编码防注入 → 只读检查 → HITL 审批 → 出参脱敏
                </div>
              </div>

              <div className={styles.flowArrowCol}>
                <div>HTTP 请求</div>
                <div className={styles.flowArrowGlyph}>━━▶</div>
                <div>GET / POST</div>
              </div>

              <div className={`${styles.flowNode} ${styles.flowNodeAccent}`}>
                <div className="mb-text-sm mb-fw-600">目标 REST 服务</div>
                <div className={`mb-text-xs mb-muted ${styles.mt4}`}>
                  公司内网 ERP · 监控告警 · 飞书/钉钉 Webhook · 公网 API
                </div>
              </div>
            </div>

            <div className={styles.flowScenesGrid}>
              <div className={styles.flowSceneCard}>
                <strong>场景 1 · 内网老系统：</strong> 不用写 MCP Server 代码，填个 URL 模板就让 AI 查订单/查日志。
              </div>
              <div className={styles.flowSceneCard}>
                <strong>场景 2 · 消息通知：</strong> 配置 POST + JSON 模板，让 AI 任务完工后自动发群机器人通知。
              </div>
              <div className={styles.flowSceneCard}>
                <strong>场景 3 · 统一安全脱敏：</strong> 外部 API 返回的敏感 Token/手机号会自动打码后再交给大模型。
              </div>
            </div>
          </div>

          <Alert
            type="info"
            showIcon
            message="一句话选型速记"
            description={
              <div className="mb-text-xs">
                想让 <strong>非 MCP 工具（Dify / Open WebUI / 快捷指令 / 脚本）</strong> 调本机 → 用 <strong>方向一（MCP → OpenAPI）</strong>；
                想让 <strong>AI（Gemini / Claude / Cursor）</strong> 零代码调现有 HTTP 接口 → 用 <strong>方向二（REST → MCP）</strong>。
              </div>
            }
          />
        </div>
      </Modal>
    </div>
  );
}
