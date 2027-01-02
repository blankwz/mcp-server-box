import React from 'react';
import { Button, Drawer, Segmented, Switch } from 'antd';
import {
  AppstoreOutlined,
  CheckSquareOutlined,
  EllipsisOutlined,
  FolderOutlined,
  HomeOutlined,
  LogoutOutlined,
  PauseCircleOutlined,
  PlayCircleOutlined,
  SafetyOutlined,
  SearchOutlined,
  SettingOutlined,
  ThunderboltOutlined,
  UnorderedListOutlined,
} from '@ant-design/icons';
import { LoadedPlugin, ServerStatus } from '../../api';
import { renderPluginIcon } from '../../utils/pluginIcons';
import { useThemeMode } from '../../theme/ThemeContext';
import type { ThemeMode } from '../../theme/tokens';
import { NavParams, PageKey } from '../../utils/navigation';
import {
  BRIDGE_CONSOLE_VIRTUAL_ID,
  CHAT_HUB_VIRTUAL_ID,
  aggregateNavPlugins,
  isBridgeConsoleRouteId,
  isChatHubRouteId,
} from '../../utils/chatHubPluginsMeta';
import { prefetchPage } from '../../utils/pagePrefetch';
import { ServiceStatusPanel } from './ServiceStatusPanel';
import styles from './shell.module.css';

export interface MobileNavProps {
  page: PageKey;
  params: NavParams;
  plugins: LoadedPlugin[];
  status: ServerStatus | null;
  version: string;
  username: string;
  recentBlockedCount: number;
  moreOpen: boolean;
  statusSheetOpen: boolean;
  modeSwitching: boolean;
  pauseSubmitting: boolean;
  onCloseMore: () => void;
  onOpenMore: () => void;
  onCloseStatusSheet: () => void;
  onNavigate: (target: string, params?: NavParams) => void;
  onOpenSearch: () => void;
  onToggleWriteMode: (allowWrite: boolean) => void;
  onPauseClick: () => void;
  onResumeClick: () => void;
  onLogout: () => void;
}

const MORE_PAGES: Set<PageKey> = new Set([
  'connections',
  'policies',
  'plugins',
  'plugin',
  'settings',
  '__ui',
]);

