import React, { useEffect, useState } from 'react';
import {
  Alert,
  Badge,
  Button,
  Card,
  Col,
  List,
  Popconfirm,
  Radio,
  Row,
  Space,
  Statistic,
  Table,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  ApiOutlined,
  AuditOutlined,
  CheckCircleOutlined,
  FolderOutlined,
  HistoryOutlined,
  KeyOutlined,
  ReloadOutlined,
  SafetyCertificateOutlined,
  StopOutlined,
  ToolOutlined,
  WarningOutlined,
} from '@ant-design/icons';
import { AuditRecord, ManagedProcess, ServerStatus, SnapshotItem, apiFetch } from '../api';
import { OverviewGuideCard } from '../components/OverviewGuideCard';
import { ToolNameBadge } from '../components/ToolNameBadge';

interface Props {
  status: ServerStatus | null;
  onRefreshStatus: () => void;
  onNavigate?: (page: string) => void;
}

function formatUptime(secs: number): string {
  if (!secs || secs < 0) return '刚刚启动';
  const d = Math.floor(secs / 86400);
  const h = Math.floor((secs % 86400) / 3600);
  const m = Math.floor((secs % 3600) / 60);
  if (d > 0) return `${d}天 ${h}小时`;
  if (h > 0) return `${h}小时 ${m}分`;
  if (m > 0) return `${m}分 ${secs % 60}秒`;
  return `${secs}秒`;
}

function formatTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export const DashboardPage: React.FC<Props> = ({ status, onRefreshStatus, onNavigate }) => {
  const [procs, setProcs] = useState<ManagedProcess[]>([]);
  const [recentAudits, setRecentAudits] = useState<AuditRecord[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotItem[]>([]);
  const [loading, setLoading] = useState(false);

  const origin =
    window.location.origin && window.location.origin !== 'null'
      ? window.location.origin
      : 'http://127.0.0.1:8787';
  const mcpUrl = `${origin}/mcp`;

  const loadAll = async () => {
    setLoading(true);
    try {
      const [pData, aData, sData] = await Promise.all([
        apiFetch<ManagedProcess[]>('/api/admin/processes'),
        apiFetch<AuditRecord[]>('/api/admin/audits?limit=50'),
        apiFetch<SnapshotItem[]>('/api/admin/snapshots?limit=50'),
      ]);
      setProcs(pData);
      setRecentAudits(aData);
      setSnapshots(sData);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadAll();
  }, []);

  const handleModeChange = async (mode: 'readonly' | 'readwrite') => {
    try {
      await apiFetch('/api/admin/mode', {
        method: 'PUT',
        body: JSON.stringify({ mode }),
      });
      message.success(`已切换至 ${mode === 'readonly' ? '只读排查模式' : '开发写入模式'}`);
      onRefreshStatus();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const handleStopProc = async (id: string) => {
    try {
      await apiFetch(`/api/admin/processes/${id}/stop`, { method: 'POST' });
      message.success(`已终止进程 ${id}`);
      loadAll();
      onRefreshStatus();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  const totalCalls = recentAudits.length;
  const blockedCalls = recentAudits.filter((a) => a.status === 'blocked').length;
  const okCalls = recentAudits.filter((a) => a.status === 'ok').length;
  const successRate = totalCalls > 0 ? Math.round((okCalls / totalCalls) * 100) : 100;
  const avgMs =
    totalCalls > 0
      ? Math.round(recentAudits.reduce((acc, cur) => acc + (cur.duration_ms || 0), 0) / totalCalls)
      : 0;
  const pendingSnapshots = snapshots.filter((s) => !s.rolled_back).length;

  return (
    <Space direction="vertical" size="middle" style={{ width: '100%' }}>
      {status?.kill_switch && (
        <Alert
          type="error"
          showIcon
          message="全局紧急熔断已开启"
          description="所有 MCP 请求当前均被拒绝，后台进程与受控 Shell 已被强制终止。如需恢复请点击右上角解除熔断。"
        />
      )}

      {/* 顶部运行概览条 */}
      <Card size="small" bodyStyle={{ padding: '12px 16px' }}>
        <div
          style={{
            display: 'flex',
            flexWrap: 'wrap',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 12,
          }}
        >
          <Space size={12} wrap>
            <Badge
              status={status?.kill_switch ? 'error' : 'processing'}
              text={
                <Typography.Text strong>
                  {status?.kill_switch ? '已熔断拦截' : '服务运行中'}
                </Typography.Text>
              }
            />
            <Typography.Text type="secondary">
              监听 <code>{status?.bind || '-'}</code> · 已运行 {formatUptime(status?.uptime_secs ?? 0)}
            </Typography.Text>
            <Space size={4}>
              <ApiOutlined style={{ color: '#1677ff' }} />
              <Typography.Text code copyable={{ text: mcpUrl }}>
                {mcpUrl}
              </Typography.Text>
            </Space>
          </Space>
          <Button
            size="small"
            icon={<ReloadOutlined />}
            loading={loading}
            onClick={() => {
              loadAll();
              onRefreshStatus();
            }}
          >
            刷新态势
          </Button>
        </div>
      </Card>

      {/* 核心指标卡 */}
      <Row gutter={[16, 16]}>
        <Col xs={24} sm={12} lg={6}>
          <Card size="small" hoverable onClick={() => onNavigate?.('audit')}>
            <Statistic
              title="近期 MCP 调用"
              value={totalCalls}
              suffix={
                <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                  次 · 平均 {avgMs}ms
                </Typography.Text>
              }
            />
            <div style={{ marginTop: 6, fontSize: 12 }}>
              <Space size={8}>
                <Tag color="green" style={{ margin: 0 }}>
                  成功率 {successRate}%
                </Tag>
                {blockedCalls > 0 && (
                  <Tag color="red" style={{ margin: 0 }}>
                    拦截 {blockedCalls}
                  </Tag>
                )}
              </Space>
            </div>
          </Card>
        </Col>
        <Col xs={24} sm={12} lg={6}>
          <Card size="small" hoverable onClick={() => onNavigate?.('audit')}>
            <Statistic
              title="可回滚文件快照"
              value={pendingSnapshots}
              prefix={<HistoryOutlined style={{ color: '#1677ff' }} />}
              suffix={
                <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                  / 共 {snapshots.length} 条
                </Typography.Text>
              }
            />
            <div style={{ marginTop: 6, fontSize: 12, color: '#8c8c8c' }}>
              每次写入/补丁/删除均自动留档
            </div>
          </Card>
        </Col>
        <Col xs={24} sm={12} lg={6}>
          <Card size="small" hoverable onClick={() => onNavigate?.('workspaces')}>
            <Statistic
              title="工作空间 / 有效凭证"
              value={`${status?.workspace_count ?? 0} / ${status?.active_token_count ?? 0}`}
            />
            <div style={{ marginTop: 6, fontSize: 12, color: '#8c8c8c' }}>
              点击管理目录白名单与 Token
            </div>
          </Card>
        </Col>
        <Col xs={24} sm={12} lg={6}>
          <Card size="small">
            <Statistic
              title="托管运行中进程"
              value={status?.running_processes ?? 0}
              valueStyle={{ color: (status?.running_processes ?? 0) > 0 ? '#1677ff' : undefined }}
            />
            <div style={{ marginTop: 6, fontSize: 12, color: '#8c8c8c' }}>
              支持进程树级一键强杀回收
            </div>
          </Card>
        </Col>
      </Row>

      {/* 一图看懂：泳道流程图 + 优缺点速览 */}
      <OverviewGuideCard onNavigate={onNavigate} />

      {/* 双栏：左侧安全态势与快捷入口 + 右侧最近活动流 */}
      <Row gutter={[16, 16]}>
        <Col xs={24} lg={11}>
          <Card
            title={
              <Space>
                <SafetyCertificateOutlined />
                <span>全局安全模式与快捷操作</span>
              </Space>
            }
            size="small"
            style={{ height: '100%' }}
          >
            <Space direction="vertical" size="middle" style={{ width: '100%' }}>
              <div>
                <div style={{ marginBottom: 8, fontSize: 13, color: '#595959' }}>
                  全局运行护栏（优先级高于所有 Token 策略）：
                </div>
                <Radio.Group
                  optionType="button"
                  buttonStyle="solid"
                  value={status?.mode || 'readonly'}
                  onChange={(e) => handleModeChange(e.target.value)}
                >
                  <Radio.Button value="readonly">只读排查模式</Radio.Button>
                  <Radio.Button value="readwrite">开发写入模式</Radio.Button>
                </Radio.Group>
                <div style={{ marginTop: 8, fontSize: 12, color: '#8c8c8c' }}>
                  {status?.mode === 'readwrite' ? (
                    <Space size={4}>
                      <WarningOutlined style={{ color: '#fa8c16' }} />
                      <span>当前允许已授权的 RW 工作空间写入与白名单命令执行（写入自动快照）。</span>
                    </Space>
                  ) : (
                    <Space size={4}>
                      <CheckCircleOutlined style={{ color: '#52c41a' }} />
                      <span>当前拦截一切文件修改与 Shell 执行，仅允许只读排查工具。</span>
                    </Space>
                  )}
                </div>
              </div>

              <div style={{ borderTop: '1px solid #f0f0f0', paddingTop: 12 }}>
                <div style={{ marginBottom: 8, fontSize: 13, color: '#595959' }}>快捷操作入口：</div>
                <Space wrap>
                  <Button
                    size="small"
                    icon={<FolderOutlined />}
                    onClick={() => onNavigate?.('workspaces')}
                  >
                    选择工作空间目录
                  </Button>
                  <Button
                    size="small"
                    icon={<KeyOutlined />}
                    onClick={() => onNavigate?.('tokens')}
                  >
                    复制凭证 / 接入 Gemini
                  </Button>
                  <Button
                    size="small"
                    icon={<ToolOutlined />}
                    onClick={() => onNavigate?.('tools')}
                  >
                    调整策略档位
                  </Button>
                  <Button
                    size="small"
                    icon={<AuditOutlined />}
                    onClick={() => onNavigate?.('audit')}
                  >
                    查看 Diff 与回滚
                  </Button>
                </Space>
              </div>
            </Space>
          </Card>
        </Col>

        <Col xs={24} lg={13}>
          <Card
            title="最近 MCP 活动流"
            size="small"
            style={{ height: '100%' }}
            extra={
              <Button type="link" size="small" onClick={() => onNavigate?.('audit')}>
                查看全部审计 →
              </Button>
            }
          >
            <List
              size="small"
              loading={loading}
              dataSource={recentAudits.slice(0, 5)}
              locale={{ emptyText: '暂无 MCP 调用记录' }}
              renderItem={(item) => (
                <List.Item
                  style={{ padding: '6px 0' }}
                  extra={
                    <Space size={6}>
                      <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                        {item.duration_ms}ms
                      </Typography.Text>
                      <Tag
                        color={item.status === 'ok' ? 'green' : item.status === 'blocked' ? 'red' : 'orange'}
                        style={{ margin: 0 }}
                      >
                        {item.status}
                      </Tag>
                    </Space>
                  }
                >
                  <Space size={8} wrap>
                    <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                      {formatTime(item.timestamp)}
                    </Typography.Text>
                    <Tag style={{ margin: 0 }}>{item.token_name}</Tag>
                    {item.workspace && (
                      <Tag color="geekblue" style={{ margin: 0 }}>
                        {item.workspace}
                      </Tag>
                    )}
                    <ToolNameBadge name={item.tool_name} compact />
                  </Space>
                </List.Item>
              )}
            />
          </Card>
        </Col>
      </Row>

      {/* 托管后台进程池 */}
      <Card
        title="托管后台进程池"
        size="small"
        extra={
          <Typography.Text type="secondary" style={{ fontSize: 12 }}>
            共 {procs.length} 条记录
          </Typography.Text>
        }
      >
        <Table
          rowKey="id"
          size="small"
          loading={loading}
          dataSource={procs}
          pagination={false}
          scroll={{ x: 'max-content' }}
          locale={{ emptyText: '当前没有由 MCP 启动的后台进程' }}
          columns={[
            {
              title: '进程 ID',
              dataIndex: 'id',
              width: 130,
              render: (v: string) => <Typography.Text code>{v}</Typography.Text>,
            },
            { title: '工作空间', dataIndex: 'workspace', width: 120 },
            {
              title: '启动命令',
              dataIndex: 'command',
              render: (v: string) => <Typography.Text code style={{ fontSize: 12 }}>{v}</Typography.Text>,
            },
            { title: 'PID', dataIndex: 'pid', width: 85 },
            {
              title: '状态',
              dataIndex: 'status',
              width: 95,
              render: (s: string) => (
                <Tag color={s === 'running' ? 'processing' : s === 'killed' ? 'error' : 'default'}>
                  {s}
                </Tag>
              ),
            },
            {
              title: '启动时间',
              dataIndex: 'started_at',
              width: 150,
              render: (v: string) => formatTime(v),
            },
            {
              title: '操作',
              width: 95,
              align: 'right',
              render: (_, rec) =>
                rec.status === 'running' ? (
                  <Popconfirm title="确认强制终止该进程树？" onConfirm={() => handleStopProc(rec.id)}>
                    <Button danger size="small" icon={<StopOutlined />}>
                      终止
                    </Button>
                  </Popconfirm>
                ) : (
                  '-'
                ),
            },
          ]}
        />
      </Card>
    </Space>
  );
};
