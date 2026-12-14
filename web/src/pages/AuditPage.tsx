import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Alert,
  Badge,
  Button,
  Card,
  Collapse,
  Descriptions,
  Drawer,
  Empty,
  Input,
  Modal,
  Popconfirm,
  Radio,
  Segmented,
  Select,
  Space,
  Table,
  Tabs,
  Tag,
  Timeline,
  Tooltip,
  Typography,
  message,
} from 'antd';
import {
  AppstoreOutlined,
  DeleteOutlined,
  DiffOutlined,
  DownloadOutlined,
  EyeOutlined,
  FileOutlined,
  HistoryOutlined,
  ReloadOutlined,
  RollbackOutlined,
  SearchOutlined,
  UnorderedListOutlined,
} from '@ant-design/icons';
import {
  AuditRecord,
  SnapshotDiffResponse,
  SnapshotItem,
  apiFetch,
  getAdminToken,
} from '../api';
import { ToolNameBadge } from '../components/ToolNameBadge';

function formatDateTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

const OP_COLOR: Record<string, string> = {
  write: 'blue',
  patch: 'orange',
  delete: 'red',
};

export const AuditPage: React.FC = () => {
  // Audit state
  const [audits, setAudits] = useState<AuditRecord[]>([]);
  const [wsConnected, setWsConnected] = useState(false);
  const [keyword, setKeyword] = useState('');
  const [statusFilter, setStatusFilter] = useState<string>('');
  const [toolFilter, setToolFilter] = useState<string>('');
  const [wsFilter, setWsFilter] = useState<string>('');
  const [tokenFilter, setTokenFilter] = useState<string>('');
  const [detailAudit, setDetailAudit] = useState<AuditRecord | null>(null);
  const wsRef = useRef<WebSocket | null>(null);

  // Snapshot state
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [snapLoading, setSnapLoading] = useState(false);
  const [snapViewMode, setSnapViewMode] = useState<'by_file' | 'by_batch' | 'flat'>('by_file');
  const [snapKeyword, setSnapKeyword] = useState('');
  const [snapWsFilter, setSnapWsFilter] = useState<string>('');
  const [snapOpFilter, setSnapOpFilter] = useState<string>('');
  const [snapStatusFilter, setSnapStatusFilter] = useState<string>('');
  const [selectedSnapIds, setSelectedSnapIds] = useState<React.Key[]>([]);

  // Diff drawer state
  const [diffOpen, setDiffOpen] = useState(false);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffData, setDiffData] = useState<SnapshotDiffResponse | null>(null);

  const loadAudits = async () => {
    try {
      const qs = new URLSearchParams();
      if (keyword) qs.set('keyword', keyword);
      if (statusFilter) qs.set('status', statusFilter);
      if (toolFilter) qs.set('tool', toolFilter);
      if (wsFilter) qs.set('workspace', wsFilter);
      qs.set('limit', '200');
      setAudits(await apiFetch<AuditRecord[]>(`/api/admin/audits?${qs.toString()}`));
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const loadSnapshots = async () => {
    setSnapLoading(true);
    try {
      const qs = new URLSearchParams();
      if (snapWsFilter) qs.set('workspace', snapWsFilter);
      if (snapOpFilter) qs.set('operation', snapOpFilter);
      if (snapKeyword) qs.set('keyword', snapKeyword);
      if (snapStatusFilter) qs.set('status', snapStatusFilter);
      qs.set('limit', '300');
      setSnapshots(await apiFetch<SnapshotItem[]>(`/api/admin/snapshots?${qs.toString()}`));
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setSnapLoading(false);
    }
  };

  useEffect(() => {
    loadAudits();
    loadSnapshots();

    const token = getAdminToken();
    const host = window.location.host;
    if (!token || !host) {
      setWsConnected(false);
      return;
    }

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
  }, []);

  // Client-side additional filter for instant responsiveness (especially in preview/WS stream)
  const filteredAudits = useMemo(() => {
    return audits.filter((a) => {
      if (statusFilter && a.status !== statusFilter) return false;
      if (toolFilter && a.tool_name !== toolFilter) return false;
      if (wsFilter && (a.workspace || '') !== wsFilter) return false;
      if (tokenFilter && a.token_name !== tokenFilter) return false;
      if (keyword.trim()) {
        const kw = keyword.trim().toLowerCase();
        const hay = `${a.workspace || ''} ${a.tool_name} ${a.token_name} ${a.args_summary} ${a.error_message || ''}`.toLowerCase();
        if (!hay.includes(kw)) return false;
      }
      return true;
    });
  }, [audits, statusFilter, toolFilter, wsFilter, tokenFilter, keyword]);

  const auditTools = useMemo(
    () => Array.from(new Set(audits.map((a) => a.tool_name))).sort(),
    [audits]
  );
  const auditWorkspaces = useMemo(
    () => Array.from(new Set(audits.map((a) => a.workspace || '').filter(Boolean))).sort(),
    [audits]
  );
  const auditTokens = useMemo(
    () => Array.from(new Set(audits.map((a) => a.token_name))).sort(),
    [audits]
  );

  const filteredSnapshots = useMemo(() => {
    return snapshots.filter((s) => {
      if (snapWsFilter && s.workspace !== snapWsFilter) return false;
      if (snapOpFilter && s.operation !== snapOpFilter) return false;
      if (snapStatusFilter === 'pending' && s.rolled_back) return false;
      if (snapStatusFilter === 'rolled_back' && !s.rolled_back) return false;
      if (snapKeyword.trim()) {
        const kw = snapKeyword.trim().toLowerCase();
        const hay = `${s.workspace} ${s.rel_path} ${s.token_name} ${s.batch_id}`.toLowerCase();
        if (!hay.includes(kw)) return false;
      }
      return true;
    });
  }, [snapshots, snapWsFilter, snapOpFilter, snapStatusFilter, snapKeyword]);

  const snapWorkspaces = useMemo(
    () => Array.from(new Set(snapshots.map((s) => s.workspace))).sort(),
    [snapshots]
  );

  // Group snapshots by workspace/rel_path (VS Code Local History / Git File Timeline style)
  const groupedByFile = useMemo(() => {
    const map = new Map<string, SnapshotItem[]>();
    for (const s of filteredSnapshots) {
      const key = `${s.workspace}::${s.rel_path}`;
      const arr = map.get(key) || [];
      arr.push(s);
      map.set(key, arr);
    }
    return Array.from(map.entries()).map(([key, items]) => ({
      key,
      workspace: items[0].workspace,
      rel_path: items[0].rel_path,
      latest: items[0],
      pendingCount: items.filter((i) => !i.rolled_back).length,
      items,
    }));
  }, [filteredSnapshots]);

  // Group snapshots by batch_id (Cursor Checkpoint / Transaction style)
  const groupedByBatch = useMemo(() => {
    const map = new Map<string, SnapshotItem[]>();
    for (const s of filteredSnapshots) {
      const arr = map.get(s.batch_id) || [];
      arr.push(s);
      map.set(s.batch_id, arr);
    }
    return Array.from(map.entries()).map(([batch_id, items]) => ({
      batch_id,
      timestamp: items[0].timestamp,
      token_name: items[0].token_name,
      pendingCount: items.filter((i) => !i.rolled_back).length,
      items,
    }));
  }, [filteredSnapshots]);

  const handleOpenDiff = async (id: number) => {
    setDiffOpen(true);
    setDiffLoading(true);
    setDiffData(null);
    try {
      const data = await apiFetch<SnapshotDiffResponse>(`/api/admin/snapshots/${id}/diff`);
      setDiffData(data);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setDiffLoading(false);
    }
  };

  const handleRollback = async (id: number) => {
    try {
      const res = await apiFetch<{ path: string }>(`/api/admin/snapshots/${id}/rollback`, {
        method: 'POST',
      });
      message.success(`已成功回滚文件：${res.path}`);
      if (diffData?.summary.id === id) {
        handleOpenDiff(id);
      }
      loadSnapshots();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleBatchRollback = async (payload: { ids?: number[]; batch_id?: string }) => {
    try {
      const res = await apiFetch<{ succeeded: { id: number; path: string }[]; failed: any[] }>(
        '/api/admin/snapshots/batch-rollback',
        {
          method: 'POST',
          body: JSON.stringify(payload),
        }
      );
      if (res.failed.length > 0) {
        message.warning(`批量回滚完成：成功 ${res.succeeded.length} 个，失败 ${res.failed.length} 个`);
      } else {
        message.success(`已成功批量回滚 ${res.succeeded.length} 个文件`);
      }
      setSelectedSnapIds([]);
      loadSnapshots();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const exportAuditsJson = () => {
    const blob = new Blob([JSON.stringify(filteredAudits, null, 2)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `mcp-audits-${new Date().toISOString().slice(0, 10)}.json`;
    a.click();
    URL.revokeObjectURL(url);
  };

  const auditStats = useMemo(() => {
    const ok = filteredAudits.filter((a) => a.status === 'ok').length;
    const blocked = filteredAudits.filter((a) => a.status === 'blocked').length;
    const err = filteredAudits.filter((a) => a.status === 'error').length;
    const avg =
      filteredAudits.length > 0
        ? Math.round(filteredAudits.reduce((s, a) => s + (a.duration_ms || 0), 0) / filteredAudits.length)
        : 0;
    return { total: filteredAudits.length, ok, blocked, err, avg };
  }, [filteredAudits]);

  const formatJsonPretty = (raw: string) => {
    try {
      return JSON.stringify(JSON.parse(raw), null, 2);
    } catch {
      return raw;
    }
  };

  return (
    <Card bodyStyle={{ paddingTop: 8 }}>
      <Tabs
        items={[
          {
            key: 'audits',
            label: (
              <Space>
                <span>实时审计日志</span>
                <Badge
                  status={wsConnected ? 'success' : 'processing'}
                  text={wsConnected ? 'WS 实时' : '轮询'}
                />
              </Space>
            ),
            children: (
              <Space direction="vertical" size="middle" style={{ width: '100%' }}>
                {/* 统计摘要条 */}
                <div
                  style={{
                    display: 'flex',
                    flexWrap: 'wrap',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: 12,
                    background: '#fafafa',
                    padding: '8px 12px',
                    borderRadius: 6,
                    border: '1px solid #f0f0f0',
                  }}
                >
                  <Space size={16} wrap>
                    <span>
                      共 <strong>{auditStats.total}</strong> 条
                    </span>
                    <Tag color="green" style={{ margin: 0 }}>
                      成功 {auditStats.ok}
                    </Tag>
                    <Tag color="red" style={{ margin: 0 }}>
                      拦截 {auditStats.blocked}
                    </Tag>
                    <Tag color="orange" style={{ margin: 0 }}>
                      异常 {auditStats.err}
                    </Tag>
                    <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                      平均耗时 {auditStats.avg} ms
                    </Typography.Text>
                  </Space>
                  <Button size="small" icon={<DownloadOutlined />} onClick={exportAuditsJson}>
                    导出 JSON
                  </Button>
                </div>

                {/* 多维筛选栏 */}
                <Space wrap>
                  <Input
                    prefix={<SearchOutlined style={{ color: '#bfbfbf' }} />}
                    placeholder="搜索工具 / 参数 / 报错信息"
                    value={keyword}
                    onChange={(e) => setKeyword(e.target.value)}
                    onPressEnter={loadAudits}
                    allowClear
                    style={{ width: 240 }}
                  />
                  <Select
                    value={statusFilter}
                    onChange={setStatusFilter}
                    style={{ width: 115 }}
                    options={[
                      { value: '', label: '全部状态' },
                      { value: 'ok', label: 'ok 成功' },
                      { value: 'blocked', label: 'blocked 拦截' },
                      { value: 'error', label: 'error 异常' },
                    ]}
                  />
                  <Select
                    value={toolFilter}
                    onChange={setToolFilter}
                    style={{ width: 155 }}
                    placeholder="全部工具"
                    allowClear
                    onClear={() => setToolFilter('')}
                    options={[
                      { value: '', label: '全部工具' },
                      ...auditTools.map((t) => ({ value: t, label: t })),
                    ]}
                  />
                  <Select
                    value={wsFilter}
                    onChange={setWsFilter}
                    style={{ width: 160 }}
                    placeholder="全部工作空间"
                    allowClear
                    onClear={() => setWsFilter('')}
                    options={[
                      { value: '', label: '全部工作空间' },
                      ...auditWorkspaces.map((w) => ({ value: w, label: w })),
                    ]}
                  />
                  <Select
                    value={tokenFilter}
                    onChange={setTokenFilter}
                    style={{ width: 155 }}
                    placeholder="全部 Token"
                    allowClear
                    onClear={() => setTokenFilter('')}
                    options={[
                      { value: '', label: '全部 Token' },
                      ...auditTokens.map((t) => ({ value: t, label: t })),
                    ]}
                  />
                  <Button type="primary" icon={<ReloadOutlined />} onClick={loadAudits}>
                    刷新
                  </Button>
                  <Button
                    danger
                    icon={<DeleteOutlined />}
                    onClick={() => {
                      let pw = '';
                      let scope: 'all' | 'older_than_days' = 'all';
                      let targetWs = wsFilter || '';
                      Modal.confirm({
                        title: '清除审计日志（需管理员密码）',
                        okText: '确认清除',
                        okButtonProps: { danger: true },
                        cancelText: '取消',
                        content: (
                          <Space direction="vertical" style={{ width: '100%', marginTop: 12 }}>
                            <Radio.Group
                              defaultValue="all"
                              onChange={(e) => {
                                scope = e.target.value;
                              }}
                            >
                              <Radio value="all">清空全部日志</Radio>
                              <Radio value="older_than_days">仅清理 7 天前日志</Radio>
                            </Radio.Group>
                            <Select
                              defaultValue={targetWs}
                              style={{ width: '100%' }}
                              onChange={(v) => {
                                targetWs = v;
                              }}
                              options={[
                                { value: '', label: '所有工作空间（不限定）' },
                                ...auditWorkspaces.map((w) => ({
                                  value: w,
                                  label: `仅工作空间：${w}`,
                                })),
                              ]}
                            />
                            <Input.Password
                              placeholder="请输入管理员密码确认"
                              onChange={(e) => {
                                pw = e.target.value;
                              }}
                            />
                          </Space>
                        ),
                        onOk: async () => {
                          if (!pw) {
                            message.error('请输入管理员密码');
                            return Promise.reject();
                          }
                          try {
                            const res = await apiFetch<{ deleted_audits: number }>(
                              '/api/admin/audits/purge',
                              {
                                method: 'POST',
                                body: JSON.stringify({
                                  password: pw,
                                  scope,
                                  days: 7,
                                  workspace: targetWs || undefined,
                                  include_snapshots: false,
                                }),
                              }
                            );
                            message.success(`已清除 ${res.deleted_audits} 条审计日志`);
                            loadAudits();
                          } catch (e: any) {
                            message.error(e.message);
                            return Promise.reject();
                          }
                        },
                      });
                    }}
                  >
                    清除日志
                  </Button>
                </Space>

                <Table
                  rowKey="id"
                  size="small"
                  dataSource={filteredAudits}
                  pagination={{ pageSize: 20, showSizeChanger: true }}
                  scroll={{ x: 'max-content' }}
                  onRow={(rec) => ({
                    onClick: () => setDetailAudit(rec),
                    style: { cursor: 'pointer' },
                  })}
                  columns={[
                    {
                      title: '时间',
                      dataIndex: 'timestamp',
                      width: 140,
                      render: (v: string) => (
                        <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                          {formatDateTime(v)}
                        </Typography.Text>
                      ),
                    },
                    {
                      title: '工作空间',
                      dataIndex: 'workspace',
                      width: 130,
                      render: (v?: string) =>
                        v ? (
                          <Tag color="geekblue" style={{ margin: 0 }}>
                            {v}
                          </Tag>
                        ) : (
                          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                            全局/系统
                          </Typography.Text>
                        ),
                    },
                    { title: 'Token', dataIndex: 'token_name', width: 135 },
                    {
                      title: '工具名称',
                      dataIndex: 'tool_name',
                      width: 230,
                      render: (v: string) => <ToolNameBadge name={v} />,
                    },
                    {
                      title: '参数 / 拦截原因',
                      dataIndex: 'args_summary',
                      ellipsis: true,
                      render: (args: string, rec) => (
                        <div>
                          <Typography.Text style={{ fontSize: 12 }}>{args}</Typography.Text>
                          {rec.error_message && (
                            <div>
                              <Typography.Text type="danger" style={{ fontSize: 12 }}>
                                {rec.error_message}
                              </Typography.Text>
                            </div>
                          )}
                        </div>
                      ),
                    },
                    {
                      title: '耗时',
                      dataIndex: 'duration_ms',
                      width: 80,
                      render: (ms: number) => `${ms}ms`,
                    },
                    {
                      title: '状态',
                      dataIndex: 'status',
                      width: 85,
                      render: (s: string) => (
                        <Tag color={s === 'ok' ? 'green' : s === 'blocked' ? 'red' : 'orange'}>
                          {s}
                        </Tag>
                      ),
                    },
                    {
                      title: '详情',
                      width: 65,
                      align: 'right',
                      render: (_, rec) => (
                        <Button
                          size="small"
                          type="link"
                          icon={<EyeOutlined />}
                          onClick={(e) => {
                            e.stopPropagation();
                            setDetailAudit(rec);
                          }}
                        />
                      ),
                    },
                  ]}
                />
              </Space>
            ),
          },
          {
            key: 'snapshots',
            label: (
              <Space size={6}>
                <HistoryOutlined />
                <span>文件快照与回滚</span>
                <Badge
                  count={snapshots.filter((s) => !s.rolled_back).length}
                  color="#1677ff"
                  size="small"
                />
              </Space>
            ),
            children: (
              <Space direction="vertical" size="middle" style={{ width: '100%' }}>
                {/* 顶部视图切换与筛选工具栏 */}
                <div
                  style={{
                    display: 'flex',
                    flexWrap: 'wrap',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: 12,
                  }}
                >
                  <Segmented
                    value={snapViewMode}
                    onChange={(v) => setSnapViewMode(v as 'by_file' | 'by_batch' | 'flat')}
                    options={[
                      {
                        value: 'by_file',
                        label: (
                          <Space size={4}>
                            <FileOutlined />
                            <span>按文件分组 ({groupedByFile.length})</span>
                          </Space>
                        ),
                      },
                      {
                        value: 'by_batch',
                        label: (
                          <Space size={4}>
                            <AppstoreOutlined />
                            <span>按批次 Checkpoint ({groupedByBatch.length})</span>
                          </Space>
                        ),
                      },
                      {
                        value: 'flat',
                        label: (
                          <Space size={4}>
                            <UnorderedListOutlined />
                            <span>列表多选 ({filteredSnapshots.length})</span>
                          </Space>
                        ),
                      },
                    ]}
                  />

                  <Space wrap>
                    {snapViewMode === 'flat' && selectedSnapIds.length > 0 && (
                      <Popconfirm
                        title={`确认批量回滚选中的 ${selectedSnapIds.length} 条快照？`}
                        onConfirm={() =>
                          handleBatchRollback({ ids: selectedSnapIds.map((k) => Number(k)) })
                        }
                      >
                        <Button type="primary" danger size="small" icon={<RollbackOutlined />}>
                          批量回滚已选 ({selectedSnapIds.length})
                        </Button>
                      </Popconfirm>
                    )}
                    <Button size="small" icon={<ReloadOutlined />} loading={snapLoading} onClick={loadSnapshots}>
                      刷新
                    </Button>
                  </Space>
                </div>

                {/* 筛选栏 */}
                <Space wrap>
                  <Input
                    prefix={<SearchOutlined style={{ color: '#bfbfbf' }} />}
                    placeholder="过滤文件路径 / 批次 ID / Token"
                    value={snapKeyword}
                    onChange={(e) => setSnapKeyword(e.target.value)}
                    allowClear
                    style={{ width: 240 }}
                  />
                  <Select
                    value={snapWsFilter}
                    onChange={setSnapWsFilter}
                    style={{ width: 145 }}
                    options={[
                      { value: '', label: '全部工作空间' },
                      ...snapWorkspaces.map((w) => ({ value: w, label: w })),
                    ]}
                  />
                  <Select
                    value={snapOpFilter}
                    onChange={setSnapOpFilter}
                    style={{ width: 120 }}
                    options={[
                      { value: '', label: '全部操作' },
                      { value: 'patch', label: 'patch 补丁' },
                      { value: 'write', label: 'write 写入' },
                      { value: 'delete', label: 'delete 删除' },
                    ]}
                  />
                  <Select
                    value={snapStatusFilter}
                    onChange={setSnapStatusFilter}
                    style={{ width: 120 }}
                    options={[
                      { value: '', label: '全部状态' },
                      { value: 'pending', label: '可回滚' },
                      { value: 'rolled_back', label: '已回滚' },
                    ]}
                  />
                </Space>

                {/* 视图 1：按文件分组（文件时间线，解决多文件难找问题） */}
                {snapViewMode === 'by_file' &&
                  (groupedByFile.length === 0 ? (
                    <Empty description="暂无匹配的文件快照" />
                  ) : (
                    <Collapse
                      size="small"
                      defaultActiveKey={groupedByFile.slice(0, 3).map((g) => g.key)}
                      items={groupedByFile.map((group) => ({
                        key: group.key,
                        label: (
                          <Space size={8} wrap>
                            <Tag color="geekblue" style={{ margin: 0 }}>
                              {group.workspace}
                            </Tag>
                            <Typography.Text strong code style={{ fontSize: 13 }}>
                              {group.rel_path}
                            </Typography.Text>
                            <Tag style={{ margin: 0 }}>{group.items.length} 次变更</Tag>
                            {group.pendingCount > 0 ? (
                              <Tag color="blue" style={{ margin: 0 }}>
                                {group.pendingCount} 个可回滚
                              </Tag>
                            ) : (
                              <Tag color="default" style={{ margin: 0 }}>
                                已全部回滚
                              </Tag>
                            )}
                          </Space>
                        ),
                        extra: (
                          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                            最近：{formatDateTime(group.latest.timestamp)}
                          </Typography.Text>
                        ),
                        children: (
                          <Timeline
                            style={{ marginTop: 8, marginBottom: -8 }}
                            items={group.items.map((item) => ({
                              color: item.rolled_back ? 'gray' : OP_COLOR[item.operation] || 'blue',
                              children: (
                                <div
                                  style={{
                                    display: 'flex',
                                    flexWrap: 'wrap',
                                    justifyContent: 'space-between',
                                    alignItems: 'center',
                                    gap: 8,
                                  }}
                                >
                                  <Space size={8} wrap>
                                    <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                                      #{item.id} · {formatDateTime(item.timestamp)}
                                    </Typography.Text>
                                    <Tag color={OP_COLOR[item.operation] || 'default'} style={{ margin: 0 }}>
                                      {item.operation}
                                    </Tag>
                                    <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                                      by <strong>{item.token_name}</strong> · 原大小 {formatBytes(item.size_bytes)} · 批次 <code>{item.batch_id}</code>
                                    </Typography.Text>
                                    {item.rolled_back && (
                                      <Tag color="blue" style={{ margin: 0 }}>
                                        已回滚
                                      </Tag>
                                    )}
                                  </Space>
                                  <Space size={6}>
                                    <Button
                                      size="small"
                                      icon={<DiffOutlined />}
                                      onClick={() => handleOpenDiff(item.id)}
                                    >
                                      查看 Diff
                                    </Button>
                                    <Popconfirm
                                      title={`确认将 ${item.rel_path} 回滚到此版本前状态？`}
                                      onConfirm={() => handleRollback(item.id)}
                                    >
                                      <Button size="small" icon={<RollbackOutlined />}>
                                        回滚到此版本
                                      </Button>
                                    </Popconfirm>
                                  </Space>
                                </div>
                              ),
                            }))}
                          />
                        ),
                      }))}
                    />
                  ))}

                {/* 视图 2：按批次 Checkpoint 分组（支持整批一键回滚） */}
                {snapViewMode === 'by_batch' &&
                  (groupedByBatch.length === 0 ? (
                    <Empty description="暂无匹配的操作批次" />
                  ) : (
                    <Space direction="vertical" size="small" style={{ width: '100%' }}>
                      {groupedByBatch.map((batch) => (
                        <Card
                          key={batch.batch_id}
                          size="small"
                          title={
                            <Space size={8} wrap>
                              <Tag color="purple" style={{ margin: 0 }}>
                                Checkpoint {batch.batch_id}
                              </Tag>
                              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                                {formatDateTime(batch.timestamp)} · 操作者 {batch.token_name} · 涉及 {batch.items.length} 个文件
                              </Typography.Text>
                            </Space>
                          }
                          extra={
                            <Popconfirm
                              title={`确认整批回滚 ${batch.batch_id} 中的全部 ${batch.items.length} 个文件？`}
                              onConfirm={() => handleBatchRollback({ batch_id: batch.batch_id })}
                            >
                              <Button
                                size="small"
                                danger={batch.pendingCount > 0}
                                icon={<RollbackOutlined />}
                              >
                                整批一键回滚 ({batch.items.length})
                              </Button>
                            </Popconfirm>
                          }
                        >
                          <Table
                            rowKey="id"
                            size="small"
                            pagination={false}
                            dataSource={batch.items}
                            columns={[
                              {
                                title: '工作空间 / 文件路径',
                                render: (_, rec) => (
                                  <Space size={6}>
                                    <Tag style={{ margin: 0 }}>{rec.workspace}</Tag>
                                    <Typography.Text code>{rec.rel_path}</Typography.Text>
                                  </Space>
                                ),
                              },
                              {
                                title: '操作',
                                dataIndex: 'operation',
                                width: 85,
                                render: (v: string) => <Tag color={OP_COLOR[v]}>{v}</Tag>,
                              },
                              {
                                title: '原大小',
                                dataIndex: 'size_bytes',
                                width: 90,
                                render: (v: number) => formatBytes(v),
                              },
                              {
                                title: '状态',
                                dataIndex: 'rolled_back',
                                width: 85,
                                render: (rb: boolean) => (
                                  <Tag color={rb ? 'blue' : 'default'}>{rb ? '已回滚' : '可回滚'}</Tag>
                                ),
                              },
                              {
                                title: '操作',
                                width: 175,
                                align: 'right',
                                render: (_, rec) => (
                                  <Space size={4}>
                                    <Button
                                      size="small"
                                      type="link"
                                      icon={<DiffOutlined />}
                                      onClick={() => handleOpenDiff(rec.id)}
                                    >
                                      Diff
                                    </Button>
                                    <Popconfirm
                                      title={`确认回滚 ${rec.rel_path}？`}
                                      onConfirm={() => handleRollback(rec.id)}
                                    >
                                      <Button size="small" type="link" icon={<RollbackOutlined />}>
                                        回滚
                                      </Button>
                                    </Popconfirm>
                                  </Space>
                                ),
                              },
                            ]}
                          />
                        </Card>
                      ))}
                    </Space>
                  ))}

                {/* 视图 3：扁平列表（多选批量回滚） */}
                {snapViewMode === 'flat' && (
                  <Table
                    rowKey="id"
                    size="small"
                    loading={snapLoading}
                    dataSource={filteredSnapshots}
                    pagination={{ pageSize: 20, showSizeChanger: true }}
                    scroll={{ x: 'max-content' }}
                    rowSelection={{
                      selectedRowKeys: selectedSnapIds,
                      onChange: (keys) => setSelectedSnapIds(keys),
                    }}
                    columns={[
                      { title: 'ID', dataIndex: 'id', width: 65 },
                      {
                        title: '时间',
                        dataIndex: 'timestamp',
                        width: 140,
                        render: (v: string) => (
                          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                            {formatDateTime(v)}
                          </Typography.Text>
                        ),
                      },
                      {
                        title: '批次',
                        dataIndex: 'batch_id',
                        width: 100,
                        render: (v: string) => <Typography.Text code style={{ fontSize: 12 }}>{v}</Typography.Text>,
                      },
                      { title: '工作空间', dataIndex: 'workspace', width: 110 },
                      {
                        title: '文件路径',
                        dataIndex: 'rel_path',
                        render: (v: string) => <Typography.Text code>{v}</Typography.Text>,
                      },
                      {
                        title: '操作',
                        dataIndex: 'operation',
                        width: 80,
                        render: (v: string) => <Tag color={OP_COLOR[v]}>{v}</Tag>,
                      },
                      {
                        title: '原大小',
                        dataIndex: 'size_bytes',
                        width: 85,
                        render: (v: number) => formatBytes(v),
                      },
                      {
                        title: '状态',
                        dataIndex: 'rolled_back',
                        width: 85,
                        render: (rb: boolean) => (
                          <Tag color={rb ? 'blue' : 'default'}>{rb ? '已回滚' : '可回滚'}</Tag>
                        ),
                      },
                      {
                        title: '操作',
                        width: 165,
                        align: 'right',
                        render: (_, rec) => (
                          <Space size={4}>
                            <Button
                              size="small"
                              icon={<DiffOutlined />}
                              onClick={() => handleOpenDiff(rec.id)}
                            >
                              Diff
                            </Button>
                            <Popconfirm
                              title={`确认将 ${rec.rel_path} 回滚到操作前状态？`}
                              onConfirm={() => handleRollback(rec.id)}
                            >
                              <Button size="small" icon={<RollbackOutlined />}>
                                回滚
                              </Button>
                            </Popconfirm>
                          </Space>
                        ),
                      },
                    ]}
                  />
                )}
              </Space>
            ),
          },
        ]}
      />

      {/* 审计详情抽屉 */}
      <Drawer
        title={detailAudit ? `审计详情 #${detailAudit.id} · ${detailAudit.tool_name}` : '审计详情'}
        open={!!detailAudit}
        onClose={() => setDetailAudit(null)}
        width={560}
      >
        {detailAudit && (
          <Space direction="vertical" size="middle" style={{ width: '100%' }}>
            <Descriptions size="small" bordered column={2}>
              <Descriptions.Item label="时间" span={2}>
                {detailAudit.timestamp}
              </Descriptions.Item>
              <Descriptions.Item label="调用凭证">{detailAudit.token_name}</Descriptions.Item>
              <Descriptions.Item label="客户端 IP">{detailAudit.client_ip}</Descriptions.Item>
              <Descriptions.Item label="工作空间">
                {detailAudit.workspace ? (
                  <Tag color="geekblue">{detailAudit.workspace}</Tag>
                ) : (
                  <Typography.Text type="secondary">全局/系统</Typography.Text>
                )}
              </Descriptions.Item>
              <Descriptions.Item label="工具名称" span={2}>
                <ToolNameBadge name={detailAudit.tool_name} />
              </Descriptions.Item>
              <Descriptions.Item label="执行耗时">{detailAudit.duration_ms} ms</Descriptions.Item>
              <Descriptions.Item label="状态" span={2}>
                <Tag
                  color={
                    detailAudit.status === 'ok'
                      ? 'green'
                      : detailAudit.status === 'blocked'
                        ? 'red'
                        : 'orange'
                  }
                >
                  {detailAudit.status}
                </Tag>
              </Descriptions.Item>
            </Descriptions>

            {detailAudit.error_message && (
              <Alert
                type="error"
                showIcon
                message="拦截 / 错误详情"
                description={detailAudit.error_message}
              />
            )}

            <div>
              <div style={{ marginBottom: 6, display: 'flex', justifyContent: 'space-between' }}>
                <Typography.Text strong>调用参数（格式化 JSON）</Typography.Text>
                <Typography.Text copyable={{ text: formatJsonPretty(detailAudit.args_summary) }}>
                  复制
                </Typography.Text>
              </div>
              <pre
                style={{
                  background: '#1e1e1e',
                  color: '#d4d4d4',
                  padding: 12,
                  borderRadius: 6,
                  overflow: 'auto',
                  fontSize: 12,
                  maxHeight: 360,
                }}
              >
                {formatJsonPretty(detailAudit.args_summary)}
              </pre>
            </div>
          </Space>
        )}
      </Drawer>

      {/* 快照 Diff 对比与回滚抽屉 */}
      <Drawer
        title={
          diffData ? (
            <Space size={8} wrap>
              <DiffOutlined />
              <span>{diffData.summary.rel_path}</span>
              <Tag color="green" style={{ margin: 0 }}>
                +{diffData.added}
              </Tag>
              <Tag color="red" style={{ margin: 0 }}>
                -{diffData.removed}
              </Tag>
            </Space>
          ) : (
            '文件变更 Diff 预览'
          )
        }
        open={diffOpen}
        onClose={() => setDiffOpen(false)}
        width={760}
        extra={
          diffData && (
            <Popconfirm
              title={`确认将 ${diffData.summary.rel_path} 回滚到操作前状态？`}
              onConfirm={() => handleRollback(diffData.summary.id)}
            >
              <Button type="primary" danger icon={<RollbackOutlined />}>
                回滚此文件
              </Button>
            </Popconfirm>
          )
        }
      >
        {diffLoading ? (
          <Card loading bordered={false} />
        ) : diffData ? (
          <Space direction="vertical" size="middle" style={{ width: '100%' }}>
            <Descriptions size="small" bordered column={2}>
              <Descriptions.Item label="工作空间">{diffData.summary.workspace}</Descriptions.Item>
              <Descriptions.Item label="操作类型">
                <Tag color={OP_COLOR[diffData.summary.operation]}>{diffData.summary.operation}</Tag>
              </Descriptions.Item>
              <Descriptions.Item label="操作者">{diffData.summary.token_name}</Descriptions.Item>
              <Descriptions.Item label="批次 ID">
                <code>{diffData.summary.batch_id}</code>
              </Descriptions.Item>
              <Descriptions.Item label="时间" span={2}>
                {diffData.summary.timestamp}
              </Descriptions.Item>
            </Descriptions>

            {diffData.is_binary ? (
              <Alert
                type="info"
                showIcon
                message="二进制或大文件暂不支持文本行级 Diff"
                description="该快照超过 256 KB 或包含二进制内容，仍可点击右上角「回滚此文件」完整恢复。"
              />
            ) : (
              <Tabs
                size="small"
                items={[
                  {
                    key: 'diff',
                    label: '行级变更对比（操作前 → 当前磁盘）',
                    children: (
                      <div
                        style={{
                          border: '1px solid #e8e8e8',
                          borderRadius: 6,
                          overflow: 'auto',
                          maxHeight: '60vh',
                          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, Consolas, monospace',
                          fontSize: 12,
                          lineHeight: '20px',
                        }}
                      >
                        {diffData.diff_lines.length === 0 ? (
                          <div style={{ padding: 16, color: '#8c8c8c' }}>当前文件内容与快照一致，无差异。</div>
                        ) : (
                          diffData.diff_lines.map((line, idx) => {
                            const bg =
                              line.kind === 'add'
                                ? '#e6ffec'
                                : line.kind === 'del'
                                  ? '#ffebe9'
                                  : '#ffffff';
                            const color =
                              line.kind === 'add'
                                ? '#116329'
                                : line.kind === 'del'
                                  ? '#82071e'
                                  : '#24292f';
                            const sign = line.kind === 'add' ? '+' : line.kind === 'del' ? '-' : ' ';
                            return (
                              <div
                                key={idx}
                                style={{
                                  display: 'flex',
                                  background: bg,
                                  color,
                                  padding: '0 8px',
                                  whiteSpace: 'pre',
                                }}
                              >
                                <span style={{ width: 38, color: '#8c959f', userSelect: 'none' }}>
                                  {line.old_line ?? ''}
                                </span>
                                <span style={{ width: 38, color: '#8c959f', userSelect: 'none' }}>
                                  {line.new_line ?? ''}
                                </span>
                                <span style={{ width: 16, fontWeight: 700, userSelect: 'none' }}>
                                  {sign}
                                </span>
                                <span>{line.text}</span>
                              </div>
                            );
                          })
                        )}
                      </div>
                    ),
                  },
                  {
                    key: 'orig',
                    label: '操作前原内容',
                    children: (
                      <pre
                        style={{
                          background: '#1e1e1e',
                          color: '#d4d4d4',
                          padding: 12,
                          borderRadius: 6,
                          overflow: 'auto',
                          maxHeight: '60vh',
                          fontSize: 12,
                        }}
                      >
                        {diffData.summary.existed ? diffData.original_text : '（操作前该文件不存在，回滚将删除此新建文件）'}
                      </pre>
                    ),
                  },
                ]}
              />
            )}
          </Space>
        ) : (
          <Empty description="无法加载 Diff 内容" />
        )}
      </Drawer>
    </Card>
  );
};
