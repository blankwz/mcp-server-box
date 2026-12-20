import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  Alert,
  Button,
  Card,
  Collapse,
  Empty,
  Input,
  Skeleton,
  Space,
  Tag,
  Typography,
  message,
} from 'antd';
import {
  AppstoreOutlined,
  CodeOutlined,
  CopyOutlined,
  KeyOutlined,
  LinkOutlined,
  PlayCircleOutlined,
  ReloadOutlined,
  SafetyOutlined,
  SaveOutlined,
  SettingOutlined,
  ToolOutlined,
} from '@ant-design/icons';
import { LoadedPlugin, apiFetch } from '../api';
import { useThemeMode } from '../theme/ThemeContext';
import { useNavigation } from '../utils/navigation';
import { ChatPage } from './ChatPage';
import { SessionsPage } from './SessionsPage';
import { MagpieSettingsTab } from './settings/MagpieSettingsTab';
import { QuickPhrasesSettingsTab } from './settings/QuickPhrasesSettingsTab';
import { TunnelSettingsTab } from './settings/TunnelSettingsTab';
import { ProtocolBridgePage } from './ProtocolBridgePage';
import { RustXngPage } from './RustXngPage';
import { OpsToolboxPage } from './OpsToolboxPage';
import { ChannelsPage } from './ChannelsPage';

const { Text, Paragraph } = Typography;

const HELLO_TIMEOUT_MS = 10000;

export interface MagpieSandboxFrameProps {
  plugin: LoadedPlugin;
  src: string;
  title?: string;
  isPanel?: boolean;
  reloadNonce?: number;
  onRetry?: () => void;
}

