import { useCallback, useEffect, useState } from 'react';
import { Button, Checkbox, Input, Modal, Select, Tabs, message } from 'antd';
import {
  CheckCircleOutlined,
  CopyOutlined,
  DownloadOutlined,
  ExportOutlined,
  ImportOutlined,
  LinkOutlined,
  ReloadOutlined,
} from '@ant-design/icons';
import { TokenItem, apiFetch, getAdminToken } from '../api';
import { Section, StatusChip } from './ui';

interface ClientManifestBundle {
  server_name: string;
  endpoint_url: string;
  transport: string;
  group?: string | null;
  claude_code_cli: string;
  claude_code_json: string;
  cursor_deeplink: string;
  cursor_json: string;
  vscode_json: string;
  gemini_extension: string;
  mcp_registry: string;
  claude_desktop_stdio_json?: string;
  web_connector_guide: string;
}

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
  const [exportOpen, setExportOpen] = useState(false);
  const [exportLoading, setExportLoading] = useState(false);
  const [exportTransport, setExportTransport] = useState<'http' | 'sse'>('http');
  const [exportGroup, setExportGroup] = useState('');
  const [manifestBundle, setManifestBundle] = useState<ClientManifestBundle | null>(null);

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

  const buildExportQuery = (tr: 'http' | 'sse', grp: string) => {
    const qs = new URLSearchParams();
    if (serverName.trim()) qs.set('server_name', serverName.trim());
    if (endpointUrl.trim()) qs.set('endpoint_url', endpointUrl.trim());
    if (grp.trim()) qs.set('group', grp.trim());
    qs.set('transport', tr);
    if (selectedTokenId) qs.set('token_id', selectedTokenId);
    return qs.toString();
  };

  const loadManifestBundle = async (tr = exportTransport, grp = exportGroup) => {
    setExportLoading(true);
    try {
      const bundle = await apiFetch<ClientManifestBundle>(
        `/api/admin/clients/export-manifests?${buildExportQuery(tr, grp)}`
      );
      setManifestBundle(bundle);
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '生成配置失败');
    } finally {
      setExportLoading(false);
    }
  };

  const openManifestExport = () => {
    setExportOpen(true);
    void loadManifestBundle(exportTransport, exportGroup);
  };

  const handleDownloadBundleZip = async () => {
    try {
      const token = getAdminToken();
      const resp = await fetch(
        `/api/admin/clients/export-bundle.zip?${buildExportQuery(exportTransport, exportGroup)}`,
        {
          headers: token ? { 'x-admin-token': token } : undefined,
        }
      );
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      const blob = await resp.blob();
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = 'mcp-client-manifests.zip';
      a.click();
      URL.revokeObjectURL(url);
      message.success('已下载 Manifest 压缩包');
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '下载失败');
    }
  };

  const copySnippet = (text: string, label: string) => {
    void navigator.clipboard?.writeText(text);
    message.success(`已复制 ${label}`);
  };

  return (
    <Section
      title="一键同步本机 AI 客户端配置"
      description="自动检测同机安装的 AI 客户端配置文件并安全写入（原配置自动备份），也可反向导入已有 MCP 服务到上游托管池。"
      actions={
        <div className="mb-row">
          <Button size="small" icon={<ExportOutlined />} onClick={openManifestExport}>
            导出多端 Manifest
          </Button>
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

      <Modal
        title="多客户端标准 Manifest 导出与一键接入"
        open={exportOpen}
        onCancel={() => setExportOpen(false)}
        footer={
          <div className="mb-row-between">
            <Button icon={<DownloadOutlined />} onClick={() => void handleDownloadBundleZip()}>
              下载 Manifest 压缩包 (.zip)
            </Button>
            <Button type="primary" onClick={() => setExportOpen(false)}>
              完成
            </Button>
          </div>
        }
        width={760}
      >
        <div className="mb-stack-12">
          <div className="mb-subtle-box mb-row-wrap mb-gap-12">
            <div className="mb-row">
              <span className="mb-text-xs mb-muted">协议：</span>
              <Select
                size="small"
                style={{ width: 140 }}
                value={exportTransport}
                options={[
                  { label: 'Streamable HTTP', value: 'http' },
                  { label: 'Legacy SSE', value: 'sse' },
                ]}
                onChange={(val: 'http' | 'sse') => {
                  setExportTransport(val);
                  void loadManifestBundle(val, exportGroup);
                }}
              />
            </div>
            <div className="mb-row">
              <span className="mb-text-xs mb-muted">工具分组 (可选)：</span>
              <Input
                size="small"
                style={{ width: 140 }}
                placeholder="如 coding"
                value={exportGroup}
                onChange={(e) => setExportGroup(e.target.value)}
                onBlur={() => void loadManifestBundle(exportTransport, exportGroup)}
              />
            </div>
            <Button
              size="small"
              loading={exportLoading}
              onClick={() => void loadManifestBundle(exportTransport, exportGroup)}
            >
              重新生成
            </Button>
          </div>

          {manifestBundle && (
            <Tabs
              size="small"
              items={[
                {
                  key: 'claude_code',
                  label: 'Claude Code',
                  children: (
                    <div className="mb-stack-8">
                      <div className="mb-row-between">
                        <span className="mb-text-xs mb-muted">命令行一键添加：</span>
                        <Button
                          size="small"
                          icon={<CopyOutlined />}
                          onClick={() => copySnippet(manifestBundle.claude_code_cli, 'Claude Code CLI')}
                        >
                          复制命令
                        </Button>
                      </div>
                      <pre className="mb-mono mb-text-xs mb-subtle-box" style={{ overflowX: 'auto' }}>
                        {manifestBundle.claude_code_cli}
                      </pre>
                      <div className="mb-row-between">
                        <span className="mb-text-xs mb-muted">项目根目录 .mcp.json：</span>
                        <Button
                          size="small"
                          icon={<CopyOutlined />}
                          onClick={() => copySnippet(manifestBundle.claude_code_json, '.mcp.json')}
                        >
                          复制 JSON
                        </Button>
                      </div>
                      <pre className="mb-mono mb-text-xs mb-subtle-box" style={{ overflowX: 'auto' }}>
                        {manifestBundle.claude_code_json}
                      </pre>
                      {manifestBundle.claude_desktop_stdio_json && (
                        <>
                          <div className="mb-row-between">
                            <span className="mb-text-xs mb-muted">
                              Claude Desktop（纯 stdio 客户端，通过内置 bridge 零依赖直连远程）：
                            </span>
                            <Button
                              size="small"
                              icon={<CopyOutlined />}
                              onClick={() =>
                                copySnippet(
                                  manifestBundle.claude_desktop_stdio_json!,
                                  'claude-desktop-stdio.json'
                                )
                              }
                            >
                              复制 JSON
                            </Button>
                          </div>
                          <pre className="mb-mono mb-text-xs mb-subtle-box" style={{ overflowX: 'auto' }}>
                            {manifestBundle.claude_desktop_stdio_json}
                          </pre>
                        </>
                      )}
                    </div>
                  ),
                },
                {
                  key: 'cursor',
                  label: 'Cursor',
                  children: (
                    <div className="mb-stack-8">
                      <div className="mb-row-between">
                        <a href={manifestBundle.cursor_deeplink} className="mb-text-sm">
                          <LinkOutlined /> 一键唤起 Cursor 安装 (Deeplink)
                        </a>
                        <Button
                          size="small"
                          icon={<CopyOutlined />}
                          onClick={() => copySnippet(manifestBundle.cursor_json, 'Cursor mcp.json')}
                        >
                          复制 JSON
                        </Button>
                      </div>
                      <pre className="mb-mono mb-text-xs mb-subtle-box" style={{ overflowX: 'auto' }}>
                        {manifestBundle.cursor_json}
                      </pre>
                    </div>
                  ),
                },
                {
                  key: 'vscode',
                  label: 'VS Code',
                  children: (
                    <div className="mb-stack-8">
                      <div className="mb-row-between">
                        <span className="mb-text-xs mb-muted">.vscode/mcp.json：</span>
                        <Button
                          size="small"
                          icon={<CopyOutlined />}
                          onClick={() => copySnippet(manifestBundle.vscode_json, 'VS Code mcp.json')}
                        >
                          复制 JSON
                        </Button>
                      </div>
                      <pre className="mb-mono mb-text-xs mb-subtle-box" style={{ overflowX: 'auto' }}>
                        {manifestBundle.vscode_json}
                      </pre>
                    </div>
                  ),
                },
                {
                  key: 'gemini',
                  label: 'Gemini CLI',
                  children: (
                    <div className="mb-stack-8">
                      <div className="mb-row-between">
                        <span className="mb-text-xs mb-muted">gemini-extension.json：</span>
                        <Button
                          size="small"
                          icon={<CopyOutlined />}
                          onClick={() =>
                            copySnippet(manifestBundle.gemini_extension, 'gemini-extension.json')
                          }
                        >
                          复制 JSON
                        </Button>
                      </div>
                      <pre className="mb-mono mb-text-xs mb-subtle-box" style={{ overflowX: 'auto' }}>
                        {manifestBundle.gemini_extension}
                      </pre>
                    </div>
                  ),
                },
                {
                  key: 'registry',
                  label: 'MCP Registry',
                  children: (
                    <div className="mb-stack-8">
                      <div className="mb-row-between">
                        <span className="mb-text-xs mb-muted">Official MCP Registry server.json：</span>
                        <Button
                          size="small"
                          icon={<CopyOutlined />}
                          onClick={() => copySnippet(manifestBundle.mcp_registry, 'server.json')}
                        >
                          复制 JSON
                        </Button>
                      </div>
                      <pre className="mb-mono mb-text-xs mb-subtle-box" style={{ overflowX: 'auto' }}>
                        {manifestBundle.mcp_registry}
                      </pre>
                    </div>
                  ),
                },
                {
                  key: 'web',
                  label: 'ChatGPT / claude.ai',
                  children: (
                    <div className="mb-stack-8">
                      <div className="mb-row-between">
                        <span className="mb-text-xs mb-muted">Web 端 OAuth 2.0 接入步骤：</span>
                        <Button
                          size="small"
                          icon={<CopyOutlined />}
                          onClick={() => copySnippet(manifestBundle.endpoint_url, 'Endpoint URL')}
                        >
                          复制地址
                        </Button>
                      </div>
                      <pre
                        className="mb-mono mb-text-xs mb-subtle-box"
                        style={{ whiteSpace: 'pre-wrap' }}
                      >
                        {manifestBundle.web_connector_guide}
                      </pre>
                    </div>
                  ),
                },
              ]}
            />
          )}
        </div>
      </Modal>
    </Section>
  );
}
