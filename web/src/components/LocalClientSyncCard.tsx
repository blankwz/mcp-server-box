import React, { useCallback, useEffect, useState } from 'react';
import { Button, Card, Input, Select, Space, Tag, Typography, message } from 'antd';
import { CheckCircleOutlined, ReloadOutlined, SyncOutlined } from '@ant-design/icons';
import { TokenItem, apiFetch } from '../api';

interface DetectedClient {
  id: string;
  name: string;
  config_path: string;
  exists: boolean;
  already_configured: boolean;
  root_key: string;
}

interface Props {
  tokens: TokenItem[];
  defaultEndpointUrl: string;
}

export const LocalClientSyncCard: React.FC<Props> = ({ tokens, defaultEndpointUrl }) => {
  const [clients, setClients] = useState<DetectedClient[]>([]);
  const [serverName, setServerName] = useState('mcp-server-box');
  const [endpointUrl, setEndpointUrl] = useState(defaultEndpointUrl);
  const [selectedTokenId, setSelectedTokenId] = useState<string>('');
  const [syncingId, setSyncingId] = useState<string | null>(null);

  const activeTokens = tokens.filter((t) => !t.revoked && t.token);

  useEffect(() => {
    if (!selectedTokenId && activeTokens.length > 0) {
      setSelectedTokenId(activeTokens[0].id);
    }
  }, [activeTokens, selectedTokenId]);

  const load = useCallback(async () => {
    try {
      const res = await apiFetch<{ default_server_name: string; clients: DetectedClient[] }>(
        '/api/admin/clients/detect'
      );
      setClients(res.clients || []);
      if (res.default_server_name) setServerName(res.default_server_name);
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  const handleSync = async (clientId: string) => {
    const tok = activeTokens.find((t) => t.id === selectedTokenId)?.token || '';
    if (!tok) {
      message.warning('请先选择一个包含完整密钥的有效令牌');
      return;
    }
    setSyncingId(clientId);
    try {
      const res = await apiFetch<{
        ok: boolean;
        result: { config_path: string; backup_path?: string };
      }>('/api/admin/clients/sync', {
        method: 'POST',
        body: JSON.stringify({
          client_id: clientId,
          server_name: serverName.trim() || 'mcp-server-box',
          endpoint_url: endpointUrl.trim() || defaultEndpointUrl,
          token: tok,
        }),
      });
      const bakMsg = res.result.backup_path ? `（原配置已自动备份）` : '';
      message.success(`已写入 ${res.result.config_path}${bakMsg}`);
      load();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setSyncingId(null);
    }
  };

  return (
    <Card
      size="small"
      title={
        <Space size={8}>
          <SyncOutlined />
          <span>一键同步本机 AI 客户端配置（自动备份原配置）</span>
        </Space>
      }
      extra={
        <Button size="small" icon={<ReloadOutlined />} onClick={load}>
          重新检测
        </Button>
      }
    >
      <Space direction="vertical" size={12} style={{ width: '100%' }}>
        <Space wrap size={12} style={{ width: '100%' }}>
          <Space size={6}>
            <span className="text-12 text-secondary">服务名：</span>
            <Input
              size="small"
              style={{ width: 150 }}
              value={serverName}
              onChange={(e) => setServerName(e.target.value)}
            />
          </Space>
          <Space size={6}>
            <span className="text-12 text-secondary">端点：</span>
            <Input
              size="small"
              style={{ width: 260 }}
              value={endpointUrl}
              onChange={(e) => setEndpointUrl(e.target.value)}
              placeholder="可填 /mcp 或 /mcp/g/dev"
            />
          </Space>
          <Space size={6}>
            <span className="text-12 text-secondary">令牌：</span>
            <Select
              size="small"
              style={{ minWidth: 180 }}
              value={selectedTokenId || undefined}
              placeholder="选择令牌"
              options={activeTokens.map((t) => ({ label: t.name, value: t.id }))}
              onChange={setSelectedTokenId}
            />
          </Space>
        </Space>

        <Space direction="vertical" size={8} style={{ width: '100%' }}>
          {clients.map((c) => (
            <div
              key={c.id}
              style={{
                padding: '8px 12px',
                borderRadius: 8,
                border: '1px solid var(--border-subtle, #f0f0f0)',
                display: 'flex',
                justifyContent: 'space-between',
                alignItems: 'center',
                gap: 10,
                flexWrap: 'wrap',
              }}
            >
              <Space direction="vertical" size={2}>
                <Space size={6}>
                  <strong>{c.name}</strong>
                  {c.already_configured ? (
                    <Tag color="green" icon={<CheckCircleOutlined />}>
                      已配置
                    </Tag>
                  ) : c.exists ? (
                    <Tag color="blue">检测到配置文件</Tag>
                  ) : (
                    <Tag>未创建（写入时自动新建）</Tag>
                  )}
                </Space>
                <Typography.Text type="secondary" style={{ fontSize: 12, fontFamily: 'monospace' }}>
                  {c.config_path}
                </Typography.Text>
              </Space>
              <Button
                size="small"
                type={c.already_configured ? 'default' : 'primary'}
                loading={syncingId === c.id}
                onClick={() => handleSync(c.id)}
              >
                {c.already_configured ? '覆盖更新' : '一键写入'}
              </Button>
            </div>
          ))}
        </Space>
      </Space>
    </Card>
  );
};
