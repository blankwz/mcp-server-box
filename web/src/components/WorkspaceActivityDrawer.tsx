import React, { useEffect, useState } from 'react';
import {
  Badge,
  Button,
  Descriptions,
  Drawer,
  Input,
  Modal,
  Popconfirm,
  Radio,
  Space,
  Table,
  Tabs,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  AuditOutlined,
  CopyOutlined,
  DeleteOutlined,
  DiffOutlined,
  HistoryOutlined,
  ReloadOutlined,
  RollbackOutlined,
} from '@ant-design/icons';
import {
  AuditRecord,
  SnapshotDiffResponse,
  SnapshotItem,
  WorkspaceItem,
  apiFetch,
} from '../api';
import { ToolNameBadge } from './ToolNameBadge';
import { DiffViewer } from './DiffViewer';

interface Props {
  workspace: WorkspaceItem | null;
  initialTab?: 'snapshots' | 'audits';
  onClose: () => void;
  onChanged?: () => void;
}

function formatTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export const WorkspaceActivityDrawer: React.FC<Props> = ({
  workspace,
  initialTab = 'snapshots',
  onClose,
  onChanged,
}) => {
  const [activeTab, setActiveTab] = useState<string>(initialTab);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [audits, setAudits] = useState<AuditRecord[]>([]);
  const [loading, setLoading] = useState(false);
  const [auditKw, setAuditKw] = useState('');

  const [diffModal, setDiffModal] = useState<{ snap: SnapshotItem; data: SnapshotDiffResponse } | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);

  const loadData = async (wsName: string) => {
    setLoading(true);
    try {
      const [sList, aList] = await Promise.all([
        apiFetch<SnapshotItem[]>(
          `/api/admin/snapshots?workspace=${encodeURIComponent(wsName)}&limit=200`
        ),
        apiFetch<AuditRecord[]>(
          `/api/admin/audits?workspace=${encodeURIComponent(wsName)}&limit=200`
        ),
      ]);
      setSnapshots(sList);
      setAudits(aList);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (workspace) {
      setActiveTab(initialTab);
      setAuditKw('');
      loadData(workspace.name);
    }
  }, [workspace?.name, initialTab]);

  const handlePreviewDiff = async (snap: SnapshotItem) => {
    setDiffLoading(true);
    try {
      const data = await apiFetch<SnapshotDiffResponse>(`/api/admin/snapshots/${snap.id}/diff`);
      setDiffModal({ snap, data });
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setDiffLoading(false);
    }
  };

  const handleRollback = async (snap: SnapshotItem) => {
    try {
      await apiFetch(`/api/admin/snapshots/${snap.id}/rollback`, { method: 'POST' });
      message.success(`已将 ${snap.rel_path} 回滚至修改前状态`);
      if (workspace) {
        loadData(workspace.name);
      }
      onChanged?.();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handlePurgeWorkspaceAudits = () => {
    if (!workspace) return;
    let pw = '';
    let scope: 'all' | 'older_than_days' = 'all';
    Modal.confirm({
      title: `清除工作空间「${workspace.name}」的审计日志`,
      okText: '验证密码并清除',
      okButtonProps: { danger: true },
      cancelText: '取消',
      content: (
        <Space direction="vertical" style={{ width: '100%', marginTop: 12 }}>
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            仅清除归属「{workspace.name}」的日志，不会影响其他工作空间。
          </Typography.Text>
          <Radio.Group
            defaultValue="all"
            onChange={(e) => {
              scope = e.target.value;
            }}
          >
            <Radio value="all">清空该空间全部日志</Radio>
            <Radio value="older_than_days">仅清理 7 天前</Radio>
          </Radio.Group>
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
          const res = await apiFetch<{ deleted_audits: number }>('/api/admin/audits/purge', {
            method: 'POST',
            body: JSON.stringify({
              password: pw,
              scope,
              days: 7,
              workspace: workspace.name,
              include_snapshots: false,
            }),
          });
          message.success(`已清除 ${res.deleted_audits} 条日志`);
          loadData(workspace.name);
          onChanged?.();
        } catch (e: any) {
          message.error(e.message);
          return Promise.reject();
        }
      },
    });
  };

  const copyAiPrompt = () => {
    if (!workspace) return;
    const aliasText =
      workspace.aliases && workspace.aliases.length > 0
        ? `（别名：${workspace.aliases.join(' / ')}）`
        : '';
    const prompt = `请在工作空间「${workspace.name}」${aliasText}中帮我处理以下任务：`;
    navigator.clipboard?.writeText(prompt);
    message.success('已复制 AI 工作空间指代提示语，可直接粘贴给 Gemini / Claude');
  };

  const pendingSnapshots = snapshots.filter((s) => !s.rolled_back).length;
  const filteredAudits = audits.filter((a) => {
    if (!auditKw.trim()) return true;
    const kw = auditKw.trim().toLowerCase();
    return `${a.tool_name} ${a.token_name} ${a.args_summary} ${a.client_ip} ${a.error_message || ''}`
      .toLowerCase()
      .includes(kw);
  });

  return (
    <>
      <Drawer
        title={
          workspace ? (
            <Space size={8} wrap>
              <span>工作空间档案：{workspace.name}</span>
              <Tag color={workspace.permission === 'RW' ? 'orange' : 'blue'}>
                {workspace.permission === 'RW' ? 'RW 读写' : 'RO 只读'}
              </Tag>
            </Space>
          ) : (
            '工作空间详情'
          )
        }
        open={!!workspace}
        onClose={onClose}
        width={900}
        extra={
          workspace && (
            <Space>
              <Button size="small" icon={<CopyOutlined />} onClick={copyAiPrompt}>
                复制 AI 指代指令
              </Button>
              <Button
                size="small"
                icon={<ReloadOutlined />}
                loading={loading}
                onClick={() => loadData(workspace.name)}
              >
                刷新
              </Button>
            </Space>
          )
        }
      >
        {workspace && (
          <Space direction="vertical" size="middle" style={{ width: '100%' }}>
            <Descriptions size="small" bordered column={2}>
              <Descriptions.Item label="目录路径" span={2}>
                <Typography.Text code copyable>
                  {workspace.path}
                </Typography.Text>
              </Descriptions.Item>
              <Descriptions.Item label="AI 代称 / 别名">
                {workspace.aliases && workspace.aliases.length > 0 ? (
                  <Space size={4} wrap>
                    {workspace.aliases.map((a) => (
                      <Tag key={a} color="geekblue" style={{ margin: 0 }}>
                        {a}
                      </Tag>
                    ))}
                  </Space>
                ) : (
                  <Typography.Text type="secondary">未设置</Typography.Text>
                )}
              </Descriptions.Item>
              <Descriptions.Item label="项目说明">
                {workspace.description || <Typography.Text type="secondary">未填写</Typography.Text>}
              </Descriptions.Item>
            </Descriptions>

            <Tabs
              activeKey={activeTab}
              onChange={setActiveTab}
              items={[
                {
                  key: 'snapshots',
                  label: (
                    <Space size={6}>
                      <HistoryOutlined />
                      <span>文件快照与回滚</span>
                      <Badge
                        count={pendingSnapshots}
                        showZero
                        style={{ backgroundColor: pendingSnapshots > 0 ? '#1677ff' : '#bfbfbf' }}
                      />
                    </Space>
                  ),
                  children: (
                    <Table
                      rowKey="id"
                      size="small"
                      loading={loading}
                      dataSource={snapshots}
                      pagination={{ pageSize: 10 }}
                      locale={{ emptyText: '该工作空间暂无文件修改快照' }}
                      columns={[
                        {
                          title: '时间',
                          dataIndex: 'timestamp',
                          width: 130,
                          render: (v: string) => (
                            <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                              {formatTime(v)}
                            </Typography.Text>
                          ),
                        },
                        {
                          title: '文件路径',
                          dataIndex: 'rel_path',
                          render: (v: string) => <Typography.Text code>{v}</Typography.Text>,
                        },
                        {
                          title: '操作',
                          dataIndex: 'operation',
                          width: 90,
                          render: (op: string) => (
                            <Tag color={op === 'delete' ? 'red' : op === 'patch' ? 'blue' : 'orange'}>
                              {op}
                            </Tag>
                          ),
                        },
                        {
                          title: '状态',
                          dataIndex: 'rolled_back',
                          width: 90,
                          render: (rb: boolean) =>
                            rb ? <Tag color="default">已回滚</Tag> : <Tag color="green">可回滚</Tag>,
                        },
                        {
                          title: '操作',
                          width: 170,
                          align: 'right',
                          render: (_, rec) => (
                            <Space size={4}>
                              <Button
                                size="small"
                                icon={<DiffOutlined />}
                                loading={diffLoading}
                                onClick={() => handlePreviewDiff(rec)}
                              >
                                Diff
                              </Button>
                              <Popconfirm
                                title={`确认将 ${rec.rel_path} 回滚至该快照？`}
                                onConfirm={() => handleRollback(rec)}
                                disabled={rec.rolled_back}
                              >
                                <Button
                                  size="small"
                                  type="primary"
                                  ghost
                                  icon={<RollbackOutlined />}
                                  disabled={rec.rolled_back}
                                >
                                  回滚
                                </Button>
                              </Popconfirm>
                            </Space>
                          ),
                        },
                      ]}
                    />
                  ),
                },
                {
                  key: 'audits',
                  label: (
                    <Space size={6}>
                      <AuditOutlined />
                      <span>工作空间日志</span>
                      <Badge
                        count={audits.length}
                        showZero
                        style={{ backgroundColor: '#52c41a' }}
                      />
                    </Space>
                  ),
                  children: (
                    <Space direction="vertical" size="small" style={{ width: '100%' }}>
                      <div style={{ display: 'flex', justifyContent: 'space-between', gap: 8 }}>
                        <Input.Search
                          allowClear
                          placeholder="搜索工具名 / 参数 / IP / 错误信息"
                          value={auditKw}
                          onChange={(e) => setAuditKw(e.target.value)}
                          style={{ maxWidth: 320 }}
                          size="small"
                        />
                        <Button
                          size="small"
                          danger
                          icon={<DeleteOutlined />}
                          onClick={handlePurgeWorkspaceAudits}
                        >
                          清除本空间日志
                        </Button>
                      </div>
                      <Table
                        rowKey="id"
                        size="small"
                        loading={loading}
                        dataSource={filteredAudits}
                        pagination={{ pageSize: 12 }}
                        locale={{ emptyText: '该工作空间暂无调用日志' }}
                        columns={[
                          {
                            title: '时间',
                            dataIndex: 'timestamp',
                            width: 125,
                            render: (v: string) => (
                              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                                {formatTime(v)}
                              </Typography.Text>
                            ),
                          },
                          {
                            title: '工具名称',
                            dataIndex: 'tool_name',
                            width: 210,
                            render: (v: string) => <ToolNameBadge name={v} />,
                          },
                          {
                            title: '凭证 / 源 IP',
                            width: 150,
                            render: (_, rec) => (
                              <Space direction="vertical" size={0}>
                                <Typography.Text style={{ fontSize: 12 }}>
                                  {rec.token_name}
                                </Typography.Text>
                                <Typography.Text type="secondary" style={{ fontSize: 11 }}>
                                  {rec.client_ip}
                                </Typography.Text>
                              </Space>
                            ),
                          },
                          {
                            title: '参数摘要',
                            dataIndex: 'args_summary',
                            ellipsis: true,
                            render: (v: string) => (
                              <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                                {v}
                              </Typography.Text>
                            ),
                          },
                          {
                            title: '状态',
                            dataIndex: 'status',
                            width: 85,
                            render: (st: string) => (
                              <Tag color={st === 'ok' ? 'green' : st === 'blocked' ? 'red' : 'orange'}>
                                {st}
                              </Tag>
                            ),
                          },
                        ]}
                      />
                    </Space>
                  ),
                },
              ]}
            />
          </Space>
        )}
      </Drawer>

      <Modal
        title={
          diffModal
            ? `快照 Diff 对比：${diffModal.snap.rel_path}（快照 #${diffModal.snap.id}）`
            : '快照 Diff'
        }
        open={!!diffModal}
        onCancel={() => setDiffModal(null)}
        width={780}
        footer={
          diffModal && (
            <Space>
              <Button onClick={() => setDiffModal(null)}>关闭</Button>
              {!diffModal.snap.rolled_back && (
                <Popconfirm
                  title={`确认将 ${diffModal.snap.rel_path} 回滚至该快照？`}
                  onConfirm={async () => {
                    const snap = diffModal.snap;
                    setDiffModal(null);
                    await handleRollback(snap);
                  }}
                >
                  <Button type="primary" icon={<RollbackOutlined />}>
                    一键回滚到此快照
                  </Button>
                </Popconfirm>
              )}
            </Space>
          )
        }
      >
        {diffModal && <DiffViewer data={diffModal.data} />}
      </Modal>
    </>
  );
};
