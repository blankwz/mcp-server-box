import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Avatar,
  Badge,
  Button,
  Card,
  Drawer,
  Dropdown,
  Empty,
  Layout,
  Menu,
  Space,
  Switch,
  Tag,
  Tooltip,
  message,
} from 'antd';
import type { MenuProps } from 'antd';
import {
  ApiOutlined,
  AppstoreOutlined,
  ArrowLeftOutlined,
  CheckSquareOutlined,
  CloudServerOutlined,
  CopyOutlined,
  DeleteOutlined,
  DesktopOutlined,
  FolderOutlined,
  GlobalOutlined,
  HomeOutlined,
  InfoCircleOutlined,
  LockOutlined,
  LogoutOutlined,
  MenuFoldOutlined,
  MenuOutlined,
  MenuUnfoldOutlined,
  MessageOutlined,
  MobileOutlined,
  MoonOutlined,
  PauseCircleOutlined,
  RobotOutlined,
  SafetyOutlined,
  SearchOutlined,
  SettingOutlined,
  SunOutlined,
  ThunderboltOutlined,
  UnorderedListOutlined,
  UserOutlined,
  WarningOutlined,
} from '@ant-design/icons';
import { AuditRecord, LoadedPlugin, ServerStatus, apiFetch, getAdminToken, setAdminToken } from './api';
import { useThemeMode } from './theme/ThemeContext';
import { AuthScreen } from './components/AuthScreen';
import { CommandPalette } from './components/CommandPalette';
import { GlobalApprovalBanner } from './components/GlobalApprovalBanner';
import { ConfirmDanger, PageHelp, StatusDot } from './components/ui';
import { DashboardPage } from './pages/DashboardPage';
import { TasksPage } from './pages/TasksPage';
import { WorkspacesPage } from './pages/WorkspacesPage';
import { ToolsPage } from './pages/ToolsPage';
import { TokensPage } from './pages/TokensPage';
import { AuditPage } from './pages/AuditPage';
import { SettingsPage } from './pages/SettingsPage';
import { PluginsPage, renderPluginIcon } from './pages/PluginsPage';
import { PluginFramePage } from './pages/PluginFramePage';
import {
  NavParams,
  NavigationContext,
  PageKey,
  buildHash,
  focusElementById,
  normalizeNavTarget,
  parseHash,
} from './utils/navigation';
import { useMobileAdvancedNav, useResponsive } from './utils/responsive';

const { Header, Sider, Content } = Layout;

const PAGE_META: Record<PageKey, { title: string }> = {
  home: { title: '首页' },
  tasks: { title: '任务' },
  connections: { title: '连接 AI' },
  folders: { title: '项目' },
  policies: { title: '权限方案' },
  activity: { title: '记录' },
  plugins: { title: '插件中心' },
  plugin: { title: '插件' },
  settings: { title: '系统设置' },
};

const MOBILE_ADVANCED_PAGES: Set<PageKey> = new Set(['connections', 'policies', 'activity']);

