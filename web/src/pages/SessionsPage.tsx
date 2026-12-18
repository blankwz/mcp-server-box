import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Badge,
  Button,
  Card,
  Col,
  Collapse,
  Descriptions,
  Drawer,
  Empty,
  Input,
  Popconfirm,
  Row,
  Segmented,
  Select,
  Space,
  Statistic,
  Switch,
  Table,
  Tabs,
  Tag,
  Tooltip,
  Typography,
  message,
} from 'antd';
import type { ColumnsType } from 'antd/es/table';
import {
  BarChartOutlined,
  CloudServerOutlined,
  DeleteOutlined,
  DownloadOutlined,
  EyeOutlined,
  MessageOutlined,
  ReloadOutlined,
  RobotOutlined,
  SearchOutlined,
  SettingOutlined,
  ThunderboltOutlined,
  UnorderedListOutlined,
} from '@ant-design/icons';
import { WorkspaceItem, apiFetch, getAdminToken } from '../api';
import { PageHeader, RelativeTime } from '../components/ui';
import { useNavigation } from '../utils/navigation';

interface TokenTotals {
  calls: number;
  errors: number;
  input_tokens: number;
  output_tokens: number;
  cache_read: number;
  cache_write: number;
  cache_write_1h: number;
  reasoning_tokens: number;
  all_tokens: number;
  no_cache_tokens: number;
  cache_covered_calls: number;
  cache_unknown_calls: number;
  hit_rate: number | null;
  cost_usd: number;
}

interface McpSessionSummary {
  session_key: string;
  title: string;
  workspace: string;
  task_id: string;
  source_agent: string;
  thread_count: number;
  conversation_count: number;
  models: string[];
  totals: TokenTotals;
  mcp_tool_calls: number;
  mcp_tool_duration_ms: number;
  mcp_payload_bytes: number;
  est_mcp_tokens: number;
  first_at: string;
  last_at: string;
}

interface AgentConversationRecord {
  id: number;
  timestamp: string;
  workspace: string;
  source_agent: string;
  token_name: string;
  session_key: string;
  direction: string;
  summary: string;
  content: string;
  task_mode: string;
  task_id: string;
}

interface OrchestratorThreadRecord {
  id: string;
  session_key: string;
  magpie_session: string;
  workspace: string;
  task_id: string;
  role: string;
  model: string;
  title: string;
  messages_json: string;
  turn_count: number;
  created_at: string;
  updated_at: string;
}

interface OrchestratorCallRecord {
  id: number;
  timestamp: string;
  session_key: string;
  thread_id: string;
  magpie_session: string;
  workspace: string;
  task_id: string;
  source_agent: string;
  role: string;
  model: string;
  provider: string;
  input_tokens: number;
  output_tokens: number;
  cache_read: number;
  cache_write: number;
  cache_write_1h: number;
  reasoning_tokens: number;
  cache_unknown: boolean;
  cost_usd: number;
  duration_ms: number;
  status: string;
  error_message?: string | null;
  prompt_preview: string;
  response_preview: string;
  hit_rate: number | null;
  all_tokens: number;
  no_cache_tokens: number;
}

interface McpSessionDetail {
  summary: McpSessionSummary;
  conversations: AgentConversationRecord[];
  threads: OrchestratorThreadRecord[];
  calls: OrchestratorCallRecord[];
}

interface ModelUsageRow {
  model: string;
  provider: string;
  totals: TokenTotals;
}

interface UsageOverview {
  totals: TokenTotals;
  session_count: number;
  thread_count: number;
  by_model: ModelUsageRow[];
  top_sessions: McpSessionSummary[];
}

function fmtTokens(n: number): string {
  if (!Number.isFinite(n) || n <= 0) return '0';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n);
}

function fmtHitRate(rate: number | null): string {
  if (rate === null || rate === undefined || Number.isNaN(rate)) return '—';
  return `${(rate * 100).toFixed(1)}%`;
}

function fmtDurationMs(ms: number): string {
  if (!ms || ms <= 0) return '0ms';
  if (ms >= 60_000) return `${(ms / 60_000).toFixed(1)}m`;
  if (ms >= 1000) return `${(ms / 1000).toFixed(1)}s`;
  return `${ms}ms`;
}

function fmtBytes(b: number): string {
  if (!b || b <= 0) return '0 B';
  if (b >= 1024 * 1024) return `${(b / (1024 * 1024)).toFixed(1)} MB`;
  if (b >= 1024) return `${(b / 1024).toFixed(1)} KB`;
  return `${b} B`;
}

