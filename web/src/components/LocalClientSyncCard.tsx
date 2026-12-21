import { useCallback, useEffect, useState } from 'react';
import { Button, Input, Select, message } from 'antd';
import { CheckCircleOutlined, ReloadOutlined } from '@ant-design/icons';
import { TokenItem, apiFetch } from '../api';
import { Section, StatusChip } from './ui';

interface DetectedClient {
  id: string;
  name: string;
  config_path: string;
  exists: boolean;
  already_configured: boolean;
  root_key: string;
}

export interface LocalClientSyncCardProps {
  tokens: TokenItem[];
  defaultEndpointUrl: string;
}

export function LocalClientSyncCard({
  tokens,
  defaultEndpointUrl,
}: LocalClientSyncCardProps) {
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
    void load();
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
      const bakMsg = res.result.backup_path ? '（原配置已自动备份）' : '';
      message.success(`已写入 ${res.result.config_path}${bakMsg}`);
      await load();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '写入失败');
    } finally {
      setSyncingId(null);
    }
  };

  return (
    <Section
      title="一键同步本机 AI 客户端配置"
      description="自动检测同机安装的 AI 客户端配置文件并安全写入（原配置自动备份）。"
      actions={
        <Button size="small" icon={<ReloadOutlined />} onClick={() => void load()}>
          重新检测
        </Button>
      }
    >
      <div className="mb-surface">
        <div className="mb-subtle-box mb-row-wrap mb-gap-16">
          <div className="mb-row">
            <span className="mb-text-xs mb-muted mb-nowrap">服务名：</span>
            <Input
              size="small"
              className="mb-input-sm"
              value={serverName}
              onChange={(e) => setServerName(e.target.value)}
            />
          </div>
          <div className="mb-row">
            <span className="mb-text-xs mb-muted mb-nowrap">端点：</span>
            <Input
              size="small"
              className="mb-input-md"
              value={endpointUrl}
              onChange={(e) => setEndpointUrl(e.target.value)}
              placeholder="可填 /mcp 或 /mcp/g/dev"
            />
          </div>
          <div className="mb-row">
            <span className="mb-text-xs mb-muted mb-nowrap">令牌：</span>
            <Select
              size="small"
              className="mb-input-sm"
              value={selectedTokenId || undefined}
              placeholder="选择有效令牌"
              options={activeTokens.map((t) => ({ label: t.name, value: t.id }))}
              onChange={setSelectedTokenId}
            />
          </div>
        </div>

        <div className="mb-stack-8 mb-pad-16">
          {clients.map((c) => (
            <div key={c.id} className="mb-subtle-box mb-row-between">
              <div className="mb-stack-4">
                <div className="mb-row-wrap">
                  <span className="mb-text-sm mb-fw-600">{c.name}</span>
                  {c.already_configured ? (
                    <StatusChip tone="success" icon={<CheckCircleOutlined />}>
                      已配置
                    </StatusChip>
                  ) : c.exists ? (
                    <StatusChip tone="accent">检测到配置文件</StatusChip>
                  ) : (
                    <StatusChip tone="neutral">未创建（写入时自动新建）</StatusChip>
                  )}
                </div>
                <span className="mb-mono mb-text-xs mb-muted">{c.config_path}</span>
              </div>
              <Button
                size="small"
                loading={syncingId === c.id}
                onClick={() => void handleSync(c.id)}
              >
                {c.already_configured ? '覆盖更新' : '一键写入'}
              </Button>
            </div>
          ))}
        </div>
      </div>
    </Section>
  );
}
