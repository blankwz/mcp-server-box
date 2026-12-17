import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Button,
  Card,
  Dropdown,
  Input,
  Modal,
  Radio,
  Segmented,
  Select,
  Space,
  Tooltip,
  message,
} from 'antd';
import type { MenuProps } from 'antd';
import {
  DeleteOutlined,
  DownloadOutlined,
  MessageOutlined,
  MoreOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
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
type TimeRange = '' | '1h' | '24h' | '7d';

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
  const [timeRange, setTimeRange] = useState<TimeRange>((params.time as TimeRange) || '');

  const [detailAudit, setDetailAudit] = useState<AuditRecord | null>(null);
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffData, setDiffData] = useState<SnapshotDiffResponse | null>(null);
  const wsRef = useRef<WebSocket | null>(null);

  useEffect(() => {
    const f = params.filter || params.status;
    if (f === 'write' || f === 'blocked' || f === 'exec' || f === 'undoable' || f === 'all') {
      setChip(f);
    }
    if (params.conn !== undefined) setConnFilter(params.conn || '');
    if (params.folder !== undefined) setFolderFilter(params.folder || '');
    if (params.time !== undefined) setTimeRange((params.time as TimeRange) || '');
  }, [params.filter, params.status, params.conn, params.folder, params.time]);

  const syncUrlParams = (next: {
    filter?: ChipFilter;
    conn?: string;
    folder?: string;
    time?: TimeRange;
  }) => {
    navigate('activity', {
      filter: (next.filter ?? chip) === 'all' ? undefined : (next.filter ?? chip),
      conn: (next.conn ?? connFilter) || undefined,
      folder: (next.folder ?? folderFilter) || undefined,
      time: (next.time ?? timeRange) || undefined,
    });
  };

  const loadAll = useCallback(async () => {
    setLoading(true);
    try {
      const [aData, sData, pData] = await Promise.all([
        apiFetch<AuditRecord[]>('/api/admin/audits?limit=200'),
        apiFetch<SnapshotItem[]>('/api/admin/snapshots?limit=250'),
        apiFetch<ManagedProcess[]>('/api/admin/processes').catch(() => [] as ManagedProcess[]),
      ]);
      setAudits(aData);
      setSnapshots(sData);
      setProcs(pData);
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
          setAudits((prev) => [rec, ...prev].slice(0, 300));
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
          : 0;

  const timelineEntries = useMemo<TimelineEntry[]>(() => {
    const now = Date.now();
    const inTimeRange = (ts: string) => {
      if (maxAgeMs <= 0) return true;
      const ms = new Date(ts).getTime();
      return Number.isNaN(ms) || now - ms <= maxAgeMs;
    };

    const batchMap = new Map<string, SnapshotItem[]>();
    for (const s of snapshots) {
      if (connFilter && s.token_name !== connFilter) continue;
      if (folderFilter && s.workspace !== folderFilter) continue;
      if (!inTimeRange(s.timestamp)) continue;
      if (chip === 'undoable' && s.rolled_back) continue;
      const arr = batchMap.get(s.batch_id) || [];
      arr.push(s);
      batchMap.set(s.batch_id, arr);
    }

    const snapEntries: TimelineEntry[] = Array.from(batchMap.entries()).map(([batchId, items]) => ({
      kind: 'snapshot_batch',
      key: `snap:${batchId}`,
      timestamp: items[0].timestamp,
      batchId,
      tokenName: items[0].token_name,
      workspace: items[0].workspace,
      items,
    }));

    if (chip === 'undoable') {
      return snapEntries.sort(
        (a, b) => new Date(b.timestamp).getTime() - new Date(a.timestamp).getTime()
      );
    }

    const auditEntries: TimelineEntry[] = audits
      .filter((a) => {
        if (connFilter && a.token_name !== connFilter) return false;
        if (folderFilter && (a.workspace || '') !== folderFilter) return false;
        if (!inTimeRange(a.timestamp)) return false;
        const cat = TOOL_VERB_MAP[a.tool_name]?.category || 'system';
        if (chip === 'blocked') {
          const isProbe =
            a.status === 'challenge' ||
            (a.tool_name === 'mcp_http_auth' &&
              (a.error_message || '').includes('missing Bearer token'));
          return a.status === 'blocked' && !isProbe;
        }
        if (chip === 'write') return cat === 'write';
        if (chip === 'exec') return cat === 'exec';
        return true;
      })
      .map((rec) => ({
        kind: 'audit',
        key: `audit:${rec.id}`,
        timestamp: rec.timestamp,
        record: rec,
      }));

    const combined =
      chip === 'all' || chip === 'write' ? [...snapEntries, ...auditEntries] : auditEntries;

    return combined.sort(
      (a, b) => new Date(b.timestamp).getTime() - new Date(a.timestamp).getTime()
    );
  }, [audits, snapshots, chip, connFilter, folderFilter, maxAgeMs]);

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

  const moreMenuItems: MenuProps['items'] = [
    { key: 'export', icon: <DownloadOutlined />, label: '导出记录 (JSON)', onClick: exportJson },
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
              onChange={(v) => setViewTab(v as 'activity' | 'conversations')}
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

      <Card>
        <div className="filter-bar">
          <div className="chip-group">
            {CHIPS.map((c) => (
              <button
                key={c.key}
                type="button"
                className={`chip-btn ${chip === c.key ? 'chip-btn-active' : ''}`}
                onClick={() => {
                  setChip(c.key);
                  syncUrlParams({ filter: c.key });
                }}
              >
                {c.label}
              </button>
            ))}
          </div>

          <Space size={8} wrap>
            <Select
              size="small"
              value={connFilter}
              onChange={(v) => {
                setConnFilter(v || '');
                syncUrlParams({ conn: v || '' });
              }}
              style={{ width: 140 }}
              placeholder="全部连接"
              allowClear
              options={[
                { value: '', label: '全部连接' },
                ...connections.map((c) => ({ value: c, label: c })),
              ]}
            />
            <Select
              size="small"
              value={folderFilter}
              onChange={(v) => {
                setFolderFilter(v || '');
                syncUrlParams({ folder: v || '' });
              }}
              style={{ width: 140 }}
              placeholder="全部文件夹"
              allowClear
              options={[
                { value: '', label: '全部文件夹' },
                ...folders.map((f) => ({ value: f, label: f })),
              ]}
            />
            <Select
              size="small"
              value={timeRange}
              onChange={(v) => {
                const next = (v || '') as TimeRange;
                setTimeRange(next);
                syncUrlParams({ time: next });
              }}
              style={{ width: 110 }}
              options={[
                { value: '', label: '全部时间' },
                { value: '1h', label: '近 1 小时' },
                { value: '24h', label: '近 24 小时' },
                { value: '7d', label: '近 7 天' },
              ]}
            />
          </Space>
        </div>

        <ActivityTimeline
          entries={timelineEntries}
          loading={loading}
          onSelectAudit={setDetailAudit}
          onOpenDiff={handleOpenDiff}
          onUndoSingle={handleUndoSingle}
          onUndoBatch={handleUndoBatch}
          onRefresh={loadAll}
        />
      </Card>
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