export function MobileNav({
  page,
  params,
  plugins,
  status,
  version,
  username,
  recentBlockedCount,
  moreOpen,
  statusSheetOpen,
  modeSwitching,
  pauseSubmitting,
  onCloseMore,
  onOpenMore,
  onCloseStatusSheet,
  onNavigate,
  onOpenSearch,
  onToggleWriteMode,
  onPauseClick,
  onResumeClick,
  onLogout,
}: MobileNavProps) {
  const { mode: themeMode, setMode: setThemeMode } = useThemeMode();
  const enabledPlugins = plugins.filter((p) => p.enabled);
  const tunnelPluginEnabled = enabledPlugins.some((p) => p.id === 'tunnel');
  const allowWrite = status?.mode === 'readwrite';
  const paused = !!status?.kill_switch;
  const isMoreActive = moreOpen || MORE_PAGES.has(page);

  const tabs: Array<{
    key: string;
    label: string;
    icon: React.ReactNode;
    active: boolean;
    hasDot?: boolean;
    onClick: () => void;
  }> = [
    {
      key: 'home',
      label: '首页',
      icon: <HomeOutlined />,
      active: !moreOpen && page === 'home',
      onClick: () => onNavigate('home'),
    },
    {
      key: 'folders',
      label: '项目',
      icon: <FolderOutlined />,
      active: !moreOpen && page === 'folders',
      onClick: () => onNavigate('folders'),
    },
    {
      key: 'tasks',
      label: '任务',
      icon: <CheckSquareOutlined />,
      active: !moreOpen && page === 'tasks',
      onClick: () => onNavigate('tasks'),
    },
    {
      key: 'activity',
      label: '记录',
      icon: <UnorderedListOutlined />,
      active: !moreOpen && page === 'activity',
      hasDot: recentBlockedCount > 0,
      onClick: () => onNavigate('activity'),
    },
    {
      key: 'more',
      label: '更多',
      icon: <EllipsisOutlined />,
      active: isMoreActive,
      onClick: moreOpen ? onCloseMore : onOpenMore,
    },
  ];

  const renderSheetLink = (
    key: string,
    label: string,
    icon: React.ReactNode,
    active: boolean,
    onClick: () => void
  ) => (
    <button
      key={key}
      type="button"
      className={active ? `${styles.sheetNavBtn} ${styles.sheetNavBtnActive}` : styles.sheetNavBtn}
      onClick={() => {
        onCloseMore();
        onClick();
      }}
    >
      <span className={styles.sheetNavMain}>
        <span>{icon}</span>
        <span>{label}</span>
      </span>
    </button>
  );

  return (
    <>
      <nav className={styles.mobileTabBar} aria-label="移动端主导航">
        {tabs.map((tab) => (
          <button
            key={tab.key}
            type="button"
            className={
              tab.active ? `${styles.mobileTabBtn} ${styles.mobileTabBtnActive}` : styles.mobileTabBtn
            }
            onClick={tab.onClick}
            onTouchStart={() => {
              if (tab.key !== 'more') prefetchPage(tab.key);
            }}
            onMouseEnter={() => {
              if (tab.key !== 'more') prefetchPage(tab.key);
            }}
            aria-current={tab.active ? 'page' : undefined}
          >
            <span className={styles.mobileTabIconWrap}>
              {tab.icon}
              {tab.hasDot && <span className={styles.mobileTabDot} />}
            </span>
            <span className={styles.mobileTabLabel}>{tab.label}</span>
          </button>
        ))}
      </nav>

      <Drawer
        open={moreOpen}
        placement="bottom"
        height="auto"
        closable={false}
        onClose={onCloseMore}
        className="mobile-sheet-drawer"
      >
        <div className="mobile-sheet-handle" />
        <div className={styles.sheetBody}>
          <button
            type="button"
            className={styles.searchBtn}
            onClick={() => {
              onCloseMore();
              onOpenSearch();
            }}
          >
            <span className={styles.searchLeft}>
              <SearchOutlined />
              <span>搜索页面、项目或动作…</span>
            </span>
          </button>

          <div className={styles.sheetSection}>
            <span className={styles.sheetSectionTitle}>接入与安全</span>
            {renderSheetLink(
              'connections',
              'AI 授权',
              <ThunderboltOutlined />,
              page === 'connections',
              () => onNavigate('connections')
            )}
            {renderSheetLink(
              'policies',
              '权限方案',
              <SafetyOutlined />,
              page === 'policies',
              () => onNavigate('policies')
            )}
          </div>

          <div className={styles.sheetSection}>
            <span className={styles.sheetSectionTitle}>插件与扩展</span>
            {renderSheetLink(
              'plugins',
              `插件中心 (${enabledPlugins.length}/${plugins.length})`,
              <AppstoreOutlined />,
              page === 'plugins',
              () => onNavigate('plugins')
            )}
            {aggregateNavPlugins(enabledPlugins).map((entry) => {
              if (entry.kind === 'chat-hub') {
                const active = page === 'plugin' && isChatHubRouteId(params.id);
                return renderSheetLink(
                  `plugin:${CHAT_HUB_VIRTUAL_ID}`,
                  entry.label,
                  renderPluginIcon('chat-hub', 'page', CHAT_HUB_VIRTUAL_ID),
                  active,
                  () => onNavigate('plugin', { id: CHAT_HUB_VIRTUAL_ID })
                );
              }
              const p = entry.plugin;
              const title = p.page?.titles?.zh || p.page?.title || p.name;
              const active = page === 'plugin' && (params.id === p.id || params.id === p.spec);
              return renderSheetLink(
                `plugin:${p.id}`,
                title,
                renderPluginIcon(p.icon, p.kind, p.id || p.spec),
                active,
                () => onNavigate('plugin', { id: p.id })
              );
            })}
            {enabledPlugins.some((p) => p.id === 'gemini-web') &&
              renderSheetLink(
                `plugin:${BRIDGE_CONSOLE_VIRTUAL_ID}`,
                'Web 桥接 · To-API',
                renderPluginIcon('gemini-web', 'page', BRIDGE_CONSOLE_VIRTUAL_ID),
                page === 'plugin' && isBridgeConsoleRouteId(params.id),
                () => onNavigate('plugin', { id: BRIDGE_CONSOLE_VIRTUAL_ID })
              )}
          </div>

          <div className={styles.sheetDivider} />

          <div className={styles.sheetSection}>
            <span className={styles.sheetSectionTitle}>系统与账号（{username}）</span>
            {renderSheetLink('settings', '设置', <SettingOutlined />, page === 'settings', () =>
              onNavigate('settings')
            )}
            <div className="mb-stack-8">
              <Segmented
                block
                value={themeMode}
                onChange={(val) => setThemeMode(val as ThemeMode)}
                options={[
                  { label: '亮色', value: 'light' },
                  { label: '暗色', value: 'dark' },
                  { label: '跟随系统', value: 'system' },
                ]}
              />
              <Button
                danger
                icon={<LogoutOutlined />}
                onClick={() => {
                  onCloseMore();
                  onLogout();
                }}
              >
                退出登录
              </Button>
            </div>
          </div>
        </div>
      </Drawer>

      <Drawer
        open={statusSheetOpen}
        placement="bottom"
        height="auto"
        closable={false}
        onClose={onCloseStatusSheet}
        className="mobile-sheet-drawer"
      >
        <div className="mobile-sheet-handle" />
        <div className={styles.sheetBody}>
          <ServiceStatusPanel
            status={status}
            version={version}
            tunnelPluginEnabled={tunnelPluginEnabled}
            isMobile
            onOpenTunnel={() => {
              onCloseStatusSheet();
              onNavigate('plugin', { id: 'tunnel' });
            }}
          />

          <div className={styles.sheetDivider} />

          {status && (
            <div className="mb-row-between">
              <div className="mb-stack-4">
                <span className="mb-text-sm mb-fw-500">允许 AI 修改</span>
                <span className="mb-text-xs mb-muted">
                  {allowWrite ? '可修改文件夹的改动均可撤销' : '当前所有文件夹均只读'}
                </span>
              </div>
              <Switch
                checked={allowWrite}
                loading={modeSwitching}
                onChange={onToggleWriteMode}
              />
            </div>
          )}

          <Button
            block
            icon={
              paused ? (
                <PlayCircleOutlined className={styles.resumeIcon} />
              ) : (
                <PauseCircleOutlined className={styles.pauseIcon} />
              )
            }
            loading={pauseSubmitting}
            onClick={() => {
              onCloseStatusSheet();
              if (paused) {
                onResumeClick();
              } else {
                onPauseClick();
              }
            }}
          >
            {paused ? '恢复所有 AI' : '暂停所有 AI'}
          </Button>
        </div>
      </Drawer>
    </>
  );
}
