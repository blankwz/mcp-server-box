import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Button,
  Card,
  Dropdown,
  Input,
  Modal,
  Pagination,
  Radio,
  Segmented,
  Select,
  Space,
  Tooltip,
  message,
} from 'antd';
import type { MenuProps } from 'antd';
import {
  CloseCircleOutlined,
  DeleteOutlined,
  DownloadOutlined,
  MessageOutlined,
  MoreOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  SearchOutlined,
  StopOutlined,
  UnorderedListOutlined,
} from '@ant-design/icons';
import {
  AuditRecord,
  ManagedProcess,
  SnapshotDiffResponse,
  SnapshotItem,
  apiFetch,
  getAdminToken,
} from '../api';
import { PageHeader, RelativeTime, StatusDot } from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { TOOL_VERB_MAP } from '../utils/terminology';
import { ActivityTimeline, TimelineEntry } from './audit/ActivityTimeline';
import { AgentLogsTimeline } from './audit/AgentLogsTimeline';
import { AuditDetailDrawer } from './audit/AuditDetailDrawer';
import { SnapshotDiffDrawer } from './audit/SnapshotDiffDrawer';

type ChipFilter = 'all' | 'write' | 'blocked' | 'exec' | 'undoable';
type TimeRange = '' | '1h' | '24h' | '7d' | '30d';
type StatusFilter = '' | 'ok' | 'blocked' | 'error';

const CHIPS: { key: ChipFilter; label: string }[] = [
  { key: 'all', label: '全部' },
  { key: 'write', label: '修改' },
  { key: 'blocked', label: '被拦下' },
  { key: 'exec', label: '命令' },
  { key: 'undoable', label: '可撤销' },
];