export default function App() {
  const [authed, setAuthed] = useState<boolean>(!!getAdminToken());
  const [authChecked, setAuthChecked] = useState<boolean>(false);
  const [needsSetup, setNeedsSetup] = useState<boolean>(false);
  const [defaultUsername, setDefaultUsername] = useState<string>('admin');
  const [serverVersion, setServerVersion] = useState<string>('');

  const initialRoute = useMemo(
    () => parseHash(typeof window !== 'undefined' ? window.location.hash : ''),
    []
  );
  const [page, setPage] = useState<PageKey>(initialRoute.page);
  const [params, setParams] = useState<NavParams>(initialRoute.params);
  const [lastMainPage, setLastMainPage] = useState<PageKey>(
    initialRoute.page === 'settings' ? 'home' : initialRoute.page
  );

  const [status, setStatus] = useState<ServerStatus | null>(null);
  const [plugins, setPlugins] = useState<LoadedPlugin[]>([]);
  const [recentBlockedCount, setRecentBlockedCount] = useState<number>(0);
  const [loginLoading, setLoginLoading] = useState(false);
  const { isMobile } = useResponsive();
  const [mobileShowAdv] = useMobileAdvancedNav();
  const [collapsed, setCollapsed] = useState<boolean>(
    typeof window !== 'undefined' ? window.innerWidth < 1024 : false
  );
  const [mobileMenuOpen, setMobileMenuOpen] = useState(false);
  const [pauseModalOpen, setPauseModalOpen] = useState(false);
  const [pauseSubmitting, setPauseSubmitting] = useState(false);
  const [modeSwitching, setModeSwitching] = useState(false);
  const [cmdOpen, setCmdOpen] = useState(false);

  const { mode: themeMode, resolved: resolvedTheme, setMode: setThemeMode } = useThemeMode();

  const navigate = useCallback((target: string, nextParams?: NavParams) => {
    // Redirect legacy settings tabs for pluginized features directly to their plugin page
    if (target === 'settings' && nextParams?.tab) {
      if (nextParams.tab === 'tunnel') {
        target = 'plugin';
        nextParams = { id: 'tunnel' };
      } else if (nextParams.tab === 'magpie') {
        target = 'plugin';
        nextParams = { id: 'magpie-gateway' };
      } else if (nextParams.tab === 'quick_phrases') {
        target = 'plugin';
        nextParams = { id: 'quick-phrases' };
      }
    }
    const { page: normalized, params: mergedParams } = normalizeNavTarget(target, nextParams);
    const nextHash = buildHash(normalized, mergedParams);
    if (window.location.hash !== nextHash) {
      window.location.hash = nextHash;
    }
    if (normalized !== 'settings') {
      setLastMainPage(normalized);
    }
    setPage(normalized);
    setParams(mergedParams);
    setMobileMenuOpen(false);
    if (mergedParams?.focus) {
      focusElementById(mergedParams.focus);
    }
  }, []);

  useEffect(() => {
    const onHashChange = () => {
      const parsed = parseHash(window.location.hash);
      setPage(parsed.page);
      setParams(parsed.params);
      if (parsed.params.focus) {
        focusElementById(parsed.params.focus);
      }
    };
    window.addEventListener('hashchange', onHashChange);
    return () => window.removeEventListener('hashchange', onHashChange);
  }, []);

  useEffect(() => {
    const onResize = () => {
      if (window.innerWidth < 1024) {
        setCollapsed(true);
      }
    };
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setCmdOpen((prev) => !prev);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const checkAuthStatus = async () => {
    try {
      const res = await fetch('/api/admin/auth-status');
      if (res.ok) {
        const data = await res.json().catch(() => null);
        if (!data) return;
        setNeedsSetup(!data.initialized);
        if (data.username) {
          setDefaultUsername(data.username);
        }
        if (data.version) {
          setServerVersion(String(data.version));
        }
        if (!data.initialized) {
          setAdminToken(null);
          setAuthed(false);
        }
      }
    } catch {
      // ignore
    } finally {
      setAuthChecked(true);
    }
  };

  const loadStatus = useCallback(async () => {
    try {
      const [s, audits] = await Promise.all([
        apiFetch<ServerStatus>('/api/admin/status'),
        apiFetch<AuditRecord[]>('/api/admin/audits?limit=60').catch(() => [] as AuditRecord[]),
      ]);
      setStatus(s);
      const oneHourAgo = Date.now() - 3600 * 1000;
      const blocked = audits.filter((a) => {
        if (a.status !== 'blocked') return false;
        if (
          a.tool_name === 'mcp_http_auth' &&
          (a.error_message || '').includes('missing Bearer token')
        ) {
          return false;
        }
        const ts = new Date(a.timestamp).getTime();
        return !Number.isNaN(ts) && ts >= oneHourAgo;
      }).length;
      setRecentBlockedCount(blocked);
    } catch (e: any) {
      if (e.message === 'UNAUTHORIZED') {
        setAuthed(false);
        checkAuthStatus();
      }
    }
  }, []);

  const loadPlugins = useCallback(async () => {
    try {
      const res = await apiFetch<{ plugins: LoadedPlugin[] }>('/api/admin/plugins');
      setPlugins(res.plugins || []);
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    checkAuthStatus();
  }, []);

  useEffect(() => {
    if (!authed) return;
    loadStatus();
    loadPlugins();
    const timer = window.setInterval(() => {
      if (document.visibilityState === 'visible') {
        loadStatus();
      }
    }, 10000);
    const onVisible = () => {
      if (document.visibilityState === 'visible') {
        loadStatus();
      }
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onVisible);
    };
  }, [authed, loadStatus]);

  const handleInitialSetup = async (vals: {
    username: string;
    password: string;
    confirm_password: string;
  }) => {
    if (vals.password !== vals.confirm_password) {
      message.error('两次输入的密码不一致');
      return;
    }
    setLoginLoading(true);
    try {
      const res = await fetch('/api/admin/setup', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username: vals.username, password: vals.password }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) {
        throw new Error(data.error || `无法连接后端服务（HTTP ${res.status}），请确认后端已启动`);
      }
      setAdminToken(data.token);
      setNeedsSetup(false);
      setDefaultUsername(data.username || vals.username);
      setAuthed(true);
      navigate('home', { wizard: '1' });
      message.success('管理员账号已创建');
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoginLoading(false);
    }
  };

  const handleLogin = async (vals: { username?: string; password: string; totp_code?: string }) => {
    setLoginLoading(true);
    try {
      const res = await fetch('/api/admin/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          username: vals.username,
          password: vals.password,
          totp_code: vals.totp_code?.trim() || undefined,
        }),
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) {
        throw new Error(data.error || `无法连接后端服务（HTTP ${res.status}），请确认后端已启动`);
      }
      setAdminToken(data.token);
      if (vals.username) {
        setDefaultUsername(vals.username);
      }
      setAuthed(true);
      message.success('登录成功');
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setLoginLoading(false);
    }
  };

  const handleModeChange = async (mode: 'readonly' | 'readwrite', isUndo = false) => {
    const prevMode: 'readonly' | 'readwrite' = mode === 'readwrite' ? 'readonly' : 'readwrite';
    setModeSwitching(true);
    try {
      await apiFetch('/api/admin/mode', {
        method: 'PUT',
        body: JSON.stringify({ mode }),
      });
      await loadStatus();
      const key = 'global_mode_toast';
      if (isUndo) {
        message.info({ key, content: mode === 'readwrite' ? '已恢复开启修改权限' : '已恢复只读状态' });
      } else {
        message.success({
          key,
          duration: 5,
          content: (
            <Space size={8}>
              <span>
                {mode === 'readwrite'
                  ? '已开启「允许 AI 修改」，AI 无需重新连接'
                  : '已关闭「允许 AI 修改」，当前所有文件夹均为只读'}
              </span>
              <Button
                type="link"
                size="small"
                style={{ padding: 0, height: 'auto' }}
                onClick={() => {
                  message.destroy(key);
                  handleModeChange(prevMode, true);
                }}
              >
                撤销
              </Button>
            </Space>
          ),
        });
      }
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setModeSwitching(false);
    }
  };

  const executePauseAll = async (enabled: boolean) => {
    setPauseSubmitting(true);
    try {
      const res = await apiFetch<{ kill_switch: boolean; killed_processes: number }>(
        '/api/admin/kill-switch',
        {
          method: 'POST',
          body: JSON.stringify({ enabled }),
        }
      );
      if (res.kill_switch) {
        message.warning(`已暂停所有 AI，并结束了 ${res.killed_processes} 个运行中的后台程序`);
      } else {
        message.success('已恢复服务，AI 可以重新调用');
      }
      setPauseModalOpen(false);
      loadStatus();
    } catch (e: any) {
      message.error(e.message);
    } finally {
      setPauseSubmitting(false);
    }
  };

  const handleLogout = () => {
    setAdminToken(null);
    setAuthed(false);
  };

  const navCtxValue = useMemo(
    () => ({
      page,
      params,
      navigate,
      status,
      plugins,
      refreshStatus: loadStatus,
      refreshPlugins: loadPlugins,
      setGlobalWriteMode: (mode: 'readonly' | 'readwrite') => handleModeChange(mode, false),
      resumeAllAI: () => executePauseAll(false),
    }),
    [page, params, navigate, status, plugins, loadStatus, loadPlugins]
  );

  if (!authChecked) {
    return null;
  }

  if (needsSetup || !authed) {
    return (
      <AuthScreen
        mode={needsSetup ? 'setup' : 'login'}
        defaultUsername={defaultUsername}
        version={serverVersion || status?.version}
        loading={loginLoading}
        onSetup={handleInitialSetup}
        onLogin={handleLogin}
      />
    );
  }

  const themeMenuItems: MenuProps['items'] = [
    { key: 'light', icon: <SunOutlined />, label: '亮色模式', onClick: () => setThemeMode('light') },
    { key: 'dark', icon: <MoonOutlined />, label: '暗色模式', onClick: () => setThemeMode('dark') },
    { key: 'system', icon: <DesktopOutlined />, label: '跟随系统', onClick: () => setThemeMode('system') },
  ];

  const userMenuItems: MenuProps['items'] = [
    {
      key: 'user-info',
      label: <span className="text-12 text-secondary">当前账号：{defaultUsername}</span>,
      disabled: true,
    },
    { type: 'divider' },
    {
      key: 'settings',
      icon: <SettingOutlined />,
      label: '系统设置',
      onClick: () => navigate('settings'),
    },
    {
      key: 'logout',
      icon: <LogoutOutlined />,
      label: '退出登录',
      danger: true,
      onClick: handleLogout,
    },
  ];

  const currentMeta = PAGE_META[page] || PAGE_META.home;
  const allowWrite = status?.mode === 'readwrite';
  const displayVersion = status?.version || serverVersion;

  const enabledSidebarPlugins = plugins.filter((p) => p.enabled);
  const enabledPluginCount = enabledSidebarPlugins.length;
  const tunnelPluginEnabled = plugins.some((p) => p.id === 'tunnel' && p.enabled);
  const activePlugin =
    page === 'plugin' ? plugins.find((p) => p.id === params.id || p.spec === params.id) : undefined;

  const coreNavItems: MenuProps['items'] = [
    { key: 'home', icon: <HomeOutlined />, label: '首页' },
    { key: 'folders', icon: <FolderOutlined />, label: '项目' },
    { key: 'tasks', icon: <CheckSquareOutlined />, label: '任务' },
    { key: 'connections', icon: <ThunderboltOutlined />, label: '连接 AI' },
    { key: 'policies', icon: <SafetyOutlined />, label: '权限方案' },
    {
      key: 'activity',
      icon: <UnorderedListOutlined />,
      label: (
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            width: '100%',
          }}
        >
          <span>记录</span>
          {recentBlockedCount > 0 && (!collapsed || isMobile) && (
            <Badge count={recentBlockedCount} size="small" />
          )}
        </div>
      ),
    },
  ];

  const pluginNavItems: MenuProps['items'] = enabledSidebarPlugins.map((p) => ({
    key: `plugin:${p.id}`,
    icon: renderPluginIcon(p.icon, p.kind),
    label: p.page?.titles?.zh || p.page?.title || p.name,
  }));

  const navMenuItems: MenuProps['items'] = [
    ...(collapsed
      ? coreNavItems
      : [
          {
            type: 'group' as const,
            label: (
              <span style={{ fontSize: 11, fontWeight: 600, letterSpacing: '0.06em', opacity: 0.65 }}>
                核心
              </span>
            ),
            children: coreNavItems,
          },
        ]),
    ...(pluginNavItems.length > 0
      ? collapsed
        ? [{ type: 'divider' as const }, ...pluginNavItems]
        : [
            {
              type: 'group' as const,
              label: (
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                  <span style={{ fontSize: 11, fontWeight: 600, letterSpacing: '0.06em', opacity: 0.65 }}>
                    插件
                  </span>
                  <span style={{ fontSize: 11, opacity: 0.5 }}>{pluginNavItems.length}</span>
                </div>
              ),
              children: pluginNavItems,
            },
          ]
      : []),
  ];

  const selectedNavKey = page === 'plugin' && params.id ? `plugin:${params.id}` : page;

  const hasSettingsPluginPanels = plugins.some(
    (p) =>
      p.enabled &&
      !p.builtin &&
      Array.isArray(p.panel_urls) &&
      p.panel_urls.some((pn) => pn.slot === 'settings')
  );

  const settingsNavItems: MenuProps['items'] = [
    { key: 'mcp_identity', icon: <AppstoreOutlined />, label: 'MCP 名称与图标' },
    { key: 'account', icon: <UserOutlined />, label: '账号与密码' },
    { key: 'network', icon: <ApiOutlined />, label: '服务地址' },
    { key: 'mobile_security', icon: <MobileOutlined />, label: '移动端' },
    { key: 'about', icon: <InfoCircleOutlined />, label: '关于' },
    { key: 'purge', icon: <DeleteOutlined />, label: '清理记录' },
    ...(hasSettingsPluginPanels
      ? [{ key: 'plugin_panels', icon: <AppstoreOutlined />, label: '插件面板' }]
      : []),
  ];

  const activeSettingsTab = params.tab || 'mcp_identity';
  const SETTINGS_TAB_LABEL: Record<string, string> = {
    mcp_identity: 'MCP 名称与图标',
    account: '账号与密码',
    network: '服务地址',
    mobile_security: '移动端',
    about: '关于',
    purge: '清理记录',
    plugin_panels: '插件面板',
  };
  const headerTitle =
    page === 'settings' && SETTINGS_TAB_LABEL[activeSettingsTab]
      ? `系统设置 · ${SETTINGS_TAB_LABEL[activeSettingsTab]}`
      : page === 'plugin' && activePlugin
        ? activePlugin.page?.titles?.zh || activePlugin.page?.title || activePlugin.name
        : currentMeta.title;

  const mobileDrawerMenuItems: MenuProps['items'] = [
    { key: 'home', icon: <HomeOutlined />, label: '首页' },
    { key: 'folders', icon: <FolderOutlined />, label: '项目' },
    { key: 'tasks', icon: <CheckSquareOutlined />, label: '任务' },
    ...(mobileShowAdv
      ? [
          { type: 'divider' as const },
          { key: 'connections', icon: <ThunderboltOutlined />, label: '连接 AI' },
          { key: 'policies', icon: <SafetyOutlined />, label: '权限方案' },
          {
            key: 'activity',
            icon: <UnorderedListOutlined />,
            label: (
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  width: '100%',
                }}
              >
                <span>记录</span>
                {recentBlockedCount > 0 && <Badge count={recentBlockedCount} size="small" />}
              </div>
            ),
          },
        ]
      : []),
    ...(pluginNavItems.length > 0 ? [{ type: 'divider' as const }, ...pluginNavItems] : []),
    { type: 'divider' },
    { key: 'plugins', icon: <AppstoreOutlined />, label: `插件中心 (${enabledPluginCount}/${plugins.length})` },
    { key: 'settings', icon: <SettingOutlined />, label: '系统设置' },
  ];

  const mobileBottomTabs: Array<{
    key: PageKey;
    label: string;
    icon: React.ReactNode;
    badge?: number;
  }> = mobileShowAdv
    ? [
        { key: 'home', label: '首页', icon: <HomeOutlined /> },
        { key: 'tasks', label: '任务', icon: <CheckSquareOutlined /> },
        { key: 'folders', label: '项目', icon: <FolderOutlined /> },
        { key: 'connections', label: '连接', icon: <ThunderboltOutlined /> },
        { key: 'activity', label: '记录', icon: <UnorderedListOutlined />, badge: recentBlockedCount },
      ]
    : [
        { key: 'home', label: '首页', icon: <HomeOutlined /> },
        { key: 'tasks', label: '任务', icon: <CheckSquareOutlined /> },
        { key: 'folders', label: '项目', icon: <FolderOutlined /> },
        { key: 'settings', label: '设置', icon: <SettingOutlined /> },
      ];

  const isMobilePageHidden = isMobile && !mobileShowAdv && MOBILE_ADVANCED_PAGES.has(page);

  return (
    <NavigationContext.Provider value={navCtxValue}>
      <Layout className="console-shell">
        {!isMobile && (
          <Sider
            width={240}
            collapsedWidth={64}
            collapsed={collapsed}
            className="console-sider"
            trigger={null}
          >
            <div className="console-sider-inner">
              <Tooltip title={collapsed && displayVersion ? `MCP Box v${displayVersion}` : undefined} placement="right">
                <div className="console-sider-brand">
                  <div className="console-sider-logo">◆</div>
                  {!collapsed && (
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                      <span className="console-sider-title">MCP Box</span>
                      {displayVersion && (
                        <Tag
                          color={status?.dev_mode ? 'orange' : 'geekblue'}
                          style={{
                            marginInlineEnd: 0,
                            paddingInline: 6,
                            lineHeight: '18px',
                            fontSize: 11,
                            fontWeight: 600,
                            fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
                          }}
                        >
                          {status?.dev_mode ? `DEV v${displayVersion}` : `v${displayVersion}`}
                        </Tag>
                      )}
                    </div>
                  )}
                </div>
              </Tooltip>

              <div className="console-sider-menu">
                {page === 'settings' ? (
                  <>
                    <div style={{ padding: collapsed ? '0 10px 10px' : '0 12px 10px' }}>
                      <Tooltip title={collapsed ? '返回主菜单' : undefined} placement="right">
                        <Button
                          block
                          size="small"
                          icon={<ArrowLeftOutlined />}
                          onClick={() => navigate(lastMainPage || 'home')}
                        >
                          {!collapsed && '返回主菜单'}
                        </Button>
                      </Tooltip>
                    </div>
                    <Menu
                      mode="inline"
                      selectedKeys={[activeSettingsTab]}
                      onClick={(e) => navigate('settings', { tab: e.key })}
                      items={settingsNavItems}
                    />
                  </>
                ) : (
                  <Menu
                    mode="inline"
                    selectedKeys={[selectedNavKey]}
                    onClick={(e) => {
                      if (e.key.startsWith('plugin:')) {
                        navigate('plugin', { id: e.key.slice('plugin:'.length) });
                      } else {
                        navigate(e.key);
                      }
                    }}
                    items={navMenuItems}
                  />
                )}
              </div>

              {page !== 'settings' && (
                <div
                  style={{
                    padding: collapsed ? '8px 10px' : '8px 12px',
                    borderTop: '1px solid var(--border-secondary)',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 4,
                  }}
                >
                  <Tooltip title={collapsed ? '插件中心' : undefined} placement="right">
                    <Button
                      type={page === 'plugins' ? 'primary' : 'text'}
                      ghost={page === 'plugins'}
                      block
                      icon={<AppstoreOutlined />}
                      style={{
                        justifyContent: collapsed ? 'center' : 'space-between',
                        color: page === 'plugins' ? undefined : 'var(--text-secondary)',
                      }}
                      onClick={() => navigate('plugins')}
                    >
                      {!collapsed && (
                        <span style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flex: 1, marginLeft: 4 }}>
                          <span>插件中心</span>
                          <Tag style={{ margin: 0, fontSize: 11, lineHeight: '16px', paddingInline: 5 }}>
                            {enabledPluginCount}/{plugins.length}
                          </Tag>
                        </span>
                      )}
                    </Button>
                  </Tooltip>
                  <Tooltip title={collapsed ? '系统设置' : undefined} placement="right">
                    <Button
                      type="text"
                      block
                      icon={<SettingOutlined />}
                      style={{
                        justifyContent: collapsed ? 'center' : 'flex-start',
                        color: 'var(--text-secondary)',
                      }}
                      onClick={() => navigate('settings', { tab: 'mcp_identity' })}
                    >
                      {!collapsed && '系统设置'}
                    </Button>
                  </Tooltip>
                </div>
              )}

              <div className="console-sider-status" data-focus-id="global-write-switch">
                <div className="console-sider-switch-row">
                  {status ? (
                    <StatusDot
                      status={status.kill_switch ? 'error' : 'ok'}
                      label={!collapsed ? (status.kill_switch ? '已暂停' : '运行中') : undefined}
                      muted
                    />
                  ) : (
                    <span />
                  )}
                  <Tooltip title={collapsed ? '展开侧栏' : '收起侧栏'}>
                    <Button
                      type="text"
                      size="small"
                      aria-label={collapsed ? '展开侧栏' : '收起侧栏'}
                      icon={collapsed ? <MenuUnfoldOutlined /> : <MenuFoldOutlined />}
                      onClick={() => setCollapsed((c) => !c)}
                    />
                  </Tooltip>
                </div>

                {status && (
                  <Tooltip
                    placement="right"
                    title={
                      allowWrite
                        ? '标记为「可修改」的文件夹可被改动，每次改动都可撤销'
                        : '当前所有文件夹都只读，AI 只能查看和排查'
                    }
                  >
                    <div className="console-sider-switch-row">
                      {!collapsed && (
                        <div>
                          <div className="text-13 fw-500 text-primary">允许 AI 修改</div>
                          <div className="text-12 text-secondary">
                            {allowWrite ? '改动均可撤销' : '当前全局只读'}
                          </div>
                        </div>
                      )}
                      <Switch
                        size="small"
                        checked={allowWrite}
                        loading={modeSwitching}
                        onChange={(checked) => handleModeChange(checked ? 'readwrite' : 'readonly')}
                      />
                    </div>
                  </Tooltip>
                )}
              </div>
            </div>
          </Sider>
        )}

        <Layout className="console-content">
          <Header className="console-header">
            <Space size={8} align="center" style={{ minWidth: 0 }}>
              {isMobile && (
                <Button
                  type="text"
                  size="small"
                  aria-label="打开菜单"
                  icon={<MenuOutlined />}
                  onClick={() => setMobileMenuOpen(true)}
                />
              )}
              <span className="text-16 fw-600 text-primary" style={{ whiteSpace: 'nowrap' }}>
                {headerTitle}
              </span>
              {!isMobile && <PageHelp page={page} />}
              {!isMobile && displayVersion && (
                <Tag
                  color="geekblue"
                  style={{
                    marginInlineEnd: 0,
                    fontSize: 11,
                    fontWeight: 600,
                    fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
                  }}
                >
                  v{displayVersion}
                </Tag>
              )}
            </Space>

            <Space size={isMobile ? 6 : 10} align="center">
              {!isMobile && (
                <button
                  type="button"
                  className="cmd-trigger-btn"
                  onClick={() => setCmdOpen(true)}
                  aria-label="打开快速跳转 (Ctrl+K)"
                >
                  <SearchOutlined style={{ fontSize: 13 }} />
                  <span>快速跳转</span>
                  <kbd className="cmd-kbd">⌘K</kbd>
                </button>
              )}
              {!isMobile && tunnelPluginEnabled && (
                <Tooltip
                  title={
                    status?.tunnel?.running
                      ? status.tunnel.public_url
                        ? `内网穿透已连接：${status.tunnel.public_url}（点击前往插件）`
                        : '内网穿透边车运行中（点击前往插件）'
                      : '内网穿透未启动（点击前往插件）'
                  }
                >
                  <Button
                    size="small"
                    type="text"
                    icon={
                      <GlobalOutlined
                        style={{
                          color: status?.tunnel?.running ? '#16a34a' : 'var(--text-tertiary)',
                        }}
                      />
                    }
                    onClick={() => navigate('plugin', { id: 'tunnel' })}
                    style={{
                      display: 'inline-flex',
                      alignItems: 'center',
                      gap: 4,
                      background: status?.tunnel?.running
                        ? 'rgba(22, 163, 74, 0.08)'
                        : 'var(--bg-subtle)',
                      borderRadius: 999,
                      paddingInline: 10,
                    }}
                  >
                    <span
                      style={{
                        fontSize: 12,
                        fontWeight: 600,
                        color: status?.tunnel?.running ? '#15803d' : 'var(--text-secondary)',
                      }}
                    >
                      {status?.tunnel?.running
                        ? status.tunnel.public_url
                          ? '穿透已连接'
                          : '穿透运行中'
                        : '穿透未启动'}
                    </span>
                  </Button>
                </Tooltip>
              )}

              <Tooltip
                title={
                  status?.kill_switch
                    ? '当前所有 AI 已暂停，点击恢复服务'
                    : '立即断开所有 AI，并结束它启动的后台程序'
                }
              >
                <Button
                  danger
                  size="small"
                  icon={<PauseCircleOutlined />}
                  loading={pauseSubmitting}
                  onClick={() => {
                    if (status?.kill_switch) {
                      executePauseAll(false);
                    } else {
                      setPauseModalOpen(true);
                    }
                  }}
                >
                  {isMobile
                    ? status?.kill_switch
                      ? '恢复'
                      : '暂停'
                    : status?.kill_switch
                      ? '恢复所有 AI'
                      : '暂停所有 AI'}
                </Button>
              </Tooltip>

              <Dropdown
                menu={{ items: themeMenuItems, selectedKeys: [themeMode] }}
                trigger={['click']}
                placement="bottomRight"
              >
                <Tooltip title="切换外观主题">
                  <Button
                    type="text"
                    size="small"
                    aria-label="切换外观主题"
                    icon={resolvedTheme === 'dark' ? <MoonOutlined /> : <SunOutlined />}
                  />
                </Tooltip>
              </Dropdown>

              <Dropdown menu={{ items: userMenuItems }} trigger={['click']} placement="bottomRight">
                <Tooltip title={`账号：${defaultUsername}`}>
                  <Button type="text" size="small" aria-label={`账号菜单：${defaultUsername}`} style={{ paddingInline: 4 }}>
                    <Avatar size={24} icon={<UserOutlined />} />
                  </Button>
                </Tooltip>
              </Dropdown>
            </Space>
          </Header>

          {status?.kill_switch && (
            <div className="kill-switch-banner">
              <Space size={10}>
                <WarningOutlined className="text-error text-16" />
                <span className="text-13 fw-500 text-error">
                  所有 AI 已暂停：所有调用均被拦截，AI 启动的后台程序已停止。
                </span>
              </Space>
              <Button
                size="small"
                danger
                type="primary"
                loading={pauseSubmitting}
                onClick={() => executePauseAll(false)}
              >
                恢复
              </Button>
            </div>
          )}

          <Content>
            <div className="console-content-inner">
              <GlobalApprovalBanner />
              {isMobilePageHidden ? (
                <Card>
                  <Empty
                    image={Empty.PRESENTED_IMAGE_SIMPLE}
                    description={
                      <Space direction="vertical" size={4}>
                        <span className="text-14 fw-600 text-primary">
                          <LockOutlined style={{ marginRight: 6 }} />
                          移动端安全模式已隐藏「{currentMeta.title}」
                        </span>
                        <span className="text-12 text-secondary">
                          为降低在手机端误触敏感配置的风险，默认隐藏连接、权限与记录页面。如需查看可在「系统设置 → 移动端」中开启。
                        </span>
                      </Space>
                    }
                  >
                    <Space>
                      <Button onClick={() => navigate('tasks')}>返回任务</Button>
                      <Button type="primary" onClick={() => navigate('settings')}>
                        前往系统设置
                      </Button>
                    </Space>
                  </Empty>
                </Card>
              ) : (
                <>
                  {page === 'home' && (
                    <DashboardPage
                      status={status}
                      onRefreshStatus={loadStatus}
                      onNavigate={(target) => navigate(target)}
                    />
                  )}
                  {page === 'tasks' && <TasksPage />}
                  {page === 'folders' && <WorkspacesPage />}
                  {page === 'policies' && <ToolsPage />}
                  {page === 'connections' && <TokensPage />}
                  {page === 'activity' && <AuditPage />}
                  {page === 'plugins' && <PluginsPage />}
                  {page === 'plugin' && <PluginFramePage pluginId={params.id || ''} />}
                  {page === 'settings' && (
                    <SettingsPage
                      onRefreshStatus={loadStatus}
                      onRequireRelogin={handleLogout}
                    />
                  )}
                </>
              )}
            </div>
          </Content>
          {isMobile && (
            <nav
              className="mobile-bottom-nav"
              aria-label="主导航"
              style={{ ['--mobile-tab-cols' as any]: mobileBottomTabs.length }}
            >
              {mobileBottomTabs.map((tab) => {
                const active = page === tab.key;
                return (
                  <button
                    key={tab.key}
                    type="button"
                    className={`mobile-bottom-nav-item${active ? ' active' : ''}`}
                    onClick={() => navigate(tab.key)}
                  >
                    <span className="mobile-bottom-nav-icon">
                      {tab.badge && tab.badge > 0 ? (
                        <Badge count={tab.badge} size="small" offset={[6, -2]}>
                          {tab.icon}
                        </Badge>
                      ) : (
                        tab.icon
                      )}
                    </span>
                    <span className="mobile-bottom-nav-label">{tab.label}</span>
                  </button>
                );
              })}
            </nav>
          )}
        </Layout>

        <Drawer
          open={isMobile && mobileMenuOpen}
          placement="left"
          width={272}
          onClose={() => setMobileMenuOpen(false)}
          styles={{ body: { padding: 0, display: 'flex', flexDirection: 'column', height: '100%' } }}
          title={
            <Space size={8}>
              <div className="console-sider-logo">◆</div>
              <span>MCP Box</span>
              {displayVersion && (
                <Tag color="geekblue" style={{ margin: 0, fontSize: 11 }}>
                  v{displayVersion}
                </Tag>
              )}
            </Space>
          }
        >
          <div style={{ flex: 1, overflowY: 'auto', padding: '8px 0' }}>
            <Menu
              mode="inline"
              selectedKeys={[selectedNavKey]}
              onClick={(e) => {
                if (e.key.startsWith('plugin:')) {
                  navigate('plugin', { id: e.key.slice('plugin:'.length) });
                } else {
                  navigate(e.key);
                }
              }}
              items={mobileDrawerMenuItems}
            />
          </div>
          <div className="console-sider-status" data-focus-id="global-write-switch">
            <div className="console-sider-switch-row">
              {status && (
                <StatusDot
                  status={status.kill_switch ? 'error' : 'ok'}
                  label={status.kill_switch ? '所有 AI 已暂停' : '服务运行中'}
                  muted
                />
              )}
            </div>
            {status && (
              <div className="console-sider-switch-row">
                <div>
                  <div className="text-13 fw-500 text-primary">允许 AI 修改</div>
                  <div className="text-12 text-secondary">
                    {allowWrite ? '改动均可撤销' : '当前全局只读'}
                  </div>
                </div>
                <Switch
                  checked={allowWrite}
                  loading={modeSwitching}
                  onChange={(checked) => handleModeChange(checked ? 'readwrite' : 'readonly')}
                />
              </div>
            )}
          </div>
        </Drawer>

        <CommandPalette open={cmdOpen} onClose={() => setCmdOpen(false)} />

        <ConfirmDanger
          open={pauseModalOpen}
          title="暂停所有 AI"
          description="确认后将立即断开所有 AI 的调用权限，并结束 AI 启动的全部后台程序与持久终端。"
          confirmWord="暂停"
          okText="确认暂停"
          loading={pauseSubmitting}
          onCancel={() => setPauseModalOpen(false)}
          onConfirm={() => executePauseAll(true)}
        />
      </Layout>
    </NavigationContext.Provider>
  );
}
