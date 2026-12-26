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
import {
  CopyText,
  EmptyState,
  FilterBar,
  MetricInline,
  MetricRow,
  PageHeader,
  RelativeTime,
} from '../components/ui';
import { useListKeyboardNav } from '../utils/useListKeyboardNav';
import { useNavigation } from '../utils/navigation';
import styles from './devPages.module.css';
import wbStyles from './plugins/pluginWorkbench.module.css';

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
    <div className="mb-text-xs mb-stack-4">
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

export function SessionsPage() {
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
        headers: token ? { Authorization: `Bearer ${token}`, 'x-admin-token': token } : {},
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
        <div className={`mb-stack-4 ${styles.maxW360}`}>
          <Typography.Link strong ellipsis onClick={() => openSessionDetail(row.session_key)}>
            {row.title}
          </Typography.Link>
          <Space size={6} wrap>
            <Typography.Text type="secondary" className="mb-text-xs" code>
              {row.session_key}
            </Typography.Text>
            {row.workspace && <Tag className={styles.m0}>{row.workspace}</Tag>}
            {row.task_id && (
              <Tag color="geekblue" className={styles.m0}>
                {row.task_id}
              </Tag>
            )}
          </Space>
        </div>
      ),
    },
    {
      title: '来源 / 调度模型',
      key: 'models',
      width: 220,
      render: (_, row) => (
        <Space size={4} wrap>
          <Tag icon={<RobotOutlined />} color="purple" className={styles.m0}>
            {row.source_agent}
          </Tag>
          {row.models.slice(0, 2).map((m) => (
            <Tag key={m} className={styles.m0}>
              {m}
            </Tag>
          ))}
          {row.models.length > 2 && <Tag className={styles.m0}>+{row.models.length - 2}</Tag>}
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
              <span className="mb-text-xs mb-muted">
                · {fmtDurationMs(row.mcp_tool_duration_ms)}
              </span>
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
                <Tag className={styles.m0}>估算</Tag>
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
              <Tag color={hitRateColor(hit_rate)} className={styles.m0}>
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
        <div className="mb-stack-4">
          <Typography.Link onClick={() => openSessionDetail(r.session_key)} className="mb-text-xs">
            {r.session_key}
          </Typography.Link>
          <Space size={4}>
            <Tag className={styles.m0}>{r.role}</Tag>
            {r.workspace && <Tag className={styles.m0}>{r.workspace}</Tag>}
          </Space>
        </div>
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
          <Typography.Text code className="mb-text-xs">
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
          <Tag color={hitRateColor(r.hit_rate)} className={styles.m0}>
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
          {r.provider && <Tag className={styles.m0}>{r.provider}</Tag>}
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
          <Tag color={hitRateColor(r.totals.hit_rate)} className={styles.m0}>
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
        className={styles.w170}
        value={wsFilter || undefined}
        onChange={(v) => {
          setWsFilter(v || '');
          setRequestsPage(1);
        }}
        options={workspaces.map((w) => ({ label: w, value: w }))}
      />
      <Tooltip title="对齐 Magpie 口径：切换排行与总量显示是否包含 Cache Read / Cache Write">
        <Space size={6}>
          <span className="mb-text-xs mb-muted">含缓存</span>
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

  const [sessionChip, setSessionChip] = useState<'all' | 'errors' | 'high_cache' | 'with_tools'>('all');
  const [reqErrorsOnly, setReqErrorsOnly] = useState(false);

  const displayedRequests = useMemo(
    () => (reqErrorsOnly ? requests.filter((r) => Boolean(r.error_message) || r.status !== 'ok') : requests),
    [requests, reqErrorsOnly]
  );

  const sessionMetrics = useMemo(() => {
    let calls = 0;
    let tokens = 0;
    let cost = 0;
    let toolCalls = 0;
    let errors = 0;
    for (const s of sessions) {
      calls += s.totals.calls || 0;
      tokens += withCache ? s.totals.all_tokens || 0 : s.totals.no_cache_tokens || 0;
      cost += s.totals.cost_usd || 0;
      toolCalls += s.mcp_tool_calls || 0;
      errors += s.totals.errors || 0;
    }
    return { calls, tokens, cost, toolCalls, errors };
  }, [sessions, withCache]);

  const filteredSessions = useMemo(() => {
    return sessions.filter((s) => {
      if (sessionChip === 'errors') return (s.totals.errors || 0) > 0;
      if (sessionChip === 'high_cache') return (s.totals.hit_rate ?? 0) >= 0.5;
      if (sessionChip === 'with_tools') return (s.mcp_tool_calls || 0) > 0;
      return true;
    });
  }, [sessions, sessionChip]);

  const sessionNav = useListKeyboardNav({
    items: filteredSessions,
    enabled: activeTab === 'sessions' && !detailOpen,
    onOpen: (row) => void openSessionDetail(row.session_key),
  });

  return (
    <div className="mb-stack-16">
      <PageHeader
        title="会话与用量"
        description="仅统计通过本 MCP 连接与经 Magpie 调度的多模型会话；Token 与缓存命中率严格对齐 Magpie 互斥分桶口径"
        extra={globalToolbar}
      />

      <div className={wbStyles.telemetryStrip}>
        <MetricRow>
          <MetricInline label="会话数" value={sessions.length} />
          <MetricInline label="模型调用" value={sessionMetrics.calls} />
          <MetricInline
            label={withCache ? '总 Token (含缓存)' : '未缓存 Token'}
            value={fmtTokens(sessionMetrics.tokens)}
          />
          <MetricInline label="MCP 工具调用" value={sessionMetrics.toolCalls} />
          <MetricInline label="预估费用" value={fmtCost(sessionMetrics.cost)} />
        </MetricRow>
      </div>

      <Card>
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
                <div className="mb-stack-12">
                  <FilterBar
                    searchValue={keyword}
                    searchPlaceholder="搜索会话标题、session_key、模型…"
                    onSearchChange={setKeyword}
                    chips={[
                      { key: 'all', label: '全部', count: sessions.length },
                      {
                        key: 'with_tools',
                        label: '含 MCP 工具',
                        count: sessions.filter((s) => (s.mcp_tool_calls || 0) > 0).length,
                      },
                      {
                        key: 'high_cache',
                        label: '高缓存命中',
                        count: sessions.filter((s) => (s.totals.hit_rate ?? 0) >= 0.5).length,
                      },
                      {
                        key: 'errors',
                        label: '有错误',
                        count: sessions.filter((s) => (s.totals.errors || 0) > 0).length,
                      },
                    ]}
                    activeChip={sessionChip}
                    onChipChange={(k) =>
                      setSessionChip(k as 'all' | 'errors' | 'high_cache' | 'with_tools')
                    }
                    hasActiveFilter={sessionChip !== 'all' || Boolean(keyword.trim())}
                    onClear={() => {
                      setSessionChip('all');
                      setKeyword('');
                    }}
                    resultCount={filteredSessions.length}
                    resultUnit="个会话"
                    extra={
                      <Space size={8}>
                        <span className="mb-text-xs mb-muted mb-mono">j/k · Enter 详情</span>
                        <span className="mb-text-xs mb-muted">排序：</span>
                        <Select
                          size="small"
                          value={sortBy}
                          onChange={setSortBy}
                          className={styles.w150}
                          options={[
                            { label: '最近活跃', value: 'recent' },
                            { label: '按 Token 降序', value: 'tokens' },
                            { label: '按命中率降序', value: 'hit_rate' },
                            { label: '按费用降序', value: 'cost' },
                          ]}
                        />
                      </Space>
                    }
                  />

                  <Table
                    rowKey="session_key"
                    loading={sessionsLoading}
                    dataSource={filteredSessions}
                    columns={sessionColumns}
                    rowClassName={(_, idx) => (idx === sessionNav.activeIndex ? 'mb-kbd-active' : '')}
                    size="small"
                    scroll={{ x: 960 }}
                    pagination={{ pageSize: 15, showSizeChanger: true }}
                    locale={{
                      emptyText: (
                        <EmptyState
                          title={sessions.length === 0 ? '暂无 MCP 会话记录' : '没有匹配的会话'}
                          description={
                            sessions.length === 0
                              ? '开启 Magpie 网关后，主 AI 调用 model_ask 或 MCP 工具将自动汇总于此。'
                              : '试试清空筛选条件或调整时间范围。'
                          }
                        />
                      ),
                    }}
                  />
                </div>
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
                <div className="mb-stack-16">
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
                              <span className="mb-text-xs mb-muted">
                                覆盖 {overview.totals.cache_covered_calls}/{overview.totals.calls}
                              </span>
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
                            <span className="mb-text-xs mb-muted">
                              次 · {overview?.session_count ?? 0} 会话
                            </span>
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
                </div>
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
                <div className="mb-stack-12">
                  <div className="mb-row-between">
                    <Space wrap size={12}>
                      <Select
                        allowClear
                        placeholder="按模型筛选"
                        className={styles.w240}
                        value={modelFilter || undefined}
                        onChange={(v) => {
                          setModelFilter(v || '');
                          setRequestsPage(1);
                        }}
                        options={availableModels.map((m) => ({ label: m, value: m }))}
                      />
                      <Space size={6}>
                        <Switch size="small" checked={reqErrorsOnly} onChange={setReqErrorsOnly} />
                        <span className="mb-text-xs mb-muted">仅看异常请求</span>
                      </Space>
                    </Space>
                    <Button icon={<DownloadOutlined />} onClick={handleExportCsv}>
                      导出 CSV
                    </Button>
                  </div>

                  <Table
                    rowKey="id"
                    loading={requestsLoading}
                    dataSource={displayedRequests}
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
                    locale={{
                      emptyText: (
                        <EmptyState
                          title={reqErrorsOnly ? '当前筛选下没有异常请求' : '暂无经 Magpie 调度的调用明细'}
                          description={
                            reqErrorsOnly
                              ? '所有已记录请求均正常返回。'
                              : '主 AI 通过 Magpie 发起模型调用后将在此实时记录。'
                          }
                        />
                      ),
                    }}
                  />
                </div>
              ),
            },
          ]}
        />
      </Card>

      <Drawer
        title={detail ? `会话树 · ${detail.summary.title}` : '会话详情'}
        open={detailOpen}
        onClose={() => setDetailOpen(false)}
        extra={
          detail ? (
            <Button
              size="small"
              onClick={() => {
                const s = detail.summary;
                const lines = [
                  `## MCP 会话摘要 · ${s.title}`,
                  `- Session Key: \`${s.session_key}\``,
                  `- 项目空间: ${s.workspace || '全局'}`,
                  `- 模型调用: ${s.totals.calls} 次 | MCP 工具调用: ${s.mcp_tool_calls} 次`,
                  `- 总 Token: ${fmtTokens(s.totals.all_tokens)} | 预估费用: ${fmtCost(s.totals.cost_usd)}`,
                ];
                void navigator.clipboard?.writeText(lines.join('\n'));
                message.success('已复制会话 Markdown 摘要');
              }}
            >
              复制摘要
            </Button>
          ) : undefined
        }
        width={760}
        loading={detailLoading}
      >
        {detail && (
          <div className="mb-stack-16">
            <Descriptions bordered size="small" column={2}>
              <Descriptions.Item label="Session Key">
                <CopyText text={detail.summary.session_key} mono />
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
                    <Tag className={styles.m0}>MCP 粗估</Tag>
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
                          <Typography.Text code className="mb-text-xs">
                            {th.id}
                          </Typography.Text>
                          <span className="mb-text-xs mb-muted">
                            {th.turn_count} 轮 · {th.magpie_session}
                          </span>
                        </Space>
                      ),
                      children: (
                        <div className="mb-stack-8">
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
                              <Typography.Paragraph className={`mb-text-xs ${styles.preWrapNoMargin}`}>
                                {m.content}
                              </Typography.Paragraph>
                            </Card>
                          ))}
                        </div>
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
                <div className="mb-stack-8">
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
                        className={`mb-text-xs ${styles.preWrapNoMargin}`}
                      >
                        {c.content}
                      </Typography.Paragraph>
                    </Card>
                  ))}
                </div>
              </Card>
            )}
          </div>
        )}
      </Drawer>
    </div>
  );
}
