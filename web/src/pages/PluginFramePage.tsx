import { Suspense, lazy, useEffect, useMemo, useState } from 'react';
import { Button, Popconfirm, Select, Tooltip, message } from 'antd';
import {
  AppstoreOutlined,
  ArrowLeftOutlined,
  FullscreenExitOutlined,
  FullscreenOutlined,
  LeftOutlined,
  PoweroffOutlined,
  ReloadOutlined,
  RightOutlined,
  SafetyOutlined,
  SettingOutlined,
  SwapOutlined,
} from '@ant-design/icons';
import { LoadedPlugin, apiFetch } from '../api';
import { EmptyState, ErrorBoundary, ListSkeleton, StatusChip, StatusDot } from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { renderPluginIcon } from '../utils/pluginIcons';
import { isMagpieDependentPlugin } from '../utils/magpiePlugins';
import {
  BRIDGE_CONSOLE_VIRTUAL_ID,
  aggregateNavPlugins,
  isBridgeConsoleRouteId,
  isChatHubRouteId,
} from '../utils/chatHubPluginsMeta';
import { ExternalPluginWorkbench } from './plugins/ExternalPluginWorkbench';
import { MagpieSandboxFrame, type MagpieSandboxFrameProps } from './plugins/MagpieSandboxFrame';
import styles from './plugins/plugins.module.css';

const ChannelsPage = lazy(() => import('./ChannelsPage').then((m) => ({ default: m.ChannelsPage })));
const ChatHubPage = lazy(() =>
  import('./chatHub/ChatHubPage').then((m) => ({ default: m.ChatHubPage }))
);
const OpsToolboxPage = lazy(() => import('./OpsToolboxPage').then((m) => ({ default: m.OpsToolboxPage })));
const GeminiApiPage = lazy(() => import('./GeminiApiPage').then((m) => ({ default: m.GeminiApiPage })));
const GeminiBridgeConsolePage = lazy(() =>
  import('./geminiWeb/GeminiBridgeConsolePage').then((m) => ({
    default: m.GeminiBridgeConsolePage,
  }))
);
const ProtocolBridgePage = lazy(() => import('./ProtocolBridgePage').then((m) => ({ default: m.ProtocolBridgePage })));
const RustXngPage = lazy(() => import('./RustXngPage').then((m) => ({ default: m.RustXngPage })));
const SessionsPage = lazy(() => import('./SessionsPage').then((m) => ({ default: m.SessionsPage })));
const MagpieSettingsTab = lazy(() =>
  import('./settings/MagpieSettingsTab').then((m) => ({ default: m.MagpieSettingsTab }))
);
const QuickPhrasesSettingsTab = lazy(() =>
  import('./settings/QuickPhrasesSettingsTab').then((m) => ({ default: m.QuickPhrasesSettingsTab }))
);
const TunnelSettingsTab = lazy(() =>
  import('./settings/TunnelSettingsTab').then((m) => ({ default: m.TunnelSettingsTab }))
);

export { MagpieSandboxFrame };
export type { MagpieSandboxFrameProps };

export interface PluginFramePageProps {
  pluginId: string;
}

