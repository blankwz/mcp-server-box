import React, { useEffect, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Col,
  Popconfirm,
  Radio,
  Row,
  Space,
  Statistic,
  Table,
  Tag,
  message,
} from 'antd';
import { ReloadOutlined, StopOutlined } from '@ant-design/icons';
import { ManagedProcess, ServerStatus, apiFetch } from '../api';

interface Props {
  status: ServerStatus | null;
  onRefreshStatus: () => void;
}

export const DashboardPage: React.FC<Props> = ({ status, onRefreshStatus }) => {
  const [procs, setProcs] = useState<ManagedProcess[]>([]);
  const [loading, setLoading] = useState(false);

  const loadProcs = async () => {
    setLoading(true);
    try {
      const data = await apiFetch<ManagedProcess[]>('/api/admin/processes');
      setProcs(data);
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadProcs();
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
      loadProcs();
      onRefreshStatus();
    } catch (e: any) {
      message.error(e.message);
    }
  };

  return (
    <Space direction="vertical" size="large" style={{ width: '100%' }}>
      {status?.kill_switch && (
        <Alert
          type="error"
          showIcon
          message="全局紧急熔断已开启"
          description="所有 MCP 请求当前均被拒绝，后台进程与受控 Shell 已被强制终止。如需恢复请点击右上角解除熔断。"
        />
      )}

      <Row gutter={16}>
        <Col span={6}>
          <Card>
            <Statistic
              title="服务监听地址"
              value={status?.bind || '-'}
              valueStyle={{ fontSize: 18 }}
            />
          </Card>
        </Col>
        <Col span={6}>
          <Card>
            <Statistic title="运行时长 (秒)" value={status?.uptime_secs ?? 0} />
          </Card>
        </Col>
        <Col span={6}>
          <Card>
            <Statistic title="工作空间 / 有效 Token" value={`${status?.workspace_count ?? 0} / ${status?.active_token_count ?? 0}`} />
          </Card>
        </Col>
        <Col span={6}>
          <Card>
            <Statistic title="运行中后台进程" value={status?.running_processes ?? 0} />
          </Card>
        </Col>
      </Row>

      <Card title="全局运行模式控制">
        <Space size="large" align="center">
          <Radio.Group
            optionType="button"
            buttonStyle="solid"
            value={status?.mode || 'readonly'}
            onChange={(e) => handleModeChange(e.target.value)}
          >
            <Radio.Button value="readonly">只读排查模式（拦截写入与命令）</Radio.Button>
            <Radio.Button value="readwrite">开发写入模式（按工具开关放行）</Radio.Button>
          </Radio.Group>
          <Tag color={status?.mode === 'readwrite' ? 'orange' : 'green'}>
            当前：{status?.mode === 'readwrite' ? 'READWRITE' : 'READONLY'}
          </Tag>
        </Space>
      </Card>

      <Card
        title="托管后台进程池"
        extra={
          <Button icon={<ReloadOutlined />} onClick={() => { loadProcs(); onRefreshStatus(); }}>
            刷新
          </Button>
        }
      >
        <Table
          rowKey="id"
          loading={loading}
          dataSource={procs}
          pagination={false}
          columns={[
            { title: '进程 ID', dataIndex: 'id', width: 140 },
            { title: '工作空间', dataIndex: 'workspace', width: 120 },
            { title: '命令', dataIndex: 'command' },
            { title: 'PID', dataIndex: 'pid', width: 90 },
            {
              title: '状态',
              dataIndex: 'status',
              width: 100,
              render: (s: string) => (
                <Tag color={s === 'running' ? 'processing' : s === 'killed' ? 'error' : 'default'}>
                  {s}
                </Tag>
              ),
            },
            { title: '启动时间', dataIndex: 'started_at', width: 200 },
            {
              title: '操作',
              width: 110,
              render: (_, rec) =>
                rec.status === 'running' ? (
                  <Popconfirm title="确认终止该进程？" onConfirm={() => handleStopProc(rec.id)}>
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