function fmtCost(usd: number): string {
  if (!usd || usd <= 0) return '$0.00';
  if (usd < 0.01) return `$${usd.toFixed(4)}`;
  return `$${usd.toFixed(2)}`;
}

function renderTokenBreakdownTooltip(t: {
  input_tokens: number;
  output_tokens: number;
  cache_read: number;
  cache_write: number;
  cache_write_1h?: number;
  reasoning_tokens?: number;
}) {
  return (
    <div style={{ fontSize: 12, lineHeight: 1.7 }}>
      <div>未命中输入 (Input)：{t.input_tokens.toLocaleString()}</div>
      <div>输出 (Output)：{t.output_tokens.toLocaleString()}</div>
      <div>缓存读取 (Cache Read)：{t.cache_read.toLocaleString()}</div>
      <div>
        缓存写入 (Cache Write)：{t.cache_write.toLocaleString()}
        {t.cache_write_1h ? `（1h: ${t.cache_write_1h.toLocaleString()}）` : ''}
      </div>
      {t.reasoning_tokens ? (
        <div>推理 (Reasoning)：{t.reasoning_tokens.toLocaleString()}</div>
      ) : null}
    </div>
  );
}

function hitRateColor(rate: number | null): string | undefined {
  if (rate === null) return undefined;
  if (rate >= 0.7) return 'green';
  if (rate >= 0.3) return 'blue';
  return 'orange';
}

