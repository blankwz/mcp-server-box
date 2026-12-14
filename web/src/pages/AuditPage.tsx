import React, { useEffect, useRef, useState } from 'react';
import {
  Badge,
  Button,
  Card,
  Input,
  Popconfirm,
  Select,
  Space,
  Table,
  Tabs,
  Tag,
  message,
} from 'antd';
import { ReloadOutlined, RollbackOutlined } from '@ant-design/icons';
import { AuditRecord, SnapshotItem, apiFetch, getAdminToken } from '../api';

export const AuditPage: React.FC = () => {
  const [audits, setAudits] = useState<AuditRecord[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [wsConnected, setWsConnected] = useState(false);
  const [keyword, setKeyword] = useState('');
  const [statusFilter, setStatusFilter] = useState<string>('');
  const wsRef = useRef<WebSocket | null>(null);

  const loadAudits = async () => {
    try {
      const qs = new URLSearchParams();
      if (keyword) qs.set('keyword', keyword);
      if (statusFilter) qs.set('status', statusFilter);
      qs.set('limit', '100');
      setAudits(await apiFetch<AuditRecord[]>(`/api/admin/audits?${qs.toString()}`));
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const loadSnapshots = async () => {
    try {
      setSnapshots(await apiFetch<SnapshotItem[]>('/api/admin/snapshots'));
    } catch (e: any) {
      message.error(e.message);
    }
  };

  useEffect(() => {
    loadAudits();
    loadSnapshots();

    const token = getAdminToken();
    const host = window.location.host;
    // Skip WebSocket connection in sandboxed / srcdoc preview environments without a real host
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
          setAudits((prev) => [rec, ...prev].slice(0, 200));
        } catch {
          // ignore malformed frame
        }
      };
      return () => {
        ws.close();
      };
    } catch {
      setWsConnected(false);
    }
  }, []);

  const handleRollback = async (id: number) => {
    try {
      const res = await apiFetch<{ path: string }>(`/api/admin/snapshots/${id}/rollback`, {
        method: 'POST',
      });
      message.success(`已成功回滚文件：${res.path}`);
      loadSnapshots();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  return (
    <Card>
      <Tabs
        items={[
          {
            key: 'audits',
            label: (
              <Space>
                <span>实时审计日志</span>
                <Badge
                  status={wsConnected ? 'success' : 'processing'}
                  text={wsConnected ? 'WS 实时流' : '轮询/预览模式'}
                />
              </Space>
            ),
            children: (
              <Space direction="vertical" style={{ width: '100%' }}>
                <Space>
                  <Input
                    placeholder="搜索工具名 / Token / 参数"
                    value={keyword}
                    onChange={(e) => setKeyword(e.target.value)}
                    onPressEnter={loadAudits}
                    style={{ width: 260 }}
                  />
                  <Select
                    value={statusFilter}
                    onChange={setStatusFilter}
                    style={{ width: 130 }}
                    options={[
                      { value: '', label: '全部状态' },
                      { value: 'ok', label: 'ok' },
                      { value: 'blocked', label: 'blocked' },
                      { value: 'error', label: 'error' },
                    ]}
                  />
                  <Button type="primary" icon={<ReloadOutlined />} onClick={loadAudits}>
                    检索
                  </Button>
                </Space>
                <Table
                  rowKey="id"
                  size="small"
                  dataSource={audits}
                  pagination={{ pageSize: 20 }}
                  columns={[
                    { title: '时间', dataIndex: 'timestamp', width: 195 },
                    { title: 'Token', dataIndex: 'token_name', width: 130 },
                    { title: '工具', dataIndex: 'tool_name', width: 145, render: (v: string) => <code>{v}</code> },
                    { title: '参数摘要', dataIndex: 'args_summary', ellipsis: true },
                    { title: '耗时(ms)', dataIndex: 'duration_ms', width: 90 },
                    {
                      title: '状态',
                      dataIndex: 'status',
                      width: 90,
                      render: (s: string) => (
                        <Tag color={s === 'ok' ? 'green' : s === 'blocked' ? 'red' : 'orange'}>{s}</Tag>
                      ),
                    },
                  ]}
                />
              </Space>
            ),
          },
          {
            key: 'snapshots',
            label: '文件快照与一键回滚',
            children: (
              <Space direction="vertical" style={{ width: '100%' }}>
                <Button icon={<ReloadOutlined />} onClick={loadSnapshots}>
                  刷新快照
                </Button>
                <Table
                  rowKey="id"
                  size="small"
                  dataSource={snapshots}
                  pagination={{ pageSize: 20 }}
                  columns={[
                    { title: 'ID', dataIndex: 'id', width: 70 },
                    { title: '时间', dataIndex: 'timestamp', width: 195 },
                    { title: '工作空间', dataIndex: 'workspace', width: 110 },
                    { title: '文件路径', dataIndex: 'rel_path' },
                    { title: '操作', dataIndex: 'operation', width: 90, render: (v: string) => <Tag>{v}</Tag> },
                    { title: '原大小(B)', dataIndex: 'size_bytes', width: 95 },
                    {
                      title: '状态',
                      dataIndex: 'rolled_back',
                      width: 100,
                      render: (rb: boolean) => <Tag color={rb ? 'blue' : 'default'}>{rb ? '已回滚' : '可回滚'}</Tag>,
                    },
                    {
                      title: '操作',
                      width: 110,
                      render: (_, rec) => (
                        <Popconfirm
                          title={`确认将 ${rec.rel_path} 回滚到操作前状态？`}
                          onConfirm={() => handleRollback(rec.id)}
                        >
                          <Button size="small" icon={<RollbackOutlined />}>
                            一键回滚
                          </Button>
                        </Popconfirm>
                      ),
                    },
                  ]}
                />
              </Space>
            ),
          },
        ]}
      />
    </Card>
  );
};
