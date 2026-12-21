import { useCallback, useEffect, useState } from 'react';
import { Button, Checkbox, Input, Modal, Select, message } from 'antd';
import { CheckCircleOutlined, ImportOutlined, ReloadOutlined } from '@ant-design/icons';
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

interface DiscoveredUpstream {
  client_id: string;
  client_name: string;
  source_path: string;
  name: string;
  suggested_id: string;
  transport: 'http' | 'stdio';
  url?: string | null;
  has_auth_token: boolean;
  command?: string | null;
  args: string[];
  env_keys: string[];
  already_in_upstreams: boolean;
  is_self_entry: boolean;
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
  const [importOpen, setImportOpen] = useState(false);
  const [discovering, setDiscovering] = useState(false);
  const [discovered, setDiscovered] = useState<DiscoveredUpstream[]>([]);
  const [selectedKeys, setSelectedKeys] = useState<string[]>([]);
  const [importing, setImporting] = useState(false);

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

  const openReverseImport = async () => {
    setImportOpen(true);
    setDiscovering(true);
    try {
      const res = await apiFetch<{ servers: DiscoveredUpstream[] }>(
        '/api/admin/clients/discover-upstreams'
      );
      const list = res.servers || [];
      setDiscovered(list);
      setSelectedKeys(
        list
          .filter((s) => !s.already_in_upstreams && !s.is_self_entry)
          .map((s) => `${s.client_id}::${s.name}`)
      );
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '扫描失败');
    } finally {
      setDiscovering(false);
    }
  };

  const handleImportSelected = async () => {
    if (selectedKeys.length === 0) {
      message.warning('请先勾选至少一个要导入的 MCP 服务');
      return;
    }
    const grouped = new Map<string, string[]>();
    for (const key of selectedKeys) {
      const idx = key.indexOf('::');
      if (idx <= 0) continue;
      const cid = key.slice(0, idx);
      const sname = key.slice(idx + 2);
      const arr = grouped.get(cid) || [];
      arr.push(sname);
      grouped.set(cid, arr);
    }
    setImporting(true);
    try {
      let totalImported = 0;
      const allSkipped: string[] = [];
      for (const [cid, names] of grouped.entries()) {
        const res = await apiFetch<{
          ok: boolean;
          imported_count: number;
          skipped: string[];
        }>('/api/admin/clients/import-upstreams', {
          method: 'POST',
          body: JSON.stringify({ client_id: cid, names }),
        });
        totalImported += res.imported_count || 0;
        if (res.skipped?.length) allSkipped.push(...res.skipped);
      }
      if (totalImported > 0) {
        message.success(
          `已导入 ${totalImported} 个上游 MCP 服务到托管池${allSkipped.length ? `（跳过 ${allSkipped.length} 项）` : ''}`
        );
      } else {
        message.info(`未新增导入（跳过：${allSkipped.join('、') || '全部已存在'}）`);
      }
      setImportOpen(false);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '导入失败');
    } finally {
      setImporting(false);
    }
  };

  return (
    <Section
      title="一键同步本机 AI 客户端配置"
      description="自动检测同机安装的 AI 客户端配置文件并安全写入（原配置自动备份），也可反向导入已有 MCP 服务到上游托管池。"
      actions={
        <div className="mb-row">
          <Button size="small" icon={<ImportOutlined />} onClick={() => void openReverseImport()}>
            反向导入已有 MCP
          </Button>
          <Button size="small" icon={<ReloadOutlined />} onClick={() => void load()}>
            重新检测
          </Button>
        </div>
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

      <Modal
        title="从本机 AI 客户端反向导入 MCP 服务"
        open={importOpen}
        onCancel={() => setImportOpen(false)}
        onOk={() => void handleImportSelected()}
        okText={`导入已选 (${selectedKeys.length})`}
        confirmLoading={importing}
        width={680}
      >
        <div className="mb-stack-12">
          <div className="mb-text-xs mb-muted">
            自动扫描 Claude Desktop、Cursor、Claude Code 与 VS Code 配置文件中的{' '}
            <code className="mb-mono">mcpServers</code>，导入后由 mcp-server-box 统一执行权限策略与审计。
          </div>
          {discovering ? (
            <div className="mb-text-sm mb-muted">正在扫描本机客户端配置...</div>
          ) : discovered.length === 0 ? (
            <div className="mb-text-sm mb-muted">未在本机客户端配置中发现可导入的 MCP 服务。</div>
          ) : (
            <div className="mb-stack-8">
              {discovered.map((s) => {
                const key = `${s.client_id}::${s.name}`;
                const disabled = s.already_in_upstreams || s.is_self_entry;
                const checked = selectedKeys.includes(key);
                return (
                  <div key={key} className="mb-subtle-box mb-row-between">
                    <div className="mb-row">
                      <Checkbox
                        disabled={disabled}
                        checked={checked}
                        onChange={(e) => {
                          setSelectedKeys((prev) =>
                            e.target.checked ? [...prev, key] : prev.filter((k) => k !== key)
                          );
                        }}
                      />
                      <div className="mb-stack-4">
                        <div className="mb-row-wrap">
                          <span className="mb-text-sm mb-fw-600">{s.name}</span>
                          <StatusChip tone="neutral">{s.client_name}</StatusChip>
                          <StatusChip tone="accent">{s.transport.toUpperCase()}</StatusChip>
                          {s.is_self_entry && <StatusChip tone="neutral">本机服务（已忽略）</StatusChip>}
                          {s.already_in_upstreams && (
                            <StatusChip tone="success">已在托管池</StatusChip>
                          )}
                        </div>
                        <span className="mb-mono mb-text-xs mb-muted">
                          {s.transport === 'http'
                            ? s.url || ''
                            : `${s.command || ''} ${s.args.join(' ')}`.trim()}
                        </span>
                        {s.env_keys.length > 0 && (
                          <span className="mb-text-xs mb-muted">
                            环境变量键：{s.env_keys.join(', ')}（值仅在导入时安全读取）
                          </span>
                        )}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </Modal>
    </Section>
  );
}