export const MagpieSandboxFrame: React.FC<MagpieSandboxFrameProps> = ({
  plugin,
  src,
  title,
  isPanel = false,
  reloadNonce = 0,
  onRetry,
}) => {
  const { navigate } = useNavigation();
  const { resolved: resolvedTheme } = useThemeMode();
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const [frameReady, setFrameReady] = useState(false);
  const [frameError, setFrameError] = useState<string | null>(null);
  const [panelHeight, setPanelHeight] = useState<number>(220);

  const buildThemePayload = useCallback(() => {
    const dark = resolvedTheme === 'dark';
    return {
      dark,
      lang: 'zh',
      tokens: dark
        ? {
            bg: '#141414',
            fg: '#e5e7eb',
            surface: '#1f1f1f',
            'surface-2': '#262626',
            border: '#303030',
            accent: '#1677ff',
            muted: '#9ca3af',
            danger: '#ef4444',
            ok: '#22c55e',
          }
        : {
            bg: '#ffffff',
            fg: '#1f2937',
            surface: '#f8fafc',
            'surface-2': '#f1f5f9',
            border: '#e5e7eb',
            accent: '#1677ff',
            muted: '#6b7280',
            danger: '#dc2626',
            ok: '#16a34a',
          },
    };
  }, [resolvedTheme]);

  useEffect(() => {
    if (!plugin.enabled || !src || !plugin.page_token) return;
    setFrameReady(false);
    setFrameError(null);
    let answered = false;
    const expectedToken = plugin.page_token;

    const timer = window.setTimeout(() => {
      if (!answered) {
        setFrameError(`「${title || plugin.name}」在 10 秒内未响应 _magpie/bridge.js 握手信号。`);
      }
    }, HELLO_TIMEOUT_MS);

    const onMessage = async (ev: MessageEvent) => {
      const win = iframeRef.current?.contentWindow;
      if (!win || ev.source !== win) return;
      const msg = ev.data;
      if (!msg || typeof msg !== 'object' || msg.token !== expectedToken) return;

      if (msg.type === 'magpie:hello') {
        answered = true;
        window.clearTimeout(timer);
        setFrameReady(true);
        setFrameError(null);
        win.postMessage({ type: 'magpie:theme', theme: buildThemePayload() }, '*');
        return;
      }

      if (msg.type === 'magpie:resize' && isPanel) {
        const h = Number(msg.height);
        if (Number.isFinite(h) && h >= 60) {
          setPanelHeight(Math.min(2400, Math.ceil(h)));
        }
        return;
      }

      if (msg.type === 'magpie:error') {
        setFrameError(String(msg.message || '插件页面发生未捕获脚本错误'));
        return;
      }

      if (msg.type === 'magpie:openPlugin') {
        navigate('plugins', { tab: 'discover', q: String(msg.name || '') });
        return;
      }

      if (msg.type === 'magpie:read') {
        try {
          const res = await apiFetch<{ result: unknown }>('/api/plugin-pages/read', {
            method: 'POST',
            body: JSON.stringify({
              plugin_id: plugin.id,
              name: msg.name,
              params: msg.params || {},
            }),
          });
          win.postMessage({ type: 'magpie:reply', id: msg.id, result: res.result }, '*');
        } catch (e: any) {
          win.postMessage(
            { type: 'magpie:reply', id: msg.id, error: e?.message || '读取失败' },
            '*'
          );
        }
        return;
      }

      if (msg.type === 'magpie:options:get') {
        try {
          const res = await apiFetch<{ options: unknown }>('/api/plugin-pages/options', {
            method: 'POST',
            body: JSON.stringify({ plugin_id: plugin.id, action: 'get' }),
          });
          win.postMessage({ type: 'magpie:reply', id: msg.id, result: res.options }, '*');
        } catch (e: any) {
          win.postMessage(
            { type: 'magpie:reply', id: msg.id, error: e?.message || '获取选项失败' },
            '*'
          );
        }
        return;
      }

      if (msg.type === 'magpie:options:set') {
        try {
          const res = await apiFetch<{ options: unknown }>('/api/plugin-pages/options', {
            method: 'POST',
            body: JSON.stringify({
              plugin_id: plugin.id,
              action: 'set',
              options: msg.options || {},
            }),
          });
          win.postMessage({ type: 'magpie:reply', id: msg.id, result: res.options }, '*');
        } catch (e: any) {
          win.postMessage(
            { type: 'magpie:reply', id: msg.id, error: e?.message || '保存选项失败' },
            '*'
          );
        }
      }
    };

    window.addEventListener('message', onMessage);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener('message', onMessage);
    };
  }, [plugin.id, plugin.enabled, plugin.page_token, src, isPanel, title, reloadNonce, buildThemePayload, navigate]);

  useEffect(() => {
    if (!frameReady || !iframeRef.current?.contentWindow) return;
    iframeRef.current.contentWindow.postMessage(
      { type: 'magpie:theme', theme: buildThemePayload() },
      '*'
    );
  }, [frameReady, buildThemePayload]);

  if (frameError) {
    return (
      <Alert
        type="error"
        showIcon
        message={isPanel ? `${title || plugin.name} 面板停止工作` : '此插件页面停止工作'}
        description={frameError}
        action={
          onRetry ? (
            <Button size="small" type="primary" onClick={onRetry}>
              重试
            </Button>
          ) : undefined
        }
      />
    );
  }

  return (
    <iframe
      key={`${plugin.id}-${src}-${plugin.page_token}-${reloadNonce}`}
      ref={iframeRef}
      title={title || plugin.name}
      src={src}
      sandbox="allow-scripts"
      style={
        isPanel
          ? {
              width: '100%',
              height: panelHeight,
              border: 'none',
              borderRadius: 8,
              background: 'transparent',
              display: 'block',
            }
          : {
              flex: 1,
              width: '100%',
              border: '1px solid var(--border-secondary)',
              borderRadius: 10,
              background: 'var(--bg-elevated)',
            }
      }
    />
  );
};