export const AuditPage: React.FC = () => {
  const { params, navigate, refreshStatus } = useNavigation();

  const [audits, setAudits] = useState<AuditRecord[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [procs, setProcs] = useState<ManagedProcess[]>([]);
  const [loading, setLoading] = useState(true);
  const [wsConnected, setWsConnected] = useState(false);

  const [viewTab, setViewTab] = useState<'activity' | 'conversations'>(() =>
    params.tab === 'conversations' ? 'conversations' : 'activity'
  );
  const [chip, setChip] = useState<ChipFilter>(() => {
    const f = params.filter || params.status;
    if (f === 'write' || f === 'blocked' || f === 'exec' || f === 'undoable') return f;
    return 'all';
  });
  const [connFilter, setConnFilter] = useState<string>(params.conn || '');
  const [folderFilter, setFolderFilter] = useState<string>(params.folder || '');
  const [statusFilter, setStatusFilter] = useState<StatusFilter>(
    params.outcome === 'ok' || params.outcome === 'blocked' || params.outcome === 'error'
      ? params.outcome
      : ''
  );
  const [timeRange, setTimeRange] = useState<TimeRange>((params.time as TimeRange) || '');
  const [keywordInput, setKeywordInput] = useState<string>(params.q || '');
  const [keyword, setKeyword] = useState<string>(params.q || '');
  const [page, setPage] = useState<number>(() => {
    const parsed = Number(params.page);
    return Number.isFinite(parsed) && parsed >= 1 ? Math.floor(parsed) : 1;
  });
  const [pageSize, setPageSize] = useState<number>(20);
  const [pendingLiveAudits, setPendingLiveAudits] = useState<AuditRecord[]>([]);

  const [detailAudit, setDetailAudit] = useState<AuditRecord | null>(null);
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffData, setDiffData] = useState<SnapshotDiffResponse | null>(null);
  const wsRef = useRef<WebSocket | null>(null);
  const pageRef = useRef<number>(page);
  const listCardRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    pageRef.current = page;
  }, [page]);

  // 300ms debounce for keyword search
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setKeyword(keywordInput.trim());
    }, 300);
    return () => window.clearTimeout(timer);
  }, [keywordInput]);

  useEffect(() => {
    if (params.tab === 'conversations' || params.tab === 'activity') {
      setViewTab(params.tab);
    }
    const f = params.filter || params.status;
    if (f === 'write' || f === 'blocked' || f === 'exec' || f === 'undoable' || f === 'all') {
      setChip(f);
    }
    if (params.conn !== undefined) setConnFilter(params.conn || '');
    if (params.folder !== undefined) setFolderFilter(params.folder || '');
    if (params.outcome !== undefined) {
      setStatusFilter((params.outcome as StatusFilter) || '');
    }
    if (params.time !== undefined) setTimeRange((params.time as TimeRange) || '');
    if (params.q !== undefined) {
      setKeywordInput(params.q || '');
      setKeyword(params.q || '');
    }
    if (params.page !== undefined) {
      const parsed = Number(params.page);
      setPage(Number.isFinite(parsed) && parsed >= 1 ? Math.floor(parsed) : 1);
    }
  }, [params.tab, params.filter, params.status, params.conn, params.folder, params.outcome, params.time, params.q, params.page]);

  const syncUrlParams = (next: {
    tab?: 'activity' | 'conversations';
    filter?: ChipFilter;
    conn?: string;
    folder?: string;
    outcome?: StatusFilter;
    time?: TimeRange;
    q?: string;
    page?: number;
  }) => {
    const nextTab = next.tab ?? viewTab;
    const nextFilter = next.filter ?? chip;
    const nextPage = next.page ?? 1;
    navigate('activity', {
      tab: nextTab === 'conversations' ? 'conversations' : undefined,
      filter: nextFilter === 'all' ? undefined : nextFilter,
      conn: (next.conn ?? connFilter) || undefined,
      folder: (next.folder ?? folderFilter) || undefined,
      outcome: (next.outcome ?? statusFilter) || undefined,
      time: (next.time ?? timeRange) || undefined,
      q: (next.q ?? keyword) || undefined,
      page: nextPage > 1 ? String(nextPage) : undefined,
    });
  };

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [aData, sData, pData] = await Promise.all([
        apiFetch<AuditRecord[]>('/api/admin/audits?limit=500'),
        apiFetch<SnapshotItem[]>('/api/admin/snapshots?limit=500'),
        apiFetch<ManagedProcess[]>('/api/admin/processes').catch(() => [] as ManagedProcess[]),
      ]);
      setAudits(aData);
      setSnapshots(sData);
      setProcs(pData);
      setPendingLiveAudits([]);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    loadAll();

    const token = getAdminToken();
    const host = window.location.host;
    if (!token || !host) return;
    try {
      const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
      const ws = new WebSocket(`${proto}//${host}/api/admin/ws?token=${encodeURIComponent(token)}`);
      wsRef.current = ws;
      ws.onopen = () => setWsConnected(true);
      ws.onclose = () => setWsConnected(false);
      ws.onerror = () => setWsConnected(false);
      ws.onmessage = (evt) => {
        try {
          const rec: AuditRecord = JSON.parse(evt.data);
          if (pageRef.current > 1) {
            setPendingLiveAudits((prev) => [rec, ...prev].slice(0, 100));
          } else {
            setAudits((prev) => [rec, ...prev].slice(0, 500));
          }
        } catch {
          // ignore
        }
      };
      return () => ws.close();
    } catch {
      setWsConnected(false);
    }
  }, [loadAll]);

  const connections = useMemo(
    () =>
      Array.from(
        new Set([...audits.map((a) => a.token_name), ...snapshots.map((s) => s.token_name)])
      )
        .filter(Boolean)
        .sort(),
    [audits, snapshots]
  );

  const folders = useMemo(
    () =>
      Array.from(
        new Set([...audits.map((a) => a.workspace || ''), ...snapshots.map((s) => s.workspace)])
      )
        .filter(Boolean)
        .sort(),
    [audits, snapshots]
  );

  const maxAgeMs =
    timeRange === '1h'
      ? 3600 * 1000
      : timeRange === '24h'
        ? 24 * 3600 * 1000
        : timeRange === '7d'
          ? 7 * 24 * 3600 * 1000
          : timeRange === '30d'
            ? 30 * 24 * 3600 * 1000
            : 0;

  const isRealBlocked = (a: AuditRecord) => {
    const isProbe =
      a.status === 'challenge' ||
      (a.tool_name === 'mcp_http_auth' &&
        (a.error_message || '').includes('missing Bearer token'));
    return a.status === 'blocked' && !isProbe;
  };

  // Faceted base items (after conn/folder/time/status/keyword, before chip) for accurate chip counts
  const { timelineEntries, chipCounts, totalUnfilteredCount } = useMemo(() => {
    const now = Date.now();
    const kw = keyword.trim().toLowerCase();
    const inTimeRange = (ts: string) => {
      if (maxAgeMs <= 0) return true;
      const ms = new Date(ts).getTime();
      return Number.isNaN(ms) || now - ms <= maxAgeMs;
    };

    const matchesSnapKw = (items: SnapshotItem[]) => {
      if (!kw) return true;
      return items.some(
        (s) =>
          s.rel_path.toLowerCase().includes(kw) ||
          s.workspace.toLowerCase().includes(kw) ||
          s.token_name.toLowerCase().includes(kw) ||
          (s.operation || '').toLowerCase().includes(kw)
      );
    };

    const matchesAuditKw = (a: AuditRecord) => {
      if (!kw) return true;
      return (
        a.tool_name.toLowerCase().includes(kw) ||
        (a.token_name || '').toLowerCase().includes(kw) ||
        (a.workspace || '').toLowerCase().includes(kw) ||
        (a.args_summary || '').toLowerCase().includes(kw) ||
        (a.error_message || '').toLowerCase().includes(kw)
      );
    };

    const batchMap = new Map<string, SnapshotItem[]>();
    const undoableBatchMap = new Map<string, SnapshotItem[]>();
    for (const s of snapshots) {
      if (connFilter && s.token_name !== connFilter) continue;
      if (folderFilter && s.workspace !== folderFilter) continue;
      if (!inTimeRange(s.timestamp)) continue;
      const arr = batchMap.get(s.batch_id) || [];
      arr.push(s);
      batchMap.set(s.batch_id, arr);
      if (!s.rolled_back) {
        const uArr = undoableBatchMap.get(s.batch_id) || [];
        uArr.push(s);
        undoableBatchMap.set(s.batch_id, uArr);
      }
    }

    const toSnapEntries = (map: Map<string, SnapshotItem[]>): TimelineEntry[] =>
      Array.from(map.entries())
        .filter(([, items]) => matchesSnapKw(items))
        .map(([batchId, items]) => ({
          kind: 'snapshot_batch',
          key: `snap:${batchId}`,
          timestamp: items[0].timestamp,
          batchId,
          tokenName: items[0].token_name,
          workspace: items[0].workspace,
          items,
        }));

    const allSnapEntries = statusFilter && statusFilter !== 'ok' ? [] : toSnapEntries(batchMap);
    const undoableSnapEntries = statusFilter && statusFilter !== 'ok' ? [] : toSnapEntries(undoableBatchMap);

    const baseAudits = audits.filter((a) => {
      if (connFilter && a.token_name !== connFilter) return false;
      if (folderFilter && (a.workspace || '') !== folderFilter) return false;
      if (!inTimeRange(a.timestamp)) return false;
      if (!matchesAuditKw(a)) return false;
      if (statusFilter === 'ok' && a.status !== 'ok') return false;
      if (statusFilter === 'blocked' && !isRealBlocked(a)) return false;
      if (statusFilter === 'error' && a.status !== 'error') return false;
      return true;
    });

    const writeAudits = baseAudits.filter((a) => (TOOL_VERB_MAP[a.tool_name]?.category || 'system') === 'write');
    const blockedAudits = baseAudits.filter((a) => isRealBlocked(a));
    const execAudits = baseAudits.filter((a) => (TOOL_VERB_MAP[a.tool_name]?.category || 'system') === 'exec');

    const counts: Record<ChipFilter, number> = {
      all: allSnapEntries.length + baseAudits.length,
      write: allSnapEntries.length + writeAudits.length,
      blocked: blockedAudits.length,
      exec: execAudits.length,
      undoable: undoableSnapEntries.length,
    };

    const toAuditEntries = (list: AuditRecord[]): TimelineEntry[] =>
      list.map((rec) => ({
        kind: 'audit',
        key: `audit:${rec.id}`,
        timestamp: rec.timestamp,
        record: rec,
      }));

    let combined: TimelineEntry[];
    if (chip === 'undoable') {
      combined = undoableSnapEntries;
    } else if (chip === 'write') {
      combined = [...allSnapEntries, ...toAuditEntries(writeAudits)];
    } else if (chip === 'blocked') {
      combined = toAuditEntries(blockedAudits);
    } else if (chip === 'exec') {
      combined = toAuditEntries(execAudits);
    } else {
      combined = [...allSnapEntries, ...toAuditEntries(baseAudits)];
    }

    combined.sort((a, b) => new Date(b.timestamp).getTime() - new Date(a.timestamp).getTime());

    return {
      timelineEntries: combined,
      chipCounts: counts,
      totalUnfilteredCount: audits.length + new Set(snapshots.map((s) => s.batch_id)).size,
    };
  }, [audits, snapshots, chip, connFilter, folderFilter, statusFilter, maxAgeMs, keyword]);

  const hasActiveFilters =
    chip !== 'all' ||
    Boolean(connFilter) ||
    Boolean(folderFilter) ||
    Boolean(statusFilter) ||
    Boolean(timeRange) ||
    Boolean(keyword);

  const totalPages = Math.max(1, Math.ceil(timelineEntries.length / pageSize));
  const safePage = Math.min(page, totalPages);

  useEffect(() => {
    if (page > totalPages) {
      setPage(totalPages);
    }
  }, [page, totalPages]);

  const pagedEntries = useMemo(() => {
    const start = (safePage - 1) * pageSize;
    return timelineEntries.slice(start, start + pageSize);
  }, [timelineEntries, safePage, pageSize]);

  const handleResetFilters = () => {
    setChip('all');
    setConnFilter('');
    setFolderFilter('');
    setStatusFilter('');
    setTimeRange('');
    setKeywordInput('');
    setKeyword('');
    setPage(1);
    syncUrlParams({
      filter: 'all',
      conn: '',
      folder: '',
      outcome: '',
      time: '',
      q: '',
      page: 1,
    });
  };

  const handleFlushLiveAudits = () => {
    if (pendingLiveAudits.length > 0) {
      setAudits((prev) => [...pendingLiveAudits, ...prev].slice(0, 500));
      setPendingLiveAudits([]);
    }
    setPage(1);
    syncUrlParams({ page: 1 });
    listCardRef.current?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  };

  const runningProcs = useMemo(() => procs.filter((p) => p.status === 'running'), [procs]);

  const stats = useMemo(() => {
    const total = audits.length;
    const ok = audits.filter((a) => a.status === 'ok').length;
    const rate = total > 0 ? Math.round((ok / total) * 100) : 100;
    const avgMs =
      total > 0
        ? Math.round(audits.reduce((s, a) => s + (a.duration_ms || 0), 0) / total)
        : 0;
    const undoable = snapshots.filter((s) => !s.rolled_back).length;
    return { rate, avgMs, undoable };
  }, [audits, snapshots]);

  const handleOpenDiff = async (id: number) => {
    setDiffOpen(true);
    setDiffLoading(true);
    setDiffData(null);
    try {
      setDiffData(await apiFetch<SnapshotDiffResponse>(`/api/admin/snapshots/${id}/diff`));
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setDiffLoading(false);
    }
  };

  const handleUndoSingle = async (id: number, relPath: string) => {
    try {
      await apiFetch(`/api/admin/snapshots/${id}/rollback`, { method: 'POST' });
      message.success(`已撤销对 ${relPath} 的改动`);
      if (diffData?.summary.id === id) {
        handleOpenDiff(id);
      }
      loadAll();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleUndoBatch = async (batchId: string) => {
    try {
      const res = await apiFetch<{ succeeded: any[]; failed: any[] }>(
        '/api/admin/snapshots/batch-rollback',
        {
          method: 'POST',
          body: JSON.stringify({ batch_id: batchId }),
        }
      );
      if (res.failed.length > 0) {
        message.warning(`已撤销 ${res.succeeded.length} 个文件，${res.failed.length} 个失败`);
      } else {
        message.success(`已全部撤销 ${res.succeeded.length} 个文件的改动`);
      }
      loadAll();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleStopProc = async (id: string) => {
    try {
      await apiFetch(`/api/admin/processes/${id}/stop`, { method: 'POST' });
      message.success('已停止该后台程序');
      loadAll();
      refreshStatus();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const exportJson = () => {
    const blob = new Blob([JSON.stringify(audits, null, 2)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `mcp-activity-${new Date().toISOString().slice(0, 10)}.json`;
    a.click();
    URL.revokeObjectURL(url);
  };

  const openPurgeModal = () => {
    let pw = '';
    let scope: 'all' | 'older_than_days' = 'older_than_days';
    let targetWs = folderFilter || '';
    Modal.confirm({
      title: '清理旧的活动记录',
      okText: '验证密码并清理',
      okButtonProps: { danger: true },
      cancelText: '取消',
      content: (
        <Space direction="vertical" size={12} style={{ width: '100%', marginTop: 12 }}>
          <Radio.Group defaultValue={scope} onChange={(e) => (scope = e.target.value)}>
            <Radio value="older_than_days">清理 7 天前的记录</Radio>
            <Radio value="all">清空全部记录</Radio>
          </Radio.Group>
          <Select
            defaultValue={targetWs}
            style={{ width: '100%' }}
            onChange={(v) => (targetWs = v)}
            options={[
              { value: '', label: '全部项目文件夹' },
              ...folders.map((w) => ({ value: w, label: `仅文件夹：${w}` })),
            ]}
          />
          <Input.Password
            placeholder="请输入管理员密码确认"
            onChange={(e) => (pw = e.target.value)}
          />
        </Space>
      ),
      onOk: async () => {
        if (!pw) {
          message.error('请输入管理员密码');
          return Promise.reject();
        }
        try {
          const res = await apiFetch<{ deleted_audits: number }>('/api/admin/audits/purge', {
            method: 'POST',
            body: JSON.stringify({
              password: pw,
              scope,
              days: 7,
              workspace: targetWs || undefined,
              include_snapshots: false,
            }),
          });
          message.success(`已清理 ${res.deleted_audits} 条活动记录`);
          loadAll();
        } catch (e: any) {
          message.error(e.message);
          return Promise.reject();
        }
      },
    });
  };

  const downloadServerExport = async (format: 'csv' | 'jsonl') => {
    try {
      const token = getAdminToken();
      const qs = new URLSearchParams({ format, limit: '5000' });
      if (folderFilter) qs.set('workspace', folderFilter);
      if (statusFilter) qs.set('status', statusFilter);
      if (keyword) qs.set('keyword', keyword);
      const res = await fetch(`/api/admin/audits/export?${qs.toString()}`, {
        headers: token ? { Authorization: `Bearer ${token}` } : {},
      });
      if (!res.ok) throw new Error(`导出失败 (${res.status})`);
      const blob = await res.blob();
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `mcp-audits.${format}`;
      a.click();
      URL.revokeObjectURL(url);
      message.success(`已导出 ${format.toUpperCase()} 审计日志`);
    } catch (e: any) {
      message.error(e.message || '导出失败');
    }
  };

  const moreMenuItems: MenuProps['items'] = [
    { key: 'export_csv', icon: <DownloadOutlined />, label: '导出审计日志 (CSV)', onClick: () => downloadServerExport('csv') },
    { key: 'export_jsonl', icon: <DownloadOutlined />, label: '导出审计日志 (JSONL / SIEM)', onClick: () => downloadServerExport('jsonl') },
    { key: 'export', icon: <DownloadOutlined />, label: '导出当前页 (JSON)', onClick: exportJson },
    { type: 'divider' },
    { key: 'purge', icon: <DeleteOutlined />, label: '清理旧记录', danger: true, onClick: openPurgeModal },
  ];

  return (
    <Space direction="vertical" size={16} style={{ width: '100%' }}>
      <PageHeader
        title="活动记录"
        description={
          <Space size={12} wrap>
            <span>成功率 {stats.rate}%</span>
            <span>·</span>
            <span>平均耗时 {stats.avgMs} ms</span>
            <span>·</span>
            <span>可撤销 {stats.undoable} 处改动</span>
            <span>·</span>
            <StatusDot
              status={wsConnected ? 'ok' : 'idle'}
              label={wsConnected ? '实时同步中' : '自动同步'}
              muted
            />
          </Space>
        }
        extra={
          <Space size={8} wrap>
            <Segmented
              size="small"
              value={viewTab}
              onChange={(v) => {
                const next = v as 'activity' | 'conversations';
                setViewTab(next);
                syncUrlParams({ tab: next, page: 1 });
              }}
              options={[
                { label: '工具活动', value: 'activity', icon: <UnorderedListOutlined /> },
                { label: '远端对话', value: 'conversations', icon: <MessageOutlined /> },
              ]}
            />
            <Tooltip title="立即刷新">
              <Button icon={<ReloadOutlined />} loading={loading} onClick={loadAll} />
            </Tooltip>
            <Dropdown menu={{ items: moreMenuItems }} trigger={['click']} placement="bottomRight">
              <Tooltip title="更多操作">
                <Button icon={<MoreOutlined />} />
              </Tooltip>
            </Dropdown>
          </Space>
        }
      />

      {viewTab === 'conversations' ? (
        <Card>
          <AgentLogsTimeline />
        </Card>
      ) : (
        <>

      {runningProcs.length > 0 && (
        <Card
          size="small"
          title={
            <Space size={8}>
              <PlayCircleOutlined className="text-success" />
              <span>运行中的后台程序 ({runningProcs.length})</span>
            </Space>
          }
        >
          <Space direction="vertical" size={8} style={{ width: '100%' }}>
            {runningProcs.map((p) => (
              <div
                key={p.id}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 12,
                  flexWrap: 'wrap',
                }}
              >
                <Space size={10} wrap>
                  <StatusDot status="ok" label="运行中" muted />
                  <span className="text-13 fw-500 text-primary">{p.workspace}</span>
                  <code className="font-mono text-12 text-secondary">{p.command}</code>
                  <RelativeTime value={p.started_at} />
                </Space>
                <Button
                  size="small"
                  danger
                  icon={<StopOutlined />}
                  onClick={() => handleStopProc(p.id)}
                >
                  停止
                </Button>
              </div>
            ))}
          </Space>
        </Card>
      )}

      <div ref={listCardRef}>
      <Card>
        <div className="audit-filter-stack">
          {/* Row 1: Quick Category Chips (with live counts) + Keyword Search */}
          <div className="filter-bar" style={{ marginBottom: 0 }}>
            <div className="chip-group" role="tablist" aria-label="活动分类筛选">
              {CHIPS.map((c) => (
                <button
                  key={c.key}
                  type="button"
                  role="tab"
                  aria-selected={chip === c.key}
                  className={`chip-btn ${chip === c.key ? 'chip-btn-active' : ''}`}
                  onClick={() => {
                    setChip(c.key);
                    setPage(1);
                    syncUrlParams({ filter: c.key, page: 1 });
                  }}
                >
                  <span>{c.label}</span>
                  <span className="chip-btn-count">{chipCounts[c.key]}</span>
                </button>
              ))}
            </div>

            <Input
              allowClear
              prefix={<SearchOutlined style={{ color: 'var(--text-tertiary)' }} />}
              placeholder="搜索文件名、工具名、命令或报错..."
              value={keywordInput}
              onChange={(e) => {
                setKeywordInput(e.target.value);
                setPage(1);
              }}
              onPressEnter={() => {
                setKeyword(keywordInput.trim());
                setPage(1);
                syncUrlParams({ q: keywordInput.trim(), page: 1 });
              }}
              style={{ width: 280, maxWidth: '100%', borderRadius: 9999 }}
            />
          </div>

          {/* Row 2: Faceted Filters + Result Count & Reset */}
          <div className="filter-bar" style={{ marginBottom: 0 }}>
            <Space size={8} wrap>
              <Select
                showSearch
                allowClear
                value={connFilter || undefined}
                onChange={(v) => {
                  const next = v || '';
                  setConnFilter(next);
                  setPage(1);
                  syncUrlParams({ conn: next, page: 1 });
                }}
                style={{ width: 150 }}
                placeholder="全部连接"
                options={connections.map((c) => ({ value: c, label: c }))}
              />
              <Select
                showSearch
                allowClear
                value={folderFilter || undefined}
                onChange={(v) => {
                  const next = v || '';
                  setFolderFilter(next);
                  setPage(1);
                  syncUrlParams({ folder: next, page: 1 });
                }}
                style={{ width: 160 }}
                placeholder="全部项目文件夹"
                options={folders.map((f) => ({ value: f, label: f }))}
              />
              <Select
                allowClear
                value={statusFilter || undefined}
                onChange={(v) => {
                  const next = (v || '') as StatusFilter;
                  setStatusFilter(next);
                  setPage(1);
                  syncUrlParams({ outcome: next, page: 1 });
                }}
                style={{ width: 120 }}
                placeholder="全部状态"
                options={[
                  { value: 'ok', label: '执行成功' },
                  { value: 'blocked', label: '已被拦下' },
                  { value: 'error', label: '执行报错' },
                ]}
              />
              <Select
                allowClear
                value={timeRange || undefined}
                onChange={(v) => {
                  const next = (v || '') as TimeRange;
                  setTimeRange(next);
                  setPage(1);
                  syncUrlParams({ time: next, page: 1 });
                }}
                style={{ width: 125 }}
                placeholder="全部时间"
                options={[
                  { value: '1h', label: '近 1 小时' },
                  { value: '24h', label: '近 24 小时' },
                  { value: '7d', label: '近 7 天' },
                  { value: '30d', label: '近 30 天' },
                ]}
              />
              {hasActiveFilters && (
                <Button
                  type="text"
                  size="small"
                  icon={<CloseCircleOutlined />}
                  onClick={handleResetFilters}
                  style={{ color: 'var(--color-primary)' }}
                >
                  重置筛选
                </Button>
              )}
            </Space>

            <span className="text-12 text-secondary">
              {hasActiveFilters
                ? `筛选命中 ${timelineEntries.length} 条（共 ${totalUnfilteredCount} 条）`
                : `共 ${timelineEntries.length} 条记录`}
            </span>
          </div>
        </div>

        {pendingLiveAudits.length > 0 && (
          <div className="audit-live-banner">
            <span className="text-13 text-primary">
              收到 <strong>{pendingLiveAudits.length}</strong> 条新活动（为避免打断浏览已暂存）
            </span>
            <Button type="link" size="small" onClick={handleFlushLiveAudits} style={{ padding: 0 }}>
              回到第 1 页查看 →
            </Button>
          </div>
        )}

        <ActivityTimeline
          entries={pagedEntries}
          loading={loading}
          hasActiveFilters={hasActiveFilters}
          onResetFilters={handleResetFilters}
          onSelectAudit={setDetailAudit}
          onOpenDiff={handleOpenDiff}
          onUndoSingle={handleUndoSingle}
          onUndoBatch={handleUndoBatch}
          onRefresh={loadAll}
        />

        {timelineEntries.length > 0 && (
          <div className="audit-pagination-bar">
            <Pagination
              current={safePage}
              pageSize={pageSize}
              total={timelineEntries.length}
              pageSizeOptions={['20', '50', '100']}
              showSizeChanger
              showQuickJumper={timelineEntries.length > pageSize * 3}
              showTotal={(total, range) => `第 ${range[0]}-${range[1]} 条 / 共 ${total} 条`}
              onChange={(nextPage, nextSize) => {
                if (nextSize !== pageSize) {
                  setPageSize(nextSize);
                  setPage(1);
                  syncUrlParams({ page: 1 });
                } else {
                  setPage(nextPage);
                  syncUrlParams({ page: nextPage });
                }
                if (nextPage === 1 && pendingLiveAudits.length > 0) {
                  setAudits((prev) => [...pendingLiveAudits, ...prev].slice(0, 500));
                  setPendingLiveAudits([]);
                }
                listCardRef.current?.scrollIntoView({ behavior: 'smooth', block: 'start' });
              }}
            />
          </div>
        )}
      </Card>
      </div>
        </>
      )}

      <AuditDetailDrawer record={detailAudit} onClose={() => setDetailAudit(null)} />

      <SnapshotDiffDrawer
        open={diffOpen}
        loading={diffLoading}
        data={diffData}
        onClose={() => setDiffOpen(false)}
        onRollback={(id) => handleUndoSingle(id, diffData?.summary.rel_path || '')}
      />
    </Space>
  );
};
