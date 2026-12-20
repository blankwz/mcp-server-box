import { createElement, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Input, Modal, Radio, Select, message } from 'antd';
import {
  AuditRecord,
  ManagedProcess,
  SnapshotDiffResponse,
  SnapshotItem,
  apiFetch,
  getAdminToken,
} from '../../api';
import { useNavigation } from '../../utils/navigation';
import { TOOL_VERB_MAP } from '../../utils/terminology';
import type { TimelineEntry } from './ActivityTimeline';

export type ChipFilter = 'all' | 'write' | 'blocked' | 'exec' | 'undoable';
export type TimeRange = '' | '1h' | '24h' | '7d' | '30d';
export type StatusFilter = '' | 'ok' | 'blocked' | 'error';

export const AUDIT_CHIPS: { key: ChipFilter; label: string }[] = [
  { key: 'all', label: '全部' },
  { key: 'write', label: '修改' },
  { key: 'blocked', label: '被拦下' },
  { key: 'exec', label: '命令' },
  { key: 'undoable', label: '可撤销' },
];

export function useAuditController() {
  const { params, navigate, refreshStatus } = useNavigation();

  const [audits, setAudits] = useState<AuditRecord[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [procs, setProcs] = useState<ManagedProcess[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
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
    if (params.outcome !== undefined) setStatusFilter((params.outcome as StatusFilter) || '');
    if (params.time !== undefined) setTimeRange((params.time as TimeRange) || '');
    if (params.q !== undefined) {
      setKeywordInput(params.q || '');
      setKeyword(params.q || '');
    }
    if (params.page !== undefined) {
      const parsed = Number(params.page);
      setPage(Number.isFinite(parsed) && parsed >= 1 ? Math.floor(parsed) : 1);
    }
  }, [
    params.tab,
    params.filter,
    params.status,
    params.conn,
    params.folder,
    params.outcome,
    params.time,
    params.q,
    params.page,
  ]);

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
    setLoadError(null);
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
    } catch (e: unknown) {
      setLoadError(e instanceof Error ? e.message : '加载活动记录失败');
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadAll();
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

  const { timelineEntries, chipCounts } = useMemo(() => {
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
    const undoableSnapEntries =
      statusFilter && statusFilter !== 'ok' ? [] : toSnapEntries(undoableBatchMap);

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

    const writeAudits = baseAudits.filter(
      (a) => (TOOL_VERB_MAP[a.tool_name]?.category || 'system') === 'write'
    );
    const blockedAudits = baseAudits.filter((a) => isRealBlocked(a));
    const execAudits = baseAudits.filter(
      (a) => (TOOL_VERB_MAP[a.tool_name]?.category || 'system') === 'exec'
    );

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
    if (chip === 'undoable') combined = undoableSnapEntries;
    else if (chip === 'write') combined = [...allSnapEntries, ...toAuditEntries(writeAudits)];
    else if (chip === 'blocked') combined = toAuditEntries(blockedAudits);
    else if (chip === 'exec') combined = toAuditEntries(execAudits);
    else combined = [...allSnapEntries, ...toAuditEntries(baseAudits)];

    combined.sort((a, b) => new Date(b.timestamp).getTime() - new Date(a.timestamp).getTime());

    return { timelineEntries: combined, chipCounts: counts };
  }, [audits, snapshots, chip, connFilter, folderFilter, statusFilter, maxAgeMs, keyword]);

  const hasActiveFilters =
    chip !== 'all' ||
    Boolean(connFilter) ||
    Boolean(folderFilter) ||
    Boolean(statusFilter) ||
    Boolean(timeRange) ||
    Boolean(keywordInput.trim());

  const totalPages = Math.max(1, Math.ceil(timelineEntries.length / pageSize));
  const safePage = Math.min(page, totalPages);

  useEffect(() => {
    if (page > totalPages) setPage(totalPages);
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
      total > 0 ? Math.round(audits.reduce((s, a) => s + (a.duration_ms || 0), 0) / total) : 0;
    const undoable = snapshots.filter((s) => !s.rolled_back).length;
    return { rate, avgMs, undoable };
  }, [audits, snapshots]);

  const handleOpenDiff = async (id: number) => {
    setDiffOpen(true);
    setDiffLoading(true);
    setDiffData(null);
    try {
      setDiffData(await apiFetch<SnapshotDiffResponse>(`/api/admin/snapshots/${id}/diff`));
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '加载差异失败');
    } finally {
      setDiffLoading(false);
    }
  };

  const handleUndoSingle = async (id: number, relPath: string) => {
    try {
      await apiFetch(`/api/admin/snapshots/${id}/rollback`, { method: 'POST' });
      message.success(`已撤销对 ${relPath} 的改动`);
      if (diffData?.summary.id === id) {
        await handleOpenDiff(id);
      }
      await loadAll();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '撤销失败');
    }
  };

  const handleUndoBatch = async (batchId: string) => {
    try {
      const res = await apiFetch<{ succeeded: unknown[]; failed: unknown[] }>(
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
      await loadAll();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '批量撤销失败');
    }
  };

  const handleStopProc = async (id: string) => {
    try {
      await apiFetch(`/api/admin/processes/${id}/stop`, { method: 'POST' });
      message.success('已停止该后台程序');
      await loadAll();
      await refreshStatus();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '停止失败');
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

  const downloadServerExport = async (format: 'csv' | 'jsonl') => {
    try {
      const token = getAdminToken();
      const qs = new URLSearchParams({ format, limit: '5000' });
      if (folderFilter) qs.set('workspace', folderFilter);
      if (statusFilter) qs.set('status', statusFilter);
      if (keyword) qs.set('keyword', keyword);
      const res = await fetch(`/api/admin/audits/export?${qs.toString()}`, {
        headers: token
          ? { Authorization: `Bearer ${token}`, 'x-admin-token': token }
          : {},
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
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '导出失败');
    }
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
      content: createElement(
        'div',
        { className: 'mb-stack-12' },
        createElement(
          Radio.Group,
          {
            defaultValue: scope,
            onChange: (e) => {
              scope = e.target.value as 'all' | 'older_than_days';
            },
          },
          createElement(Radio, { value: 'older_than_days' }, '清理 7 天前的记录'),
          createElement(Radio, { value: 'all' }, '清空全部记录')
        ),
        createElement(Select, {
          defaultValue: targetWs,
          style: { width: '100%' },
          onChange: (v: unknown) => {
            targetWs = String(v || '');
          },
          options: [
            { value: '', label: '全部项目文件夹' },
            ...folders.map((w) => ({ value: w, label: `仅文件夹：${w}` })),
          ],
        }),
        createElement(Input.Password, {
          placeholder: '请输入管理员密码确认',
          onChange: (e) => {
            pw = e.target.value;
          },
        })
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
          await loadAll();
        } catch (e: unknown) {
          message.error(e instanceof Error ? e.message : '清理失败');
          return Promise.reject();
        }
      },
    });
  };

  return {
    audits,
    loading,
    loadError,
    wsConnected,
    viewTab,
    setViewTab,
    chip,
    setChip,
    connFilter,
    setConnFilter,
    folderFilter,
    setFolderFilter,
    statusFilter,
    setStatusFilter,
    timeRange,
    setTimeRange,
    keywordInput,
    setKeywordInput,
    page,
    setPage,
    pageSize,
    setPageSize,
    safePage,
    pendingLiveAudits,
    setPendingLiveAudits,
    setAudits,
    detailAudit,
    setDetailAudit,
    diffOpen,
    setDiffOpen,
    diffLoading,
    diffData,
    listCardRef,
    connections,
    folders,
    timelineEntries,
    pagedEntries,
    chipCounts,
    hasActiveFilters,
    runningProcs,
    stats,
    syncUrlParams,
    loadAll,
    handleResetFilters,
    handleFlushLiveAudits,
    handleOpenDiff,
    handleUndoSingle,
    handleUndoBatch,
    handleStopProc,
    exportJson,
    downloadServerExport,
    openPurgeModal,
  };
}
