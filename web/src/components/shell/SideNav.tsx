import React, { useCallback, useEffect, useState } from 'react';
import { Popover, Switch, Tooltip } from 'antd';
import {
  AppstoreOutlined,
  CheckSquareOutlined,
  DownOutlined,
  FolderOutlined,
  HomeOutlined,
  MenuFoldOutlined,
  MenuUnfoldOutlined,
  RightOutlined,
  SafetyOutlined,
  SearchOutlined,
  SettingOutlined,
  ThunderboltOutlined,
  UnorderedListOutlined,
  UpOutlined,
} from '@ant-design/icons';
import { LoadedPlugin, ServerStatus, apiFetch } from '../../api';
import { renderPluginIcon } from '../../utils/pluginIcons';
import { NavParams, PageKey } from '../../utils/navigation';
import { readFoldPref, writeFoldPref } from '../../utils/magpieUx';
import { isMagpieDependentPlugin } from '../../utils/magpiePlugins';
import {
  BRIDGE_CONSOLE_VIRTUAL_ID,
  CHAT_HUB_VIRTUAL_ID,
  aggregateNavPlugins,
  isBridgeConsoleRouteId,
  isChatHubRouteId,
} from '../../utils/chatHubPluginsMeta';
import { prefetchPage, prefetchPluginPage } from '../../utils/pagePrefetch';
import { useVisibilityPolling } from '../../utils/useVisibilityPolling';
import { ServiceStatusPanel } from './ServiceStatusPanel';
import styles from './shell.module.css';

export interface SideNavProps {
  page: PageKey;
  params: NavParams;
  collapsed: boolean;
  status: ServerStatus | null;
  version: string;
  plugins: LoadedPlugin[];
  recentBlockedCount: number;
  modeSwitching: boolean;
  onToggleCollapse: () => void;
  onNavigate: (target: string, params?: NavParams) => void;
  onOpenSearch: () => void;
  onToggleWriteMode: (allowWrite: boolean) => void;
}

const MAX_VISIBLE_PLUGINS = 5;