export function PluginFramePage({ pluginId }: PluginFramePageProps) {
  const { plugins, navigate, refreshPlugins, refreshStatus } = useNavigation();
  const isConsoleRoute = isBridgeConsoleRouteId(pluginId);
  const plugin: LoadedPlugin | undefined = isConsoleRoute
    ? plugins.find((p) => p.id === 'gemini-web' || p.spec === 'builtin:gemini-web')
    : plugins.find((p) => p.id === pluginId || p.spec === pluginId);
  const [reloadNonce, setReloadNonce] = useState(0);
  const [enabling, setEnabling] = useState(false);
  const [sandboxFullscreen, setSandboxFullscreen] = useState(false);

  const enabledPlugins = useMemo(() => plugins.filter((p) => p.enabled), [plugins]);
  const aggregatedSwitchEntries = useMemo(
    () => aggregateNavPlugins(enabledPlugins),
    [enabledPlugins]
  );
  const enabledSwitchOptions = useMemo(
    () =>
      aggregatedSwitchEntries.map((entry) =>
        entry.kind === 'chat-hub'
          ? { value: entry.id, label: entry.label }
          : {
              value: entry.plugin.id,
              label: `${entry.plugin.name}${entry.plugin.builtin ? '' : ' (外部)'}`,
            }
      ),
    [aggregatedSwitchEntries]
  );

  const isHubRoute = isChatHubRouteId(pluginId);

  const currentIdx = useMemo(() => {
    if (isHubRoute) {
      return aggregatedSwitchEntries.findIndex((e) => e.kind === 'chat-hub');
    }
    return plugin
      ? aggregatedSwitchEntries.findIndex((e) => e.kind === 'plugin' && e.plugin.id === plugin.id)
      : -1;
  }, [aggregatedSwitchEntries, isHubRoute, plugin]);

  const switchAdjacentPlugin = (delta: -1 | 1) => {
    if (aggregatedSwitchEntries.length < 2 || currentIdx < 0) return;
    const nextIdx =
      (currentIdx + delta + aggregatedSwitchEntries.length) % aggregatedSwitchEntries.length;
    navigate('plugin', { id: aggregatedSwitchEntries[nextIdx].id });
  };

  useEffect(() => {
    if (aggregatedSwitchEntries.length < 2 || currentIdx < 0) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (!e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      if (e.key === 'ArrowLeft') {
        e.preventDefault();
        const prevIdx =
          (currentIdx - 1 + aggregatedSwitchEntries.length) % aggregatedSwitchEntries.length;
        navigate('plugin', { id: aggregatedSwitchEntries[prevIdx].id });
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        const nextIdx = (currentIdx + 1) % aggregatedSwitchEntries.length;
        navigate('plugin', { id: aggregatedSwitchEntries[nextIdx].id });
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [aggregatedSwitchEntries, currentIdx, navigate]);

  useEffect(() => {
    if (!sandboxFullscreen) return;
    const onEsc = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setSandboxFullscreen(false);
      }
    };
    window.addEventListener('keydown', onEsc);
    return () => window.removeEventListener('keydown', onEsc);
  }, [sandboxFullscreen]);

  const handleQuickToggle = async (nextEnabled: boolean) => {
    if (!plugin) return;
    setEnabling(true);
    try {
      await apiFetch(`/api/admin/plugins/${encodeURIComponent(plugin.id)}/enabled`, {
        method: 'PUT',
        body: JSON.stringify({ enabled: nextEnabled }),
      });
      message.success(
        nextEnabled ? `已启用插件「${plugin.name}」` : `已停用插件「${plugin.name}」`
      );
      await refreshPlugins();
      await refreshStatus();
    } catch (e: unknown) {
      message.error(e instanceof Error ? e.message : '操作失败');
    } finally {
      setEnabling(false);
    }
  };

  // Pre-route unified Chat Hub BEFORE single-plugin enabled/existence guards
  if (isHubRoute) {
    return (
      <Suspense fallback={<ListSkeleton rows={6} />}>
        <ChatHubPage />
      </Suspense>
    );
  }

  if (!plugin) {
    return (
      <div className="mb-surface">
        <EmptyState
          title={`未找到插件「${pluginId}」`}
          description="请前往插件中心检查是否已安装。"
          action={
            <Button type="primary" icon={<AppstoreOutlined />} onClick={() => navigate('plugins')}>
              前往插件中心
            </Button>
          }
        />
      </div>
    );
  }

  if (!plugin.enabled) {
    return (
      <div className="mb-surface">
        <EmptyState
          title={`插件「${plugin.name}」当前已停用`}
          description="开启后将立即恢复该功能页面与相关 MCP 工具能力。"
          action={
            <div className="mb-row">
              <Button
                type="primary"
                icon={<PoweroffOutlined />}
                loading={enabling}
                onClick={() => void handleQuickToggle(true)}
              >
                立即启用
              </Button>
              <Button icon={<AppstoreOutlined />} onClick={() => navigate('plugins')}>
                插件中心
              </Button>
            </div>
          }
        />
      </div>
    );
  }

  if (plugin.builtin) {
    if (isConsoleRoute && plugin.id === 'gemini-web') {
      return (
        <div className={styles.builtinContainer}>
          <div className={styles.contextBar}>
            <div className={styles.contextBarLeft}>
              <Tooltip title="返回插件中心">
                <Button
                  size="small"
                  type="text"
                  icon={<ArrowLeftOutlined />}
                  onClick={() => navigate('plugins')}
                />
              </Tooltip>
              <div className={styles.contextIconBox}>
                {renderPluginIcon(plugin.icon, plugin.kind, plugin.id || plugin.spec)}
              </div>
              <div className={styles.contextMeta}>
                <div className={styles.contextTitleRow}>
                  <span className={styles.contextTitle}>Web 逆向桥接 · To-API 控制台</span>
                  <StatusDot status="ok" />
                  <StatusChip tone="accent">内置插件 · OpenAI To-API</StatusChip>
                  <StatusChip tone="neutral">v{plugin.version}</StatusChip>
                </div>
                <span className={styles.contextSub}>
                  统一管理 Chrome 同步控制、Go 边车引擎与对外 OpenAI 兼容端点（/v1/bridge/chrome · /v1/bridge/sidecar · /v1/gemini-web）
                </span>
              </div>
            </div>
            <div className={styles.contextBarRight}>
              <Button size="small" icon={<SettingOutlined />} onClick={() => navigate('plugins')}>
                管理插件
              </Button>
            </div>
          </div>
          <ErrorBoundary
            resetKey={`${BRIDGE_CONSOLE_VIRTUAL_ID}:${reloadNonce}`}
            onGoHome={() => navigate('plugins')}
          >
            <Suspense fallback={<ListSkeleton rows={5} />}>
              <GeminiBridgeConsolePage />
            </Suspense>
          </ErrorBoundary>
        </div>
      );
    }
    if (plugin.id === 'sessions-usage') {
      return (
        <Suspense fallback={<ListSkeleton rows={6} />}>
          <SessionsPage />
        </Suspense>
      );
    }

    const renderBuiltinWrap = (badgeLabel: string, extraText: string | null, body: React.ReactNode) => (
      <div className={styles.builtinContainer}>
        <div className={styles.contextBar}>
          <div className={styles.contextBarLeft}>
            <Tooltip title="返回插件中心">
              <Button
                size="small"
                type="text"
                icon={<ArrowLeftOutlined />}
                onClick={() => navigate('plugins')}
              />
            </Tooltip>
            <div className={styles.contextIconBox}>
              {renderPluginIcon(plugin.icon, plugin.kind, plugin.id || plugin.spec)}
            </div>
            <div className={styles.contextMeta}>
              <div className={styles.contextTitleRow}>
                <span className={styles.contextTitle}>{plugin.name}</span>
                <StatusDot status="ok" />
                <StatusChip tone="accent">{badgeLabel}</StatusChip>
                {isMagpieDependentPlugin(plugin) && (
                  <Tooltip title="该插件完全依赖 Magpie 网关">
                    <StatusChip tone="warning">&lt;MG&gt;</StatusChip>
                  </Tooltip>
                )}
                <StatusChip tone="neutral">v{plugin.version}</StatusChip>
              </div>
              {extraText && <span className={styles.contextSub}>{extraText}</span>}
            </div>
          </div>
          <div className={styles.contextBarRight}>
            {enabledSwitchOptions.length > 1 && (
              <div className="mb-row">
                <Tooltip title="上一个已启用插件 (Alt+←)">
                  <Button
                    size="small"
                    icon={<LeftOutlined />}
                    onClick={() => switchAdjacentPlugin(-1)}
                    aria-label="上一个插件"
                  />
                </Tooltip>
                <Select
                  size="small"
                  className={styles.switcherSelect}
                  value={plugin.id}
                  suffixIcon={<SwapOutlined />}
                  options={enabledSwitchOptions}
                  onChange={(nextId) => {
                    if (nextId !== plugin.id) {
                      navigate('plugin', { id: nextId });
                    }
                  }}
                  aria-label="快速切换插件"
                />
                <Tooltip title="下一个已启用插件 (Alt+→)">
                  <Button
                    size="small"
                    icon={<RightOutlined />}
                    onClick={() => switchAdjacentPlugin(1)}
                    aria-label="下一个插件"
                  />
                </Tooltip>
              </div>
            )}
            <Popconfirm
              title={`确认停用插件「${plugin.name}」？`}
              description="停用后该插件页面与对应 MCP 工具将立即下线，可随时重新开启。"
              okText="确认停用"
              cancelText="取消"
              okButtonProps={{ danger: true }}
              onConfirm={() => void handleQuickToggle(false)}
            >
              <Tooltip title="停用当前插件">
                <Button
                  size="small"
                  danger
                  type="text"
                  icon={<PoweroffOutlined />}
                  loading={enabling}
                  aria-label="停用当前插件"
                />
              </Tooltip>
            </Popconfirm>
            <Button size="small" icon={<SettingOutlined />} onClick={() => navigate('plugins')}>
              管理插件
            </Button>
          </div>
        </div>
        <ErrorBoundary
          resetKey={`${plugin.id}:${reloadNonce}`}
          onGoHome={() => navigate('plugins')}
        >
          <Suspense fallback={<ListSkeleton rows={5} />}>{body}</Suspense>
        </ErrorBoundary>
      </div>
    );

    if (plugin.id === 'magpie-gateway') {
      return renderBuiltinWrap(
        '内置插件 · Magpie 兼容体系',
        '暴露 MCP 工具：model_list / model_ask / session_list',
        <MagpieSettingsTab />
      );
    }
    if (plugin.id === 'quick-phrases') {
      return renderBuiltinWrap(
        '内置插件 · 全局热键与短语浮窗',
        null,
        <QuickPhrasesSettingsTab />
      );
    }
    if (plugin.id === 'tunnel') {
      return renderBuiltinWrap('内置插件 · 内网穿透边车', null, <TunnelSettingsTab />);
    }
    if (plugin.id === 'protocol-bridge') {
      return renderBuiltinWrap('内置插件 · 协议桥接网关', null, <ProtocolBridgePage />);
    }
    if (plugin.id === 'rustxng') {
      return renderBuiltinWrap('内置插件 · RustXNG 元搜索', null, <RustXngPage />);
    }
    if (plugin.id === 'ops-toolbox') {
      return renderBuiltinWrap('内置插件 · 运维工具箱', null, <OpsToolboxPage />);
    }
    if (plugin.id === 'gemini-api') {
      return renderBuiltinWrap(
        '内置插件 · Gemini API CLI',
        '暴露 MCP 工具：gemini_api_status / gemini_api_run（支持一键安装、dry-run 脱敏预演与多模态素材落盘）',
        <GeminiApiPage />
      );
    }
    if (plugin.id === 'channels') {
      return renderBuiltinWrap(
        '内置插件 · 渠道中心',
        null,
        <ChannelsPage
          renderSandboxFrame={(ext) =>
            ext.page_url ? (
              <MagpieSandboxFrame plugin={ext} src={ext.page_url} title={ext.name} />
            ) : null
          }
        />
      );
    }
  }

  if (plugin.page_url) {
    return (
      <div className={sandboxFullscreen ? `${styles.frameWrap} ${styles.frameWrapFullscreen}` : styles.frameWrap}>
        <div className={styles.frameBar}>
          <div className="mb-row-wrap">
            <StatusChip tone="accent">沙箱页面插件</StatusChip>
            <span className="mb-text-sm mb-fw-600">{plugin.name}</span>
            <span className="mb-text-xs mb-muted">v{plugin.version}</span>
            {plugin.permissions.length > 0 && (
              <div className="mb-row-wrap">
                <SafetyOutlined className="mb-text-xs mb-tertiary" />
                {plugin.permissions.map((perm) => (
                  <StatusChip key={perm} tone="neutral">
                    {perm}
                  </StatusChip>
                ))}
              </div>
            )}
          </div>
          <div className="mb-row">
            <Button
              size="small"
              icon={sandboxFullscreen ? <FullscreenExitOutlined /> : <FullscreenOutlined />}
              onClick={() => setSandboxFullscreen((v) => !v)}
            >
              {sandboxFullscreen ? '退出全屏' : '专注全屏'}
            </Button>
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
          </div>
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

  return <ExternalPluginWorkbench plugin={plugin} />;
}
