import { useState } from 'react';
import { Button } from 'antd';
import { AppstoreOutlined, ReloadOutlined, SafetyOutlined, SettingOutlined } from '@ant-design/icons';
import { LoadedPlugin } from '../api';
import { EmptyState, StatusChip } from '../components/ui';
import { useNavigation } from '../utils/navigation';
import { ChannelsPage } from './ChannelsPage';
import { ChatPage } from './ChatPage';
import { OpsToolboxPage } from './OpsToolboxPage';
import { BotFactoryPage } from './BotFactoryPage';
import { GeminiApiPage } from './GeminiApiPage';
import { GeminiWebPage } from './GeminiWebPage';
import { ProtocolBridgePage } from './ProtocolBridgePage';
import { RustXngPage } from './RustXngPage';
import { SessionsPage } from './SessionsPage';
import { ExternalPluginWorkbench } from './plugins/ExternalPluginWorkbench';
import { MagpieSandboxFrame, type MagpieSandboxFrameProps } from './plugins/MagpieSandboxFrame';
import styles from './plugins/plugins.module.css';
import { MagpieSettingsTab } from './settings/MagpieSettingsTab';
import { QuickPhrasesSettingsTab } from './settings/QuickPhrasesSettingsTab';
import { TunnelSettingsTab } from './settings/TunnelSettingsTab';

export { MagpieSandboxFrame };
export type { MagpieSandboxFrameProps };

export interface PluginFramePageProps {
  pluginId: string;
}

export function PluginFramePage({ pluginId }: PluginFramePageProps) {
  const { plugins, navigate } = useNavigation();
  const plugin: LoadedPlugin | undefined = plugins.find(
    (p) => p.id === pluginId || p.spec === pluginId
  );
  const [reloadNonce, setReloadNonce] = useState(0);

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
          description="开启后将立即恢复该功能页面与相关工具能力。"
          action={
            <Button type="primary" icon={<AppstoreOutlined />} onClick={() => navigate('plugins')}>
              前往插件中心开启
            </Button>
          }
        />
      </div>
    );
  }

  if (plugin.builtin) {
    if (plugin.id === 'ai-chat') return <ChatPage />;
    if (plugin.id === 'sessions-usage') return <SessionsPage />;

    const renderBuiltinWrap = (badgeLabel: string, extraText: string | null, body: React.ReactNode) => (
      <div className={styles.builtinContainer}>
        <div className="mb-row-between">
          <div className="mb-row-wrap">
            <StatusChip tone="accent">{badgeLabel}</StatusChip>
            {extraText && <span className="mb-text-xs mb-muted">{extraText}</span>}
          </div>
          <Button size="small" icon={<SettingOutlined />} onClick={() => navigate('plugins')}>
            管理插件
          </Button>
        </div>
        {body}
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
    if (plugin.id === 'bot-factory') {
      return renderBuiltinWrap(
        '内置插件 · Bot 工厂',
        '暴露 MCP 工具：bot_* / patrol_* / worker_*（关闭插件即保持核心极简）',
        <BotFactoryPage />
      );
    }
    if (plugin.id === 'gemini-api') {
      return renderBuiltinWrap(
        '内置插件 · Gemini API CLI',
        '暴露 MCP 工具：gemini_api_status / gemini_api_run（支持一键安装、dry-run 脱敏预演与多模态素材落盘）',
        <GeminiApiPage />
      );
    }
    if (plugin.id === 'gemini-web') {
      return renderBuiltinWrap(
        '内置插件 · Gemini Web 逆向桥接',
        '暴露 MCP 工具：gemini_web_status / gemini_web_models / gemini_web_chat / gemini_web_keepalive，并提供 OpenAI 兼容校验端点 /v1/gemini-web/*',
        <GeminiWebPage />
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
      <div className={styles.frameWrap}>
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