export function SideNav({
  page,
  params,
  collapsed,
  status,
  version,
  plugins,
  recentBlockedCount,
  modeSwitching,
  onToggleCollapse,
  onNavigate,
  onOpenSearch,
  onToggleWriteMode,
}: SideNavProps) {
  const [pluginsExpanded, setPluginsExpanded] = useState(false);
  const [statusOpen, setStatusOpen] = useState(false);
  const [accessGroupOpen, setAccessGroupOpen] = useState<boolean>(() =>
    readFoldPref('sidenav-access', true)
  );
  const [pluginsGroupOpen, setPluginsGroupOpen] = useState<boolean>(() =>
    readFoldPref('sidenav-plugins', true)
  );

  const toggleAccessGroup = () => {
    setAccessGroupOpen((prev) => {
      const next = !prev;
      writeFoldPref('sidenav-access', next);
      return next;
    });
  };

  const togglePluginsGroup = () => {
    setPluginsGroupOpen((prev) => {
      const next = !prev;
      writeFoldPref('sidenav-plugins', next);
      return next;
    });
  };

  const allowWrite = status?.mode === 'readwrite';
  const paused = !!status?.kill_switch;
  const enabledPlugins = plugins.filter((p) => p.enabled);
  const tunnelPluginEnabled = enabledPlugins.some((p) => p.id === 'tunnel');
  const botFactoryEnabled = enabledPlugins.some((p) => p.id === 'bot-factory');
  const geminiWebEnabled = enabledPlugins.some((p) => p.id === 'gemini-web');

  const [needsYouCount, setNeedsYouCount] = useState(0);
  const fetchNeedsYouCount = useCallback(async () => {
    if (!botFactoryEnabled) return;
    try {
      const res = await apiFetch<{ items?: unknown[] } | unknown[]>(
        '/api/admin/questions?status=pending&limit=20'
      );
      const list = Array.isArray(res) ? res : Array.isArray(res?.items) ? res.items : [];
      setNeedsYouCount(list.length);
    } catch {
      // ignore transient poll error
    }
  }, [botFactoryEnabled]);

  useEffect(() => {
    if (!botFactoryEnabled) {
      setNeedsYouCount(0);
      return;
    }
    void fetchNeedsYouCount();
  }, [botFactoryEnabled, fetchNeedsYouCount]);

  useVisibilityPolling(fetchNeedsYouCount, 30_000, botFactoryEnabled);

  const navPluginEntries = aggregateNavPlugins(enabledPlugins);
  const activePluginIndex =
    page === 'plugin' && params.id
      ? navPluginEntries.findIndex((entry) =>
          entry.kind === 'chat-hub'
            ? isChatHubRouteId(params.id)
            : entry.plugin.id === params.id || entry.plugin.spec === params.id
        )
      : -1;
  const showAllPlugins =
    pluginsExpanded ||
    navPluginEntries.length <= MAX_VISIBLE_PLUGINS ||
    activePluginIndex >= MAX_VISIBLE_PLUGINS;

  const visiblePluginEntries = showAllPlugins
    ? navPluginEntries
    : navPluginEntries.slice(0, MAX_VISIBLE_PLUGINS);
  const hiddenPluginCount = Math.max(0, navPluginEntries.length - MAX_VISIBLE_PLUGINS);

  const statusText = paused
    ? '已暂停'
    : !status
      ? '连接中…'
      : tunnelPluginEnabled && status.tunnel?.running
        ? status.tunnel.public_url
          ? '运行中 · 穿透已连接'
          : '运行中 · 穿透运行中'
        : '运行中';

  const renderItem = (
    key: string,
    label: string,
    icon: React.ReactNode,
    active: boolean,
    onClick: () => void,
    trailing?: React.ReactNode
  ) => {
    const triggerPrefetch = () => {
      if (key.startsWith('plugin:')) {
        prefetchPluginPage(key.slice(7));
      } else {
        prefetchPage(key);
      }
    };
    const btn = (
      <button
        key={key}
        type="button"
        className={[
          styles.navItem,
          active ? styles.navItemActive : '',
          collapsed ? styles.navItemCollapsed : '',
        ]
          .filter(Boolean)
          .join(' ')}
        onClick={onClick}
        onMouseEnter={triggerPrefetch}
        onFocus={triggerPrefetch}
        aria-current={active ? 'page' : undefined}
        aria-label={collapsed ? label : undefined}
      >
        <span className={styles.navItemMain}>
          <span className={styles.navIcon}>{icon}</span>
          {!collapsed && <span className={styles.navLabel}>{label}</span>}
        </span>
        {!collapsed && trailing}
      </button>
    );
    return collapsed ? (
      <Tooltip key={key} title={label} placement="right">
        {btn}
      </Tooltip>
    ) : (
      btn
    );
  };

  return (
    <aside
      className={collapsed ? `${styles.sider} ${styles.siderCollapsed}` : styles.sider}
      aria-label="主侧栏导航"
    >
      <div className={collapsed ? `${styles.brandRow} ${styles.brandRowCollapsed}` : styles.brandRow}>
        <div className={styles.brandMain}>
          <span className={styles.brandLogo}>◆</span>
          {!collapsed && <span className={styles.brandTitle}>MCP Box</span>}
        </div>
        {!collapsed && status?.dev_mode && <span className={styles.devBadge}>DEV</span>}
      </div>

      <div className={collapsed ? `${styles.searchWrap} ${styles.searchWrapCollapsed}` : styles.searchWrap}>
        <Tooltip title={collapsed ? '搜索或跳转 (Ctrl+K)' : undefined} placement="right">
          <button
            type="button"
            className={collapsed ? `${styles.searchBtn} ${styles.searchBtnCollapsed}` : styles.searchBtn}
            onClick={onOpenSearch}
            onMouseEnter={() => prefetchPage('cmd')}
            onFocus={() => prefetchPage('cmd')}
            aria-label="搜索或跳转 (Ctrl+K)"
          >
            <span className={styles.searchLeft}>
              <SearchOutlined />
              {!collapsed && <span className={styles.searchText}>搜索或跳转…</span>}
            </span>
            {!collapsed && <kbd className={styles.searchKbd}>⌘K</kbd>}
          </button>
        </Tooltip>
      </div>

      <nav className={styles.navScroll}>
        <div className={styles.navGroup}>
          {renderItem('home', '首页', <HomeOutlined />, page === 'home', () => onNavigate('home'))}
          {renderItem('folders', '项目', <FolderOutlined />, page === 'folders', () => onNavigate('folders'))}
          {renderItem('tasks', '任务', <CheckSquareOutlined />, page === 'tasks', () => onNavigate('tasks'))}
        </div>

        <div className={styles.navGroup}>
          {collapsed ? (
            <div className={styles.groupDivider} />
          ) : (
            <div className={styles.groupHeader}>
              <button
                type="button"
                className={styles.groupToggle}
                aria-expanded={accessGroupOpen}
                onClick={toggleAccessGroup}
              >
                <span>接入与安全</span>
                {!accessGroupOpen && <RightOutlined />}
              </button>
            </div>
          )}
          {(collapsed || accessGroupOpen || page === 'connections') &&
            renderItem('connections', 'AI 授权', <ThunderboltOutlined />, page === 'connections', () =>
              onNavigate('connections')
            )}
          {(collapsed || accessGroupOpen || page === 'policies') &&
            renderItem('policies', '权限方案', <SafetyOutlined />, page === 'policies', () =>
              onNavigate('policies')
            )}
          {(collapsed || accessGroupOpen || page === 'activity') &&
            renderItem(
              'activity',
              '活动记录',
              <UnorderedListOutlined />,
              page === 'activity',
              () => onNavigate('activity'),
              recentBlockedCount > 0 ? (
                <span className={styles.blockedPill} title={`近 1 小时有 ${recentBlockedCount} 次操作被拦下`}>
                  <span className={styles.blockedDot} />
                  <span>{recentBlockedCount}</span>
                </span>
              ) : undefined
            )}
        </div>

        <div className={styles.navGroup}>
          {collapsed ? (
            <>
              <div className={styles.groupDivider} />
              {renderItem('plugins', '插件中心', <AppstoreOutlined />, page === 'plugins', () =>
                onNavigate('plugins')
              )}
            </>
          ) : (
            <div className={styles.groupHeader}>
              <button
                type="button"
                className={styles.groupToggle}
                aria-expanded={pluginsGroupOpen}
                onClick={togglePluginsGroup}
              >
                <span>插件</span>
                {!pluginsGroupOpen && <RightOutlined />}
              </button>
              <button
                type="button"
                className={
                  page === 'plugins'
                    ? `${styles.groupAction} ${styles.groupActionActive}`
                    : styles.groupAction
                }
                onClick={() => onNavigate('plugins')}
              >
                管理
              </button>
            </div>
          )}

          {(collapsed || pluginsGroupOpen
            ? visiblePluginEntries
            : visiblePluginEntries.filter((entry) =>
                entry.kind === 'chat-hub'
                  ? page === 'plugin' && isChatHubRouteId(params.id)
                  : page === 'plugin' &&
                    (params.id === entry.plugin.id || params.id === entry.plugin.spec)
              )
          ).map((entry) => {
            if (entry.kind === 'chat-hub') {
              const active = page === 'plugin' && isChatHubRouteId(params.id);
              const badge =
                needsYouCount > 0 ? (
                  <span
                    className={styles.blockedPill}
                    title={`Bot 协作有 ${needsYouCount} 条待你确认的问题`}
                  >
                    <span className={styles.blockedDot} />
                    <span>{needsYouCount}</span>
                  </span>
                ) : undefined;
              return renderItem(
                `plugin:${CHAT_HUB_VIRTUAL_ID}`,
                entry.label,
                renderPluginIcon('chat-hub', 'page', CHAT_HUB_VIRTUAL_ID),
                active,
                () => onNavigate('plugin', { id: CHAT_HUB_VIRTUAL_ID }),
                badge
              );
            }
            const p = entry.plugin;
            const label = p.page?.titles?.zh || p.page?.title || p.name;
            const active = page === 'plugin' && (params.id === p.id || params.id === p.spec);
            const mgTag = isMagpieDependentPlugin(p) ? (
              <Tooltip title="该插件完全依赖 Magpie 网关">
                <span className={styles.mgBadge}>&lt;MG&gt;</span>
              </Tooltip>
            ) : undefined;
            return renderItem(
              `plugin:${p.id}`,
              label,
              renderPluginIcon(p.icon, p.kind, p.id || p.spec),
              active,
              () => onNavigate('plugin', { id: p.id }),
              mgTag
            );
          })}

          {geminiWebEnabled &&
            (collapsed || pluginsGroupOpen || (page === 'plugin' && isBridgeConsoleRouteId(params.id))) &&
            renderItem(
              `plugin:${BRIDGE_CONSOLE_VIRTUAL_ID}`,
              'Web 桥接 · To-API',
              renderPluginIcon('gemini-web', 'page', BRIDGE_CONSOLE_VIRTUAL_ID),
              page === 'plugin' && isBridgeConsoleRouteId(params.id),
              () => onNavigate('plugin', { id: BRIDGE_CONSOLE_VIRTUAL_ID })
            )}

          {!collapsed && pluginsGroupOpen && hiddenPluginCount > 0 && (
            <button
              type="button"
              className={styles.navItem}
              onClick={() => setPluginsExpanded((prev) => !prev)}
            >
              <span className={styles.navItemMain}>
                <span className={styles.navIcon}>
                  {pluginsExpanded ? <UpOutlined /> : <DownOutlined />}
                </span>
                <span className={styles.navLabel}>
                  {pluginsExpanded ? '收起' : `更多 (${hiddenPluginCount})`}
                </span>
              </span>
            </button>
          )}
        </div>
      </nav>

      <div className={styles.siderFooter}>
        <Popover
          trigger="click"
          placement="rightBottom"
          open={statusOpen}
          onOpenChange={setStatusOpen}
          content={
            <ServiceStatusPanel
              status={status}
              version={version}
              tunnelPluginEnabled={tunnelPluginEnabled}
              onOpenTunnel={() => {
                setStatusOpen(false);
                onNavigate('plugin', { id: 'tunnel' });
              }}
            />
          }
        >
          <button
            type="button"
            className={
              collapsed
                ? `${styles.statusTrigger} ${styles.statusTriggerCollapsed}`
                : styles.statusTrigger
            }
            aria-label="查看服务状态"
          >
            <span
              className={`${styles.statusDot} ${
                paused ? styles.statusDotDanger : status ? styles.statusDotOk : styles.statusDotIdle
              }`}
            />
            {!collapsed && <span className={styles.statusLabel}>{statusText}</span>}
          </button>
        </Popover>

        {status && (
          <Tooltip
            placement="right"
            title={
              allowWrite
                ? '标记为「可修改」的文件夹可被改动，每次改动都可撤销'
                : '当前所有文件夹都只读，AI 只能查看和排查'
            }
          >
            <div
              className={collapsed ? `${styles.writeRow} ${styles.writeRowCollapsed}` : styles.writeRow}
              data-focus-id="global-write-switch"
            >
              {!collapsed && <span className={styles.writeLabel}>允许 AI 修改</span>}
              <Switch
                size="small"
                checked={allowWrite}
                loading={modeSwitching}
                aria-label="允许 AI 修改总开关"
                onChange={onToggleWriteMode}
              />
            </div>
          </Tooltip>
        )}

        <div className={collapsed ? `${styles.bottomBar} ${styles.bottomBarCollapsed}` : styles.bottomBar}>
          {renderItem('settings', '设置', <SettingOutlined />, page === 'settings', () =>
            onNavigate('settings')
          )}
          <Tooltip title={collapsed ? '展开侧栏' : '折叠侧栏'} placement="right">
            <button
              type="button"
              className={styles.collapseBtn}
              onClick={onToggleCollapse}
              aria-label={collapsed ? '展开侧栏' : '折叠侧栏'}
            >
              {collapsed ? <MenuUnfoldOutlined /> : <MenuFoldOutlined />}
            </button>
          </Tooltip>
        </div>
      </div>
    </aside>
  );
}
