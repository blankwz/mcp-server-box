import { useCallback, useEffect, useState } from 'react';
import { Button, Input, Popconfirm, Space, Tag, message } from 'antd';
import {
  CheckOutlined,
  CopyOutlined,
  DesktopOutlined,
  PoweroffOutlined,
  ReloadOutlined,
  ThunderboltOutlined,
} from '@ant-design/icons';
import { apiFetch } from '../api';
import { Section, StatusChip, StatusDot } from './ui';

interface ConnectedNodeItem {
  node_name: string;
  os: string;
  arch: string;
  version: string;
  connected_at: string;
  last_seen_at: string;
  last_rtt_ms?: number | null;
  online: boolean;
}

interface PendingDeviceItem {
  user_code: string;
  device_name: string;
  created_at: string;
  expires_at: string;
}

export interface NodesCardProps {
  hubBaseUrl: string;
}

export function NodesCard({ hubBaseUrl }: NodesCardProps) {
  const [nodes, setNodes] = useState<ConnectedNodeItem[]>([]);
  const [pending, setPending] = useState<PendingDeviceItem[]>([]);
  const [userCodeInput, setUserCodeInput] = useState('');
  const [approving, setApproving] = useState(false);
  const [pinging, setPinging] = useState<string | null>(null);
  const [stopping, setStopping] = useState<string | null>(null);

  const cleanHub = hubBaseUrl.replace(/\/(mcp|sse)(\/g\/[^/]+)?$/i, '').replace(/\/$/, '');
  const agentCmd = `mcp-server-box agent --hub ${cleanHub} --name office-pc`;

  const load = useCallback(async () => {
    try {
      const res = await apiFetch<{
        nodes: ConnectedNodeItem[];
        pending_devices: PendingDeviceItem[];
      }>('/api/admin/nodes');
      setNodes(res.nodes || []);
      setPending(res.pending_devices || []);
    } catch {
      // ignore transient errors
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const handleApprove = async (code: string, approve: boolean) => {
    const trimmed = code.trim().toUpperCase();
    if (!trimmed) {
      message.warning('请输入终端显示的 8 位配对码');
      return;
    }
    setApproving(true);
    try {
      const res = await apiFetch<{ ok: boolean; device_name: string; approved: boolean }>(
        '/api/admin/oauth/device/approve',
        {
          method: 'POST',
          body: JSON.stringify({ user_code: trimmed, approve }),
        }
      );
      message.success(
        res.approved
          ? `已批准设备 ${res.device_name} 接入`
          : `已拒绝设备 ${res.device_name} 的配对请求`
      );
      setUserCodeInput('');
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '操作失败');
    } finally {
      setApproving(false);
    }
  };

  const handlePing = async (nodeName: string) => {
    setPinging(nodeName);
    try {
      const res = await apiFetch<{ ok: boolean; rtt_ms: number }>(
        `/api/admin/nodes/${encodeURIComponent(nodeName)}/ping`,
        { method: 'POST' }
      );
      message.success(`${nodeName} 在线，延迟 ${res.rtt_ms}ms`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : 'Ping 失败');
    } finally {
      setPinging(null);
    }
  };

  const handleShutdown = async (nodeName: string) => {
    setStopping(nodeName);
    try {
      await apiFetch(`/api/admin/nodes/${encodeURIComponent(nodeName)}/shutdown`, {
        method: 'POST',
      });
      message.success(`已向节点 ${nodeName} 发送优雅下线指令`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '下线失败');
    } finally {
      setStopping(null);
    }
  };

  return (
    <Section
      title="多机远程节点 (出站 WebSocket 纳管)"
      description="在其他电脑运行 agent 子命令即可通过出站 WSS 接入本机 Hub，无需开入站端口或 SSH；AI 可通过 device_list / target_device 跨机调度。"
      actions={
        <Button size="small" icon={<ReloadOutlined />} onClick={() => void load()}>
          刷新节点
        </Button>
      }
    >
      <div className="mb-surface mb-stack-12">
        <div className="mb-subtle-box mb-row-between">
          <div className="mb-stack-4">
            <span className="mb-text-xs mb-muted">在目标电脑运行以下命令发起设备配对（OAuth Device Flow）：</span>
            <code className="mb-mono mb-text-xs">{agentCmd}</code>
          </div>
          <Button
            size="small"
            icon={<CopyOutlined />}
            onClick={() => {
              void navigator.clipboard?.writeText(agentCmd);
              message.success('已复制节点接入命令');
            }}
          >
            复制命令
          </Button>
        </div>

        <div className="mb-subtle-box mb-row-wrap mb-gap-12">
          <span className="mb-text-xs mb-muted">设备配对审批：</span>
          <Input
            size="small"
            className="mb-input-sm"
            placeholder="输入配对码，如 ABCD-1234"
            value={userCodeInput}
            onChange={(e) => setUserCodeInput(e.target.value)}
          />
          <Button
            size="small"
            type="primary"
            icon={<CheckOutlined />}
            loading={approving}
            onClick={() => void handleApprove(userCodeInput, true)}
          >
            批准接入
          </Button>
          {pending.length > 0 && (
            <Space size={6} wrap>
              {pending.map((p) => (
                <Tag
                  key={p.user_code}
                  color="processing"
                  style={{ cursor: 'pointer' }}
                  onClick={() => setUserCodeInput(p.user_code)}
                >
                  待确认: {p.device_name} ({p.user_code})
                </Tag>
              ))}
            </Space>
          )}
        </div>

        <div className="mb-stack-8 mb-pad-16">
          {nodes.length === 0 ? (
            <div className="mb-text-xs mb-muted">
              当前暂无在线远端节点（仅本机 Hub 可用）。运行上方命令配对后将自动显示在此处。
            </div>
          ) : (
            nodes.map((n) => (
              <div key={n.node_name} className="mb-subtle-box mb-row-between">
                <div className="mb-row-wrap">
                  <DesktopOutlined />
                  <StatusDot status="ok" label="在线" muted />
                  <span className="mb-text-sm mb-fw-600">{n.node_name}</span>
                  <StatusChip tone="neutral">
                    {n.os}/{n.arch}
                  </StatusChip>
                  <Tag>v{n.version}</Tag>
                  {typeof n.last_rtt_ms === 'number' && (
                    <span className="mb-text-xs mb-muted">{n.last_rtt_ms}ms</span>
                  )}
                </div>
                <Space size={8}>
                  <Button
                    size="small"
                    icon={<ThunderboltOutlined />}
                    loading={pinging === n.node_name}
                    onClick={() => void handlePing(n.node_name)}
                  >
                    Ping
                  </Button>
                  <Popconfirm
                    title={`确认让节点 ${n.node_name} 下线？`}
                    description="将优雅断开该节点连接（不删除其本地凭证，重启 agent 即可恢复）。"
                    okText="确认下线"
                    cancelText="取消"
                    onConfirm={() => void handleShutdown(n.node_name)}
                  >
                    <Button
                      size="small"
                      danger
                      icon={<PoweroffOutlined />}
                      loading={stopping === n.node_name}
                    >
                      下线
                    </Button>
                  </Popconfirm>
                </Space>
              </div>
            ))
          )}
        </div>
      </div>
    </Section>
  );
}