interface PluginDetailResp {
  spec: string;
  version: string;
  description: string;
  homepage?: string | null;
  repo_url?: string | null;
  permissions: string[];
  default_options: Record<string, unknown>;
  tools: Array<{
    plugin_id: string;
    tool_name: string;
    full_name: string;
    description: string;
    input_schema: Record<string, unknown>;
  }>;
  readme: string;
}

const ExternalPluginWorkbench: React.FC<{ plugin: LoadedPlugin }> = ({ plugin }) => {
  const { refreshPlugins, navigate } = useNavigation();
  const [detail, setDetail] = useState<PluginDetailResp | null>(null);
  const [loading, setLoading] = useState(true);
  const [optionsText, setOptionsText] = useState(JSON.stringify(plugin.options || {}, null, 2));
  const [savingOpts, setSavingOpts] = useState(false);
  const [toolArgsMap, setToolArgsMap] = useState<Record<string, string>>({});
  const [toolResultMap, setToolResultMap] = useState<Record<string, string>>({});
  const [runningTool, setRunningTool] = useState<string | null>(null);
  const [authStatus, setAuthStatus] = useState<{
    configured: boolean;
    masked_key: string;
    auth_key_id: string;
  } | null>(null);
  const [apiKeyInput, setApiKeyInput] = useState('');
  const [savingAuth, setSavingAuth] = useState(false);

  const loadAuth = useCallback(() => {
    apiFetch<{ configured: boolean; masked_key: string; auth_key_id: string }>(
      `/api/admin/plugins/${encodeURIComponent(plugin.id)}/auth`
    )
      .then((res) => setAuthStatus(res))
      .catch(() => setAuthStatus(null));
  }, [plugin.id]);

  useEffect(() => {
    setOptionsText(JSON.stringify(plugin.options || {}, null, 2));
    setLoading(true);
    loadAuth();
    apiFetch<PluginDetailResp>(`/api/admin/plugins/detail?spec=${encodeURIComponent(plugin.spec)}`)
      .then((d) => setDetail(d))
      .catch(() => setDetail(null))
      .finally(() => setLoading(false));
  }, [plugin.id, plugin.spec, plugin.options, loadAuth]);

  const handleSaveApiKey = async () => {
    if (!apiKeyInput.trim()) {
      message.warning('请输入 API Key');
      return;
    }
    setSavingAuth(true);
    try {
      const res = await apiFetch<{ configured: boolean; masked_key: string; auth_key_id: string }>(
        `/api/admin/plugins/${encodeURIComponent(plugin.id)}/auth`,
        { method: 'PUT', body: JSON.stringify({ api_key: apiKeyInput.trim() }) }
      );
      setAuthStatus(res);
      setApiKeyInput('');
      message.success('API Key 已保存到 plugin-auth.json 并重载插件');
      await refreshPlugins();
    } catch (e: any) {
      message.error(e?.message || '保存失败');
    } finally {
      setSavingAuth(false);
    }
  };

  const handleDeleteApiKey = async () => {
    setSavingAuth(true);
    try {
      const res = await apiFetch<{ configured: boolean; masked_key: string; auth_key_id: string }>(
        `/api/admin/plugins/${encodeURIComponent(plugin.id)}/auth`,
        { method: 'DELETE' }
      );
      setAuthStatus(res);
      message.success('已清除该插件的 API Key');
      await refreshPlugins();
    } catch (e: any) {
      message.error(e?.message || '清除失败');
    } finally {
      setSavingAuth(false);
    }
  };

  const handleSaveOpts = async () => {
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(optionsText);
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        message.error('Options 必须是 JSON 对象');
        return;
      }
    } catch {
      message.error('JSON 格式无效');
      return;
    }
    setSavingOpts(true);
    try {
      await apiFetch(`/api/admin/plugins/${encodeURIComponent(plugin.id)}/options`, {
        method: 'PUT',
        body: JSON.stringify({ options: parsed }),
      });
      message.success('插件选项已保存并重载');
      await refreshPlugins();
    } catch (e: any) {
      message.error(e?.message || '保存失败');
    } finally {
      setSavingOpts(false);
    }
  };

  const handleRunTool = async (fullName: string) => {
    const rawArgs = toolArgsMap[fullName] || '{}';
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(rawArgs);
    } catch {
      message.error('调用参数不是合法 JSON');
      return;
    }
    setRunningTool(fullName);
    try {
      const res = await apiFetch<{ ok: boolean; result?: unknown; error?: string }>(
        `/api/admin/plugins/${encodeURIComponent(plugin.id)}/tools/${encodeURIComponent(fullName)}/call`,
        { method: 'POST', body: JSON.stringify({ args: parsed }) }
      );
      setToolResultMap((prev) => ({
        ...prev,
        [fullName]:
          typeof res.result === 'string'
            ? res.result
            : JSON.stringify(res.result ?? res, null, 2),
      }));
    } catch (e: any) {
      setToolResultMap((prev) => ({
        ...prev,
        [fullName]: `ERROR: ${e?.message || '调用失败'}`,
      }));
    } finally {
      setRunningTool(null);
    }
  };

  const tools = detail?.tools || [];

  return (
    <div style={{ maxWidth: 1000, margin: '0 auto', display: 'flex', flexDirection: 'column', gap: 16 }}>
      <Card size="small">
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', flexWrap: 'wrap', gap: 12 }}>
          <Space direction="vertical" size={4}>
            <Space size={8} wrap>
              <Tag color="purple">Magpie 插件工作台</Tag>
              <Text strong style={{ fontSize: 16 }}>{plugin.name}</Text>
              <Tag style={{ margin: 0 }}>{plugin.kind}</Tag>
              <Text type="secondary" style={{ fontSize: 12 }}>v{plugin.version}</Text>
            </Space>
            <Text type="secondary" style={{ fontSize: 12, fontFamily: 'monospace' }}>
              {plugin.spec}
            </Text>
            <Paragraph type="secondary" style={{ margin: 0, fontSize: 13 }}>
              {plugin.summary_zh || plugin.description}
            </Paragraph>
          </Space>
          <Space>
            {detail?.homepage && (
              <Button size="small" icon={<LinkOutlined />} href={detail.homepage} target="_blank">
                主页
              </Button>
            )}
            {detail?.repo_url && (
              <Button size="small" icon={<LinkOutlined />} href={detail.repo_url} target="_blank">
                源码
              </Button>
            )}
            <Button size="small" icon={<AppstoreOutlined />} onClick={() => navigate('plugins')}>
              插件中心
            </Button>
          </Space>
        </div>
        {plugin.load_error && (
          <Alert type="error" showIcon message={plugin.load_error} style={{ marginTop: 12 }} />
        )}
      </Card>

      {/* Render panels if this plugin declares magpie.panels */}
      {Array.isArray(plugin.panel_urls) && plugin.panel_urls.length > 0 && (
        <Space direction="vertical" size={12} style={{ width: '100%' }}>
          {plugin.panel_urls.map((pn) => {
            const pTitle = pn.titles?.zh || pn.title || plugin.name;
            return (
              <Card key={`panel-${pn.index}`} size="small" title={pTitle}>
                <MagpieSandboxFrame plugin={plugin} src={pn.url} title={pTitle} isPanel />
              </Card>
            );
          })}
        </Space>
      )}

      {/* Interactive MCP Tools Runner */}
      {loading ? (
        <Card size="small"><Skeleton active paragraph={{ rows: 3 }} /></Card>
      ) : tools.length > 0 ? (
        <Card
          size="small"
          title={
            <Space>
              <ToolOutlined />
              <span>已暴露的 MCP 工具 ({tools.length})</span>
              <Tag color="cyan" style={{ margin: 0 }}>AI 客户端可直接调用</Tag>
            </Space>
          }
        >
          <Collapse
            items={tools.map((t) => ({
              key: t.full_name,
              label: (
                <Space wrap>
                  <code style={{ fontWeight: 600 }}>{t.full_name}</code>
                  <Button
                    type="text"
                    size="small"
                    icon={<CopyOutlined />}
                    onClick={(e) => {
                      e.stopPropagation();
                      navigator.clipboard?.writeText(t.full_name);
                      message.success(`已复制 MCP 工具名：${t.full_name}`);
                    }}
                  />
                  <Text type="secondary" style={{ fontSize: 12 }}>{t.description}</Text>
                </Space>
              ),
              children: (
                <Space direction="vertical" size={10} style={{ width: '100%' }}>
                  <div>
                    <Text type="secondary" style={{ fontSize: 12 }}>参数 Schema：</Text>
                    <pre style={{ margin: '4px 0 0', padding: 8, borderRadius: 6, background: 'var(--bg-subtle)', fontSize: 11, overflowX: 'auto' }}>
                      {JSON.stringify(t.input_schema || {}, null, 2)}
                    </pre>
                  </div>
                  <div>
                    <Text type="secondary" style={{ fontSize: 12 }}>调试参数 (JSON)：</Text>
                    <Input.TextArea
                      rows={3}
                      value={toolArgsMap[t.full_name] ?? '{}'}
                      onChange={(e) => setToolArgsMap((prev) => ({ ...prev, [t.full_name]: e.target.value }))}
                      style={{ fontFamily: 'monospace', fontSize: 12, marginTop: 4 }}
                    />
                  </div>
                  <Button
                    type="primary"
                    size="small"
                    icon={<PlayCircleOutlined />}
                    loading={runningTool === t.full_name}
                    onClick={() => handleRunTool(t.full_name)}
                  >
                    运行测试
                  </Button>
                  {toolResultMap[t.full_name] !== undefined && (
                    <pre style={{ margin: 0, padding: 10, borderRadius: 6, background: 'var(--bg-subtle)', fontSize: 12, maxHeight: 280, overflow: 'auto', whiteSpace: 'pre-wrap' }}>
                      {toolResultMap[t.full_name]}
                    </pre>
                  )}
                </Space>
              ),
            }))}
          />
        </Card>
      ) : (
        <Alert
          type="info"
          showIcon
          message={
            plugin.kind === 'tools'
              ? '该工具插件当前未导出可调用工具（可能需要先配置 Options / API Key 或安装运行时依赖）'
              : `该插件类型为「${plugin.kind}」，无独立页面，可在下方编辑插件 Options 或查阅使用说明`
          }
        />
      )}

      {/* API Key Credential Card (compatible with Magpie/OpenCode plugin-auth.json) */}
      {(plugin.kind === 'tools' || plugin.kind === 'provider') && (
        <Card
          size="small"
          title={
            <Space>
              <KeyOutlined />
              <span>API Key 凭证配置（兼容 Magpie plugin-auth.json）</span>
              {authStatus?.configured && <Tag color="success">已配置 {authStatus.masked_key}</Tag>}
            </Space>
          }
        >
          <Space direction="vertical" size={8} style={{ width: '100%' }}>
            <Text type="secondary" style={{ fontSize: 12 }}>
              凭证键名：<code>{authStatus?.auth_key_id || plugin.id}</code>（以 OpenCode / Magpie 标准格式保存在本地 <code>plugin-auth.json</code>）
            </Text>
            <Space.Compact style={{ width: '100%', maxWidth: 520 }}>
              <Input.Password
                placeholder="输入该插件所需的 API Key..."
                value={apiKeyInput}
                onChange={(e) => setApiKeyInput(e.target.value)}
                onPressEnter={handleSaveApiKey}
              />
              <Button type="primary" loading={savingAuth} onClick={handleSaveApiKey}>
                保存凭证
              </Button>
              {authStatus?.configured && (
                <Button danger loading={savingAuth} onClick={handleDeleteApiKey}>
                  清除
                </Button>
              )}
            </Space.Compact>
          </Space>
        </Card>
      )}

      {/* Options Editor */}
      <Card
        size="small"
        title={
          <Space>
            <CodeOutlined />
            <span>插件选项 (plugins.json options)</span>
          </Space>
        }
        extra={
          <Button type="primary" size="small" icon={<SaveOutlined />} loading={savingOpts} onClick={handleSaveOpts}>
            保存并重载
          </Button>
        }
      >
        <Input.TextArea
          rows={6}
          value={optionsText}
          onChange={(e) => setOptionsText(e.target.value)}
          style={{ fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace', fontSize: 12 }}
        />
      </Card>

      {/* README */}
      {detail?.readme && (
        <Card size="small" title="插件说明文档 (README)">
          <pre
            style={{
              margin: 0,
              whiteSpace: 'pre-wrap',
              wordBreak: 'break-word',
              fontFamily: 'inherit',
              fontSize: 13,
              lineHeight: 1.6,
              maxHeight: 480,
              overflowY: 'auto',
            }}
          >
            {detail.readme}
          </pre>
        </Card>
      )}
    </div>
  );
};

interface Props {
  pluginId: string;
}

export const PluginFramePage: React.FC<Props> = ({ pluginId }) => {
  const { plugins, navigate } = useNavigation();
  const plugin: LoadedPlugin | undefined = plugins.find(
    (p) => p.id === pluginId || p.spec === pluginId
  );
  const [reloadNonce, setReloadNonce] = useState(0);

  if (!plugin) {
    return (
      <Card>
        <Empty description={`未找到插件「${pluginId}」`}>
          <Button type="primary" icon={<AppstoreOutlined />} onClick={() => navigate('plugins')}>
            前往插件中心
          </Button>
        </Empty>
      </Card>
    );
  }

  if (!plugin.enabled) {
    return (
      <Card>
        <Empty
          description={
            <Space direction="vertical" size={4}>
              <Text strong>插件「{plugin.name}」当前已停用</Text>
              <Text type="secondary" style={{ fontSize: 13 }}>
                开启后将立即恢复该功能页面与相关工具能力。
              </Text>
            </Space>
          }
        >
          <Button type="primary" icon={<AppstoreOutlined />} onClick={() => navigate('plugins')}>
            前往插件中心开启
          </Button>
        </Empty>
      </Card>
    );
  }

  // Built-in 5 plugins render their rich native interactive React workspaces
  if (plugin.builtin) {
    if (plugin.id === 'ai-chat') return <ChatPage />;
    if (plugin.id === 'sessions-usage') return <SessionsPage />;
    if (plugin.id === 'magpie-gateway') {
      return (
        <div style={{ maxWidth: 960, margin: '0 auto' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 16 }}>
            <Space>
              <Tag color="blue">内置插件 · Magpie 兼容体系</Tag>
              <Text type="secondary">暴露 MCP 工具：model_list / model_ask / session_list</Text>
            </Space>
            <Button size="small" icon={<SettingOutlined />} onClick={() => navigate('plugins')}>
              管理插件
            </Button>
          </div>
          <MagpieSettingsTab />
        </div>
      );
    }
    if (plugin.id === 'quick-phrases') {
      return (
        <div style={{ maxWidth: 960, margin: '0 auto' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 16 }}>
            <Tag color="blue">内置插件 · 全局热键与短语浮窗</Tag>
            <Button size="small" icon={<SettingOutlined />} onClick={() => navigate('plugins')}>
              管理插件
            </Button>
          </div>
          <QuickPhrasesSettingsTab />
        </div>
      );
    }
    if (plugin.id === 'tunnel') {
      return (
        <div style={{ maxWidth: 1080, margin: '0 auto' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 16 }}>
            <Tag color="blue">内置插件 · 内网穿透边车</Tag>
            <Button size="small" icon={<SettingOutlined />} onClick={() => navigate('plugins')}>
              管理插件
            </Button>
          </div>
          <TunnelSettingsTab />
        </div>
      );
    }
    if (plugin.id === 'protocol-bridge') {
      return (
        <div style={{ maxWidth: 1080, margin: '0 auto' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 16 }}>
            <Tag color="blue">内置插件 · 协议桥接网关</Tag>
            <Button size="small" icon={<SettingOutlined />} onClick={() => navigate('plugins')}>
              管理插件
            </Button>
          </div>
          <ProtocolBridgePage />
        </div>
      );
    }
    if (plugin.id === 'rustxng') {
      return (
        <div style={{ maxWidth: 1080, margin: '0 auto' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 16 }}>
            <Tag color="blue">内置插件 · RustXNG 元搜索</Tag>
            <Button size="small" icon={<SettingOutlined />} onClick={() => navigate('plugins')}>
              管理插件
            </Button>
          </div>
          <RustXngPage />
        </div>
      );
    }
    if (plugin.id === 'ops-toolbox') {
      return (
        <div style={{ maxWidth: 1180, margin: '0 auto' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 16 }}>
            <Tag color="blue">内置插件 · 运维工具箱</Tag>
            <Button size="small" icon={<SettingOutlined />} onClick={() => navigate('plugins')}>
              管理插件
            </Button>
          </div>
          <OpsToolboxPage />
        </div>
      );
    }
    if (plugin.id === 'channels') {
      return (
        <div style={{ maxWidth: 1180, margin: '0 auto' }}>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 16 }}>
            <Tag color="blue">内置插件 · 渠道中心</Tag>
            <Button size="small" icon={<SettingOutlined />} onClick={() => navigate('plugins')}>
              管理插件
            </Button>
          </div>
          <ChannelsPage
            renderSandboxFrame={(ext) =>
              ext.page_url ? (
                <MagpieSandboxFrame plugin={ext} src={ext.page_url} title={ext.name} />
              ) : null
            }
          />
        </div>
      );
    }
  }

  // External Magpie page plugin rendered in strict allow-scripts sandbox iframe
  if (plugin.page_url) {
    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: 12, height: 'calc(100vh - 112px)' }}>
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 8,
            padding: '8px 12px',
            borderRadius: 8,
            background: 'var(--bg-subtle)',
            border: '1px solid var(--border-secondary)',
          }}
        >
          <Space size={8} wrap>
            <Tag color="purple">Magpie 沙箱页面插件</Tag>
            <Text strong>{plugin.name}</Text>
            <Text type="secondary" style={{ fontSize: 12 }}>
              v{plugin.version}
            </Text>
            {plugin.permissions.length > 0 && (
              <Space size={4}>
                <SafetyOutlined style={{ color: 'var(--text-tertiary)', fontSize: 12 }} />
                {plugin.permissions.map((perm) => (
                  <Tag key={perm} style={{ margin: 0, fontSize: 11 }}>
                    {perm}
                  </Tag>
                ))}
              </Space>
            )}
          </Space>
          <Space size={6}>
            <Button
              size="small"
              icon={<ReloadOutlined />}
              onClick={() => setReloadNonce((n) => n + 1)}
            >
              重载页面
            </Button>
            <Button size="small" icon={<AppstoreOutlined />} onClick={() => navigate('plugins')}>
              插件中心
            </Button>
          </Space>
        </div>

        <MagpieSandboxFrame
          plugin={plugin}
          src={plugin.page_url}
          title={plugin.name}
          reloadNonce={reloadNonce}
          onRetry={() => setReloadNonce((n) => n + 1)}
        />
      </div>
    );
  }

  // Non-page external plugins (tools / panels-only / provider / middleware / agent) get a full interactive Workbench
  return <ExternalPluginWorkbench plugin={plugin} />;
};