export const SessionsPage: React.FC = () => {
  const { navigate } = useNavigation();
  const [activeTab, setActiveTab] = useState<'sessions' | 'usage' | 'requests'>('sessions');
  const [range, setRange] = useState<string>('all');
  const [withCache, setWithCache] = useState<boolean>(true);
  const [wsFilter, setWsFilter] = useState<string>('');
  const [keyword, setKeyword] = useState<string>('');
  const [sortBy, setSortBy] = useState<string>('recent');
  const [workspaces, setWorkspaces] = useState<string[]>([]);

  const [sessions, setSessions] = useState<McpSessionSummary[]>([]);
  const [sessionsLoading, setSessionsLoading] = useState(false);

  const [overview, setOverview] = useState<UsageOverview | null>(null);
  const [usageLoading, setUsageLoading] = useState(false);

  const [requests, setRequests] = useState<OrchestratorCallRecord[]>([]);
  const [requestsTotal, setRequestsTotal] = useState(0);
  const [requestsPage, setRequestsPage] = useState(1);
  const [requestsPageSize, setRequestsPageSize] = useState(20);
  const [requestsLoading, setRequestsLoading] = useState(false);
  const [modelFilter, setModelFilter] = useState<string>('');

  const [detailOpen, setDetailOpen] = useState(false);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detail, setDetail] = useState<McpSessionDetail | null>(null);

  useEffect(() => {
    apiFetch<WorkspaceItem[]>('/api/admin/workspaces')
      .then((list) => setWorkspaces((list || []).map((w) => w.name).sort()))
      .catch(() => {});
  }, []);

  const loadSessions = useCallback(async () => {
    setSessionsLoading(true);
    try {
      const qs = new URLSearchParams();
      if (wsFilter) qs.set('workspace', wsFilter);
      if (keyword.trim()) qs.set('q', keyword.trim());
      if (range !== 'all') qs.set('range', range);
      qs.set('with_cache', String(withCache));
      qs.set('sort_by', sortBy);
      const res = await apiFetch<{ sessions: McpSessionSummary[] }>(
        `/api/admin/sessions?${qs.toString()}`
      );
      setSessions(res.sessions || []);
    } catch (e: any) {
      message.error(`加载会话列表失败：${e.message}`);
    } finally {
      setSessionsLoading(false);
    }
  }, [wsFilter, keyword, range, withCache, sortBy]);

  const loadUsage = useCallback(async () => {
    setUsageLoading(true);
    try {
      const qs = new URLSearchParams();
      if (wsFilter) qs.set('workspace', wsFilter);
      if (range !== 'all') qs.set('range', range);
      qs.set('with_cache', String(withCache));
      const res = await apiFetch<UsageOverview>(`/api/admin/usage/overview?${qs.toString()}`);
      setOverview(res);
    } catch (e: any) {
      message.error(`加载用量总览失败：${e.message}`);
    } finally {
      setUsageLoading(false);
    }
  }, [wsFilter, range, withCache]);

  const loadRequests = useCallback(async () => {
    setRequestsLoading(true);
    try {
      const qs = new URLSearchParams();
      if (wsFilter) qs.set('workspace', wsFilter);
      if (modelFilter) qs.set('model', modelFilter);
      if (range !== 'all') qs.set('range', range);
      qs.set('limit', String(requestsPageSize));
      qs.set('offset', String((requestsPage - 1) * requestsPageSize));
      const res = await apiFetch<{ requests: OrchestratorCallRecord[]; total: number }>(
        `/api/admin/usage/requests?${qs.toString()}`
      );
      setRequests(res.requests || []);
      setRequestsTotal(res.total || 0);
    } catch (e: any) {
      message.error(`加载调用明细失败：${e.message}`);
    } finally {
      setRequestsLoading(false);
    }
  }, [wsFilter, modelFilter, range, requestsPage, requestsPageSize]);

  useEffect(() => {
    if (activeTab === 'sessions') loadSessions();
    else if (activeTab === 'usage') loadUsage();
    else loadRequests();
  }, [activeTab, loadSessions, loadUsage, loadRequests]);

  const openSessionDetail = async (sessionKey: string) => {
    setDetailOpen(true);
    setDetailLoading(true);
    setDetail(null);
    try {
      const res = await apiFetch<McpSessionDetail>(
        `/api/admin/sessions/${encodeURIComponent(sessionKey)}`
      );
      setDetail(res);
    } catch (e: any) {
      message.error(`加载会话详情失败：${e.message}`);
      setDetailOpen(false);
    } finally {
      setDetailLoading(false);
    }
  };

  const handleDeleteSession = async (sessionKey: string) => {
    try {
      await apiFetch(`/api/admin/sessions/${encodeURIComponent(sessionKey)}`, {
        method: 'DELETE',
      });
      message.success('已删除该 MCP 会话记录');
      if (detail?.summary.session_key === sessionKey) {
        setDetailOpen(false);
        setDetail(null);
      }
      loadSessions();
    } catch (e: any) {
      message.error(`删除失败：${e.message}`);
    }
  };

  const handleExportCsv = async () => {
    try {
      const qs = new URLSearchParams();
      if (wsFilter) qs.set('workspace', wsFilter);
      if (modelFilter) qs.set('model', modelFilter);
      if (range !== 'all') qs.set('range', range);
      qs.set('format', 'csv');
      const token = getAdminToken();
      const resp = await fetch(`/api/admin/usage/requests?${qs.toString()}`, {
        headers: token ? { Authorization: `Bearer ${token}` } : {},
      });
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      const blob = await resp.blob();
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `mcp-usage-requests-${range}.csv`;
      a.click();
      URL.revokeObjectURL(url);
    } catch (e: any) {
      message.error(`导出 CSV 失败：${e.message}`);
    }
  };

  const availableModels = useMemo(() => {
    const s = new Set<string>();
    (overview?.by_model || []).forEach((m) => s.add(m.model));
    sessions.forEach((sess) => sess.models.forEach((m) => s.add(m)));
    return Array.from(s).sort();
  }, [overview, sessions]);

  const sessionColumns: ColumnsType<McpSessionSummary> = [
    {
      title: '会话标题 / Key',
      dataIndex: 'title',
      key: 'title',
      ellipsis: true,
      render: (_, row) => (
        <Space direction="vertical" size={2} style={{ maxWidth: 360 }}>
          <Typography.Link strong ellipsis onClick={() => openSessionDetail(row.session_key)}>
            {row.title}
          </Typography.Link>
          <Space size={6} wrap>
            <Typography.Text type="secondary" style={{ fontSize: 11 }} code>
              {row.session_key}
            </Typography.Text>
            {row.workspace && <Tag style={{ margin: 0 }}>{row.workspace}</Tag>}
            {row.task_id && (
              <Tag color="geekblue" style={{ margin: 0 }}>
                {row.task_id}
              </Tag>
            )}
          </Space>
        </Space>
      ),
    },
    {
      title: '来源 / 调度模型',
      key: 'models',
      width: 220,
      render: (_, row) => (
        <Space size={4} wrap>
          <Tag icon={<RobotOutlined />} color="purple" style={{ margin: 0 }}>
            {row.source_agent}
          </Tag>
          {row.models.slice(0, 2).map((m) => (
            <Tag key={m} style={{ margin: 0 }}>
              {m}
            </Tag>
          ))}
          {row.models.length > 2 && <Tag style={{ margin: 0 }}>+{row.models.length - 2}</Tag>}
        </Space>
      ),
    },
    {
      title: '线程 / 调用',
      key: 'counts',
      width: 155,
      render: (_, row) =>
        row.totals.calls > 0 ? (
          <Tooltip
            title={`Magpie Worker ${row.thread_count} 线程 / ${row.totals.calls} 次调用 · 指挥对话 ${row.conversation_count} 条 · MCP 工具 ${row.mcp_tool_calls} 次 (${fmtDurationMs(row.mcp_tool_duration_ms)})`}
          >
            <span>
              {row.thread_count} 线程 / {row.totals.calls} 次
            </span>
          </Tooltip>
        ) : (
          <Tooltip
            title={`纯 MCP 会话（未调 Magpie）· 对话归档 ${row.conversation_count} 条 · MCP 工具调用 ${row.mcp_tool_calls} 次 · 工具总耗时 ${fmtDurationMs(row.mcp_tool_duration_ms)} · 传输负载 ${fmtBytes(row.mcp_payload_bytes)}`}
          >
            <Space size={4} wrap>
              <span>工具 {row.mcp_tool_calls} 次</span>
              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                · {fmtDurationMs(row.mcp_tool_duration_ms)}
              </Typography.Text>
            </Space>
          </Tooltip>
        ),
    },
    {
      title: withCache ? '总 Token（含缓存）' : '未缓存 Token',
      key: 'tokens',
      width: 155,
      align: 'right',
      render: (_, row) => {
        if (row.totals.calls > 0) {
          const val = withCache ? row.totals.all_tokens : row.totals.no_cache_tokens;
          return (
            <Tooltip title={renderTokenBreakdownTooltip(row.totals)}>
              <Typography.Text strong>{fmtTokens(val)}</Typography.Text>
            </Tooltip>
          );
        }
        if (row.est_mcp_tokens > 0) {
          return (
            <Tooltip
              title={`纯 MCP 会话粗估值：按对话文本 + MCP 工具 I/O 负载（${fmtBytes(row.mcp_payload_bytes)}）估算，不含云端系统提示词与缓存`}
            >
              <Space size={4}>
                <Typography.Text>~{fmtTokens(row.est_mcp_tokens)}</Typography.Text>
                <Tag style={{ margin: 0, fontSize: 11 }}>估算</Tag>
              </Space>
            </Tooltip>
          );
        }
        return <Typography.Text type="secondary">—</Typography.Text>;
      },
    },
    {
      title: '缓存命中率',
      key: 'hit_rate',
      width: 120,
      align: 'right',
      render: (_, row) => {
        const { hit_rate, cache_covered_calls, calls } = row.totals;
        return (
          <Tooltip
            title={
              calls === 0
                ? '纯 MCP 会话未走 Magpie，协议层无法获取远端云端模型缓存命中率'
                : `命中率口径 = Cache Read / (Input + Cache Read + Cache Write)，覆盖 ${cache_covered_calls}/${calls} 次调用`
            }
          >
            {hit_rate !== null ? (
              <Tag color={hitRateColor(hit_rate)} style={{ margin: 0 }}>
                {fmtHitRate(hit_rate)}
              </Tag>
            ) : (
              <Typography.Text type="secondary">—</Typography.Text>
            )}
          </Tooltip>
        );
      },
    },
    {
      title: '预估费用',
      key: 'cost',
      width: 95,
      align: 'right',
      render: (_, row) =>
        row.totals.calls > 0 ? (
          fmtCost(row.totals.cost_usd)
        ) : (
          <Tooltip title="纯 MCP 会话未走 Magpie，无本地计费数据">
            <Typography.Text type="secondary">—</Typography.Text>
          </Tooltip>
        ),
    },
    {
      title: '最近活跃',
      dataIndex: 'last_at',
      key: 'last_at',
      width: 110,
      render: (ts) => <RelativeTime value={ts} />,
    },
    {
      title: '操作',
      key: 'actions',
      width: 96,
      align: 'right',
      render: (_, row) => (
        <Space size={4}>
          <Tooltip title="查看会话树">
            <Button
              type="text"
              size="small"
              icon={<EyeOutlined />}
              onClick={() => openSessionDetail(row.session_key)}
            />
          </Tooltip>
          <Popconfirm
            title="删除该 MCP 会话记录？"
            description="将同时清理该会话下的 Worker 线程、Token 调用记录与对话归档。"
            okText="确认删除"
            cancelText="取消"
            okButtonProps={{ danger: true }}
            onConfirm={() => handleDeleteSession(row.session_key)}
          >
            <Button type="text" size="small" danger icon={<DeleteOutlined />} />
          </Popconfirm>
        </Space>
      ),
    },
  ];

  const requestColumns: ColumnsType<OrchestratorCallRecord> = [
    {
      title: '时间',
      dataIndex: 'timestamp',
      key: 'timestamp',
      width: 110,
      render: (ts) => <RelativeTime value={ts} />,
    },
    {
      title: '会话 / 角色',
      key: 'session',
      width: 210,
      ellipsis: true,
      render: (_, r) => (
        <Space direction="vertical" size={2}>
          <Typography.Link onClick={() => openSessionDetail(r.session_key)} style={{ fontSize: 12 }}>
            {r.session_key}
          </Typography.Link>
          <Space size={4}>
            <Tag style={{ margin: 0 }}>{r.role}</Tag>
            {r.workspace && <Tag style={{ margin: 0 }}>{r.workspace}</Tag>}
          </Space>
        </Space>
      ),
    },
    {
      title: '模型',
      dataIndex: 'model',
      key: 'model',
      width: 180,
      ellipsis: true,
      render: (m, r) => (
        <Tooltip title={`X-Magpie-Session: ${r.magpie_session}`}>
          <Typography.Text code style={{ fontSize: 12 }}>
            {m}
          </Typography.Text>
        </Tooltip>
      ),
    },
    {
      title: 'Input',
      dataIndex: 'input_tokens',
      key: 'input_tokens',
      width: 85,
      align: 'right',
      render: (v) => fmtTokens(v),
    },
    {
      title: 'Output',
      dataIndex: 'output_tokens',
      key: 'output_tokens',
      width: 85,
      align: 'right',
      render: (v) => fmtTokens(v),
    },
    {
      title: 'Cache Read',
      dataIndex: 'cache_read',
      key: 'cache_read',
      width: 100,
      align: 'right',
      render: (v) => fmtTokens(v),
    },
    {
      title: 'Cache Write',
      dataIndex: 'cache_write',
      key: 'cache_write',
      width: 100,
      align: 'right',
      render: (v) => fmtTokens(v),
    },
    {
      title: '命中率',
      key: 'hit_rate',
      width: 90,
      align: 'right',
      render: (_, r) =>
        r.cache_unknown || r.hit_rate === null ? (
          <Tooltip title="供应商未返回缓存字段，不计入命中率统计">
            <Typography.Text type="secondary">—</Typography.Text>
          </Tooltip>
        ) : (
          <Tag color={hitRateColor(r.hit_rate)} style={{ margin: 0 }}>
            {fmtHitRate(r.hit_rate)}
          </Tag>
        ),
    },
    {
      title: '耗时',
      dataIndex: 'duration_ms',
      key: 'duration_ms',
      width: 85,
      align: 'right',
      render: (ms) => (ms >= 1000 ? `${(ms / 1000).toFixed(1)}s` : `${ms}ms`),
    },
    {
      title: '状态',
      dataIndex: 'status',
      key: 'status',
      width: 80,
      render: (st, r) => (
        <Tooltip title={r.error_message || undefined}>
          <Badge
            status={st === 'ok' ? 'success' : st === 'aborted' ? 'warning' : 'error'}
            text={st}
          />
        </Tooltip>
      ),
    },
  ];

  const modelUsageColumns: ColumnsType<ModelUsageRow> = [
    {
      title: '模型',
      dataIndex: 'model',
      key: 'model',
      render: (m, r) => (
        <Space size={6}>
          <Typography.Text strong>{m}</Typography.Text>
          {r.provider && <Tag style={{ margin: 0 }}>{r.provider}</Tag>}
        </Space>
      ),
    },
    {
      title: '调用次数',
      key: 'calls',
      width: 100,
      align: 'right',
      render: (_, r) => r.totals.calls,
    },
    {
      title: withCache ? '总 Token（含缓存）' : '未缓存 Token',
      key: 'tokens',
      width: 150,
      align: 'right',
      render: (_, r) => (
        <Tooltip title={renderTokenBreakdownTooltip(r.totals)}>
          <Typography.Text strong>
            {fmtTokens(withCache ? r.totals.all_tokens : r.totals.no_cache_tokens)}
          </Typography.Text>
        </Tooltip>
      ),
    },
    {
      title: '缓存命中率',
      key: 'hit_rate',
      width: 120,
      align: 'right',
      render: (_, r) =>
        r.totals.hit_rate !== null ? (
          <Tag color={hitRateColor(r.totals.hit_rate)} style={{ margin: 0 }}>
            {fmtHitRate(r.totals.hit_rate)}
          </Tag>
        ) : (
          <Typography.Text type="secondary">—</Typography.Text>
        ),
    },
    {
      title: '预估费用',
      key: 'cost',
      width: 100,
      align: 'right',
      render: (_, r) => fmtCost(r.totals.cost_usd),
    },
  ];

  const globalToolbar = (
    <Space wrap size={10}>
      <Segmented
        value={range}
        onChange={(v) => {
          setRange(String(v));
          setRequestsPage(1);
        }}
        options={[
          { label: '今天', value: 'today' },
          { label: '24h', value: '24h' },
          { label: '7天', value: '7d' },
          { label: '全部', value: 'all' },
        ]}
      />
      <Select
        allowClear
        placeholder="全部项目空间"
        style={{ width: 170 }}
        value={wsFilter || undefined}
        onChange={(v) => {
          setWsFilter(v || '');
          setRequestsPage(1);
        }}
        options={workspaces.map((w) => ({ label: w, value: w }))}
      />
      <Tooltip title="对齐 Magpie 口径：切换排行与总量显示是否包含 Cache Read / Cache Write">
        <Space size={6}>
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            含缓存
          </Typography.Text>
          <Switch size="small" checked={withCache} onChange={setWithCache} />
        </Space>
      </Tooltip>
      <Button
        icon={<SettingOutlined />}
        onClick={() => navigate('settings', { tab: 'magpie' })}
      >
        Magpie 网关设置
      </Button>
      <Button
        icon={<ReloadOutlined />}
        onClick={() => {
          if (activeTab === 'sessions') loadSessions();
          else if (activeTab === 'usage') loadUsage();
          else loadRequests();
        }}
      >
        刷新
      </Button>
    </Space>
  );

  return (
    <Space direction="vertical" size={16} style={{ width: '100%' }}>
      <PageHeader
        title="会话与用量"
        description="仅统计通过本 MCP 连接与经 Magpie 调度的多模型会话；Token 与缓存命中率严格对齐 Magpie 互斥分桶口径"
        extra={globalToolbar}
      />

      <Card styles={{ body: { paddingTop: 8 } }}>
        <Tabs
          activeKey={activeTab}
          onChange={(k) => setActiveTab(k as 'sessions' | 'usage' | 'requests')}
          items={[
            {
              key: 'sessions',
              label: (
                <Space size={6}>
                  <MessageOutlined />
                  <span>会话管理</span>
                </Space>
              ),
              children: (
                <Space direction="vertical" size={12} style={{ width: '100%' }}>
                  <Space wrap style={{ width: '100%', justifyContent: 'space-between' }}>
                    <Input
                      allowClear
                      prefix={<SearchOutlined />}
                      placeholder="搜索会话标题、session_key、模型..."
                      style={{ width: 280 }}
                      value={keyword}
                      onChange={(e) => setKeyword(e.target.value)}
                    />
                    <Space size={8}>
                      <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                        排序：
                      </Typography.Text>
                      <Select
                        value={sortBy}
                        onChange={setSortBy}
                        style={{ width: 150 }}
                        options={[
                          { label: '最近活跃', value: 'recent' },
                          { label: '按 Token 降序', value: 'tokens' },
                          { label: '按命中率降序', value: 'hit_rate' },
                          { label: '按费用降序', value: 'cost' },
                        ]}
                      />
                    </Space>
                  </Space>

                  <Table
                    rowKey="session_key"
                    loading={sessionsLoading}
                    dataSource={sessions}
                    columns={sessionColumns}
                    size="middle"
                    pagination={{ pageSize: 15, showSizeChanger: true }}
                    locale={{
                      emptyText: (
                        <Empty description="暂无 MCP 会话记录；在系统设置中开启 Magpie 后，主 AI 调用 model_ask 即可自动记录。" />
                      ),
                    }}
                  />
                </Space>
              ),
            },
            {
              key: 'usage',
              label: (
                <Space size={6}>
                  <BarChartOutlined />
                  <span>用量总览</span>
                </Space>
              ),
              children: (
                <Space direction="vertical" size={16} style={{ width: '100%' }}>
                  <Row gutter={[16, 16]}>
                    <Col xs={24} sm={12} lg={6}>
                      <Card size="small" loading={usageLoading}>
                        <Tooltip
                          title={
                            overview ? renderTokenBreakdownTooltip(overview.totals) : undefined
                          }
                        >
                          <div>
                            <Statistic
                              title={withCache ? '总 Token（含缓存）' : '未缓存 Token（In+Out）'}
                              value={fmtTokens(
                                overview
                                  ? withCache
                                    ? overview.totals.all_tokens
                                    : overview.totals.no_cache_tokens
                                  : 0
                              )}
                              prefix={<ThunderboltOutlined />}
                            />
                          </div>
                        </Tooltip>
                      </Card>
                    </Col>
                    <Col xs={24} sm={12} lg={6}>
                      <Card size="small" loading={usageLoading}>
                        <Statistic
                          title="缓存命中率 (HitRate)"
                          value={fmtHitRate(overview?.totals.hit_rate ?? null)}
                          suffix={
                            overview && overview.totals.calls > 0 ? (
                              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                                覆盖 {overview.totals.cache_covered_calls}/{overview.totals.calls}
                              </Typography.Text>
                            ) : undefined
                          }
                        />
                      </Card>
                    </Col>
                    <Col xs={24} sm={12} lg={6}>
                      <Card size="small" loading={usageLoading}>
                        <Statistic
                          title="Worker 调用 / 会话"
                          value={overview?.totals.calls ?? 0}
                          suffix={
                            <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                              次 · {overview?.session_count ?? 0} 会话
                            </Typography.Text>
                          }
                        />
                      </Card>
                    </Col>
                    <Col xs={24} sm={12} lg={6}>
                      <Card size="small" loading={usageLoading}>
                        <Statistic
                          title="预估费用 (USD)"
                          value={fmtCost(overview?.totals.cost_usd ?? 0)}
                          prefix={<CloudServerOutlined />}
                        />
                      </Card>
                    </Col>
                  </Row>

                  <Row gutter={[16, 16]}>
                    <Col xs={24} lg={12}>
                      <Card size="small" title="按模型分布" loading={usageLoading}>
                        <Table
                          rowKey="model"
                          size="small"
                          pagination={false}
                          dataSource={overview?.by_model || []}
                          columns={modelUsageColumns}
                          locale={{ emptyText: <Empty description="暂无模型调用数据" /> }}
                        />
                      </Card>
                    </Col>
                    <Col xs={24} lg={12}>
                      <Card
                        size="small"
                        title={`Top 会话排行（${withCache ? '含缓存' : '不含缓存'}）`}
                        loading={usageLoading}
                      >
                        <Table
                          rowKey="session_key"
                          size="small"
                          pagination={false}
                          dataSource={overview?.top_sessions || []}
                          columns={sessionColumns.filter((c) =>
                            ['title', 'tokens', 'hit_rate', 'cost'].includes(String(c.key))
                          )}
                          locale={{ emptyText: <Empty description="暂无会话数据" /> }}
                        />
                      </Card>
                    </Col>
                  </Row>
                </Space>
              ),
            },
            {
              key: 'requests',
              label: (
                <Space size={6}>
                  <UnorderedListOutlined />
                  <span>调用明细</span>
                </Space>
              ),
              children: (
                <Space direction="vertical" size={12} style={{ width: '100%' }}>
                  <Space wrap style={{ width: '100%', justifyContent: 'space-between' }}>
                    <Select
                      allowClear
                      placeholder="按模型筛选"
                      style={{ width: 240 }}
                      value={modelFilter || undefined}
                      onChange={(v) => {
                        setModelFilter(v || '');
                        setRequestsPage(1);
                      }}
                      options={availableModels.map((m) => ({ label: m, value: m }))}
                    />
                    <Button icon={<DownloadOutlined />} onClick={handleExportCsv}>
                      导出 CSV
                    </Button>
                  </Space>

                  <Table
                    rowKey="id"
                    loading={requestsLoading}
                    dataSource={requests}
                    columns={requestColumns}
                    size="small"
                    scroll={{ x: 980 }}
                    pagination={{
                      current: requestsPage,
                      pageSize: requestsPageSize,
                      total: requestsTotal,
                      showSizeChanger: true,
                      onChange: (p, ps) => {
                        setRequestsPage(p);
                        setRequestsPageSize(ps);
                      },
                    }}
                    locale={{ emptyText: <Empty description="暂无经 Magpie 调度的调用明细" /> }}
                  />
                </Space>
              ),
            },
          ]}
        />
      </Card>

      <Drawer
        title={detail ? `会话树 · ${detail.summary.title}` : '会话详情'}
        open={detailOpen}
        onClose={() => setDetailOpen(false)}
        width={760}
        loading={detailLoading}
      >
        {detail && (
          <Space direction="vertical" size={16} style={{ width: '100%' }}>
            <Descriptions bordered size="small" column={2}>
              <Descriptions.Item label="Session Key">
                <Typography.Text code>{detail.summary.session_key}</Typography.Text>
              </Descriptions.Item>
              <Descriptions.Item label="项目空间">
                {detail.summary.workspace || '全局'}
              </Descriptions.Item>
              <Descriptions.Item label="总 Token（含缓存）">
                {detail.summary.totals.calls > 0 ? (
                  <Tooltip title={renderTokenBreakdownTooltip(detail.summary.totals)}>
                    <Typography.Text strong>
                      {fmtTokens(detail.summary.totals.all_tokens)}
                    </Typography.Text>
                  </Tooltip>
                ) : detail.summary.est_mcp_tokens > 0 ? (
                  <Space size={4}>
                    <Typography.Text>~{fmtTokens(detail.summary.est_mcp_tokens)}</Typography.Text>
                    <Tag style={{ margin: 0 }}>MCP 粗估</Tag>
                  </Space>
                ) : (
                  '—'
                )}
              </Descriptions.Item>
              <Descriptions.Item label="缓存命中率">
                {detail.summary.totals.hit_rate !== null ? (
                  <Tag color={hitRateColor(detail.summary.totals.hit_rate)}>
                    {fmtHitRate(detail.summary.totals.hit_rate)}（覆盖{' '}
                    {detail.summary.totals.cache_covered_calls}/{detail.summary.totals.calls}）
                  </Tag>
                ) : (
                  '—'
                )}
              </Descriptions.Item>
              <Descriptions.Item label="MCP 工具调用">
                {detail.summary.mcp_tool_calls} 次 · {fmtDurationMs(detail.summary.mcp_tool_duration_ms)}
              </Descriptions.Item>
              <Descriptions.Item label="MCP 传输负载">
                {fmtBytes(detail.summary.mcp_payload_bytes)}
              </Descriptions.Item>
            </Descriptions>

            <Card size="small" title={`Worker 子线程 (${detail.threads.length})`}>
              {detail.threads.length === 0 ? (
                <Empty description="该会话尚未调度过 Magpie Worker 模型" />
              ) : (
                <Collapse
                  items={detail.threads.map((th) => {
                    let msgs: Array<{ role: string; content: string }> = [];
                    try {
                      msgs = JSON.parse(th.messages_json || '[]');
                    } catch {
                      msgs = [];
                    }
                    return {
                      key: th.id,
                      label: (
                        <Space wrap size={6}>
                          <Tag color="blue">{th.role}</Tag>
                          <Typography.Text strong>{th.model}</Typography.Text>
                          <Typography.Text code style={{ fontSize: 11 }}>
                            {th.id}
                          </Typography.Text>
                          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                            {th.turn_count} 轮 · {th.magpie_session}
                          </Typography.Text>
                        </Space>
                      ),
                      children: (
                        <Space direction="vertical" size={8} style={{ width: '100%' }}>
                          {msgs.map((m, idx) => (
                            <Card
                              key={idx}
                              size="small"
                              type="inner"
                              title={
                                <Tag color={m.role === 'assistant' ? 'green' : m.role === 'system' ? 'default' : 'blue'}>
                                  {m.role}
                                </Tag>
                              }
                            >
                              <Typography.Paragraph
                                style={{ whiteSpace: 'pre-wrap', marginBottom: 0, fontSize: 12 }}
                              >
                                {m.content}
                              </Typography.Paragraph>
                            </Card>
                          ))}
                        </Space>
                      ),
                    };
                  })}
                />
              )}
            </Card>

            <Card size="small" title={`模型调用记录 (${detail.calls.length})`}>
              <Table
                rowKey="id"
                size="small"
                pagination={{ pageSize: 10 }}
                dataSource={detail.calls}
                columns={requestColumns.filter((c) =>
                  ['timestamp', 'model', 'input_tokens', 'output_tokens', 'cache_read', 'hit_rate', 'duration_ms', 'status'].includes(
                    String(c.key)
                  )
                )}
              />
            </Card>

            {detail.conversations.length > 0 && (
              <Card size="small" title={`主 AI 指挥归档 (${detail.conversations.length})`}>
                <Space direction="vertical" size={8} style={{ width: '100%' }}>
                  {detail.conversations.map((c) => (
                    <Card
                      key={c.id}
                      size="small"
                      type="inner"
                      title={
                        <Space size={6}>
                          <Tag color={c.direction === 'user_input' ? 'blue' : 'green'}>
                            {c.direction}
                          </Tag>
                          <span>{c.summary}</span>
                        </Space>
                      }
                      extra={<RelativeTime value={c.timestamp} />}
                    >
                      <Typography.Paragraph
                        ellipsis={{ rows: 4, expandable: true, symbol: '展开' }}
                        style={{ whiteSpace: 'pre-wrap', marginBottom: 0, fontSize: 12 }}
                      >
                        {c.content}
                      </Typography.Paragraph>
                    </Card>
                  ))}
                </Space>
              </Card>
            )}
          </Space>
        )}
      </Drawer>
    </Space>
  );
};
